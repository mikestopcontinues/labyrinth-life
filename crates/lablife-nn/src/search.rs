use crate::linalg::softmax_in_place;
use core::future::Future;
use core::hash::{BuildHasherDefault, Hasher};
use core::pin::pin;
use core::task::{Context, Poll, Waker};
use std::collections::HashMap;

/// Zero-overhead identity hasher for pre-hashed 128-bit `u128` keys (eliminates SipHash-1-3
/// overhead on every hot MCTS transposition lookup).
#[derive(Default)]
struct PrehashedU128Hasher(u64);

impl Hasher for PrehashedU128Hasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        if bytes.len() >= 8 {
            self.0 = u64::from_ne_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]);
        }
    }

    #[inline]
    fn write_u128(&mut self, i: u128) {
        self.0 = i as u64;
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        if self.0 == 0 {
            self.0 = i;
        }
    }
}

/// Zero-runtime, `wasm32`-safe async leaf evaluator interface shared across game engines.
///
/// Local neural backends return `core::future::ready(...)`; batched GPU servers suspend
/// cooperative game fibers across hundreds of concurrent games to saturate large batches.
pub trait AsyncLeafEvaluator<const STATE_DIM: usize, const ACTION_DIM: usize> {
    type Output;

    fn eval_batch<'a>(
        &'a self,
        states: &'a [[f32; STATE_DIM]],
        actions: &'a [&'a [[f32; ACTION_DIM]]],
        player_count: usize,
    ) -> impl Future<Output = Vec<Self::Output>> + 'a;

    /// Zero-copy owned-buffer variant: callers that already own `Vec<Vec<[f32; ACTION_DIM]>>`
    /// hand ownership directly to batched servers, avoiding per-leaf slice copies.
    fn eval_batch_owned(
        &self,
        states: Vec<[f32; STATE_DIM]>,
        actions: Vec<Vec<[f32; ACTION_DIM]>>,
        player_count: usize,
    ) -> impl Future<Output = Vec<Self::Output>> + '_ {
        async move {
            let slices: Vec<&[[f32; ACTION_DIM]]> = actions.iter().map(Vec::as_slice).collect();
            self.eval_batch(&states, &slices, player_count).await
        }
    }
}

/// Drives an immediately-ready synchronous (`core::future::ready`-backed) future to completion
/// with a noop waker.
///
/// Do NOT pass a genuinely asynchronous future that waits on an external reactor or GPU thread:
/// polling repeatedly with `Waker::noop()` will busy-spin indefinitely until `Poll::Ready`.
#[inline]
pub fn poll_ready_once<F: Future>(fut: F) -> F::Output {
    let mut cx = Context::from_waker(Waker::noop());
    let mut pinned = pin!(fut);
    loop {
        if let Poll::Ready(out) = pinned.as_mut().poll(&mut cx) {
            return out;
        }
    }
}

/// Transforms a uniform random variate `u` (mapping non-finite inputs to the median `0.5`
/// and clamping safely away from `0` and `1`) into a standard `Gumbel(0, 1)` sample
/// `-ln(-ln(u))`.
#[inline]
pub fn sample_gumbel_from_unit(u: f32) -> f32 {
    let safe_u = if u.is_finite() { u } else { 0.5 };
    let clamped = safe_u.clamp(1e-7, 1.0 - 1e-7);
    -(-clamped.ln()).ln()
}

#[inline]
const fn sanitize_sort_score(score: f32) -> f32 {
    if score.is_finite() {
        score
    } else {
        f32::NEG_INFINITY
    }
}

/// Calibrated Danihelka Gumbel-MuZero Q-value transform `(c_visit + max_visit) * c_scale * delta_q`.
#[inline]
pub fn gumbel_sigma_scaled(delta_q: f32, max_visit: f32, c_visit: f32, c_scale: f32) -> f32 {
    (c_visit + max_visit) * c_scale * delta_q
}

/// Monotone Q-scaling parameters for Danihelka Gumbel-MuZero search.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GumbelSigma {
    pub c_visit: f32,
    pub c_scale: f32,
}

impl GumbelSigma {
    #[inline]
    pub const fn new(c_visit: f32, c_scale: f32) -> Self {
        Self { c_visit, c_scale }
    }

    #[inline]
    pub fn scale(self, delta_q: f32, max_visit: f32) -> f32 {
        gumbel_sigma_scaled(delta_q, max_visit, self.c_visit, self.c_scale)
    }
}

/// Rounding rule used when shrinking the active candidate set after each Sequential Halving phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HalvingRounding {
    Floor,
    Ceil,
}

/// Exact number of Sequential Halving phases `max(1, ceil(log2(m_init)))`.
#[inline]
pub const fn gumbel_phase_count(m_init: usize) -> usize {
    if m_init <= 2 {
        1
    } else {
        (m_init - 1).bit_width() as usize
    }
}

/// Per-candidate visit allocation for one Sequential Halving phase.
#[inline]
pub fn gumbel_phase_visits(
    total_sims: usize,
    budget_used: usize,
    rem_phases: usize,
    active_len: usize,
) -> usize {
    let active_n = active_len.max(1);
    let phase_budget = (total_sims.saturating_sub(budget_used) / rem_phases.max(1)).max(active_n);
    (phase_budget / active_n).max(1)
}

/// Game-agnostic Gumbel Top-K Sequential Halving scheduler shared across MP and Solo search.
#[derive(Clone, Debug)]
pub struct GumbelHalving {
    gumbels: Vec<f32>,
    active: Vec<usize>,
    phases: usize,
    rounding: HalvingRounding,
}

impl GumbelHalving {
    /// Initializes Top-K candidate selection from `root_logits`.
    ///
    /// When `noise_scale == 0.0`, `next_unit` is never invoked so caller RNG state stays untouched.
    pub fn new(
        root_logits: &[f32],
        top_k: usize,
        noise_scale: f32,
        rounding: HalvingRounding,
        mut next_unit: impl FnMut() -> f32,
    ) -> Self {
        let k = root_logits.len();
        let m_init = top_k.min(k).max(2.min(k));
        let mut gumbels = vec![0.0f32; k];
        if noise_scale > 0.0 {
            for g in &mut gumbels {
                *g = sample_gumbel_from_unit(next_unit()) * noise_scale;
            }
        }
        let mut active: Vec<usize> = (0..k).collect();
        active.sort_by(|&a, &b| {
            sanitize_sort_score(gumbels[b] + root_logits[b])
                .total_cmp(&sanitize_sort_score(gumbels[a] + root_logits[a]))
        });
        active.truncate(m_init);
        let phases = gumbel_phase_count(m_init);
        Self {
            gumbels,
            active,
            phases,
            rounding,
        }
    }

    #[inline]
    pub fn gumbels(&self) -> &[f32] {
        &self.gumbels
    }

    #[inline]
    pub fn active(&self) -> &[usize] {
        &self.active
    }

    #[inline]
    pub fn active_mut(&mut self) -> &mut Vec<usize> {
        &mut self.active
    }

    #[inline]
    pub const fn phases(&self) -> usize {
        self.phases
    }

    /// Sorts active candidates by `gumbel + logit + sigma(q)` descending and halves the set.
    pub fn halve(
        &mut self,
        root_logits: &[f32],
        max_visit: f32,
        sigma: GumbelSigma,
        mut q_for_slot: impl FnMut(usize) -> f32,
    ) {
        let gumbels = &self.gumbels;
        self.active.sort_by(|&a, &b| {
            let sa = sanitize_sort_score(
                gumbels[a] + root_logits[a] + sigma.scale(q_for_slot(a), max_visit),
            );
            let sb = sanitize_sort_score(
                gumbels[b] + root_logits[b] + sigma.scale(q_for_slot(b), max_visit),
            );
            sb.total_cmp(&sa)
        });
        let next_len = match self.rounding {
            HalvingRounding::Floor => (self.active.len() / 2).max(1),
            HalvingRounding::Ceil => self.active.len().div_ceil(2).max(1),
        };
        self.active.truncate(next_len);
    }
}

/// Computes Danihelka's mixed baseline root value `v_mix` across visited actions.
#[inline]
pub fn gumbel_v_mix(
    root_value: f32,
    total_visits: f32,
    weighted_q_sum: f32,
    visited_prior_sum: f32,
) -> f32 {
    let safe_root = if root_value.is_finite() {
        root_value
    } else {
        0.0
    };
    if visited_prior_sum.is_finite()
        && visited_prior_sum > 1e-6
        && weighted_q_sum.is_finite()
        && total_visits.is_finite()
        && total_visits >= 0.0
    {
        let mixed = (safe_root + total_visits * (weighted_q_sum / visited_prior_sum))
            / (1.0 + total_visits);
        if mixed.is_finite() { mixed } else { safe_root }
    } else {
        safe_root
    }
}

/// Builds completed-Q improved logits and softmax policy probabilities for Gumbel root actions.
pub fn gumbel_completed_q_policy(
    visits: &[f32],
    q_sum: &[f32],
    q_cnt: &[f32],
    priors: &[f32],
    root_logits: &[f32],
    root_value: f32,
    sigma: GumbelSigma,
) -> (Vec<f32>, Vec<f32>) {
    let k = root_logits.len();
    let total_v: f32 = visits
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .sum();
    let (mut weighted_q_sum, mut visited_prior_sum, mut max_v) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..k {
        if q_cnt[i].is_finite() && q_cnt[i] > 0.0 && q_sum[i].is_finite() {
            if priors[i].is_finite() && priors[i] > 0.0 {
                let contrib = priors[i] * (q_sum[i] / q_cnt[i]);
                if contrib.is_finite() {
                    weighted_q_sum += contrib;
                    visited_prior_sum += priors[i];
                }
            }
            if visits[i].is_finite() && visits[i] > 0.0 {
                max_v = max_v.max(visits[i]);
            }
        }
    }
    let v_mix = gumbel_v_mix(root_value, total_v, weighted_q_sum, visited_prior_sum);
    let mut imp_logits = Vec::with_capacity(k);
    for i in 0..k {
        let cq = if q_cnt[i].is_finite() && q_cnt[i] > 0.0 && q_sum[i].is_finite() {
            q_sum[i] / q_cnt[i]
        } else {
            v_mix
        };
        imp_logits.push(root_logits[i] + sigma.scale(cq - v_mix, max_v));
    }
    let mut policy = imp_logits.clone();
    softmax_in_place(&mut policy);
    (imp_logits, policy)
}

/// Samples or argmax-selects an index from non-negative `weights` using temperature scaling.
///
/// Guards non-finite and all-zero weights by falling back to index `0`.
pub fn select_weighted_index(
    weights_in: &[f32],
    temperature: f32,
    mut next_unit: impl FnMut() -> f32,
) -> usize {
    let k = weights_in.len();
    if k <= 1 {
        return 0;
    }
    if temperature <= 0.05 {
        let mut best_i = 0usize;
        let mut best_v = f32::NEG_INFINITY;
        for (i, &v) in weights_in.iter().enumerate() {
            if v.is_finite() && v > best_v {
                best_v = v;
                best_i = i;
            }
        }
        return best_i;
    }

    let inv_t = 1.0 / temperature;
    let max_w = weights_in
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold(0.0f32, f32::max);
    if !max_w.is_finite() || max_w <= 0.0 {
        return 0;
    }
    let weights: Vec<f32> = weights_in
        .iter()
        .map(|&v| {
            if v.is_finite() && v > 0.0 {
                (v / max_w).powf(inv_t)
            } else {
                0.0
            }
        })
        .collect();
    let wsum: f32 = weights.iter().sum();
    if !wsum.is_finite() || wsum <= 0.0 {
        return 0;
    }
    let mut thresh = next_unit() * wsum;
    let mut last_pos = 0usize;
    for (i, w) in weights.into_iter().enumerate() {
        if w <= 0.0 {
            continue;
        }
        last_pos = i;
        thresh -= w;
        if thresh <= 0.0 {
            return i;
        }
    }
    last_pos
}

/// Chooses the final Gumbel root action index: greedy over finite visited `imp_logits` when
/// `temperature <= 0.05` (falling back to policy argmax), otherwise temperature-sampled from `policy`.
pub fn select_gumbel_root_index(
    imp_logits: &[f32],
    policy: &[f32],
    q_cnt: &[f32],
    temperature: f32,
    next_unit: impl FnMut() -> f32,
) -> usize {
    if temperature <= 0.05 {
        let mut best_i = 0usize;
        let mut best_s = f32::NEG_INFINITY;
        for i in 0..imp_logits.len() {
            if q_cnt[i] > 0.0 && imp_logits[i].is_finite() && imp_logits[i] > best_s {
                best_s = imp_logits[i];
                best_i = i;
            }
        }
        if best_s.is_finite() {
            best_i
        } else {
            select_weighted_index(policy, 0.0, next_unit)
        }
    } else {
        select_weighted_index(policy, temperature, next_unit)
    }
}

/// Bounded 128-bit keyed leaf-evaluation cache shared across MP and Solo MCTS engines.
/// Uses an identity hasher for pre-hashed 128-bit keys to avoid per-lookup `SipHash` overhead.
#[derive(Clone, Debug)]
pub struct LeafCache<V> {
    map: HashMap<u128, V, BuildHasherDefault<PrehashedU128Hasher>>,
    max_entries: usize,
    hits: u64,
    misses: u64,
}

impl<V> LeafCache<V> {
    pub fn new(max_entries: usize) -> Self {
        Self {
            map: HashMap::with_capacity_and_hasher(
                max_entries.min(4096),
                BuildHasherDefault::default(),
            ),
            max_entries: max_entries.max(1),
            hits: 0,
            misses: 0,
        }
    }

    #[inline]
    pub fn get(&mut self, key: u128) -> Option<&V> {
        if let Some(v) = self.map.get(&key) {
            self.hits += 1;
            Some(v)
        } else {
            self.misses += 1;
            None
        }
    }

    #[inline]
    pub fn insert(&mut self, key: u128, value: V) {
        if self.map.len() >= self.max_entries {
            self.map.clear();
        }
        self.map.insert(key, value);
    }

    #[inline]
    pub fn clear(&mut self) {
        self.map.clear();
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    #[inline]
    pub const fn hits(&self) -> u64 {
        self.hits
    }

    #[inline]
    pub const fn misses(&self) -> u64 {
        self.misses
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ConstEval;

    impl AsyncLeafEvaluator<2, 1> for ConstEval {
        type Output = f32;

        fn eval_batch<'a>(
            &'a self,
            states: &'a [[f32; 2]],
            actions: &'a [&'a [[f32; 1]]],
            player_count: usize,
        ) -> impl Future<Output = Vec<Self::Output>> + 'a {
            let out = states
                .iter()
                .zip(actions.iter())
                .map(|(s, a)| s[0] + (a.len() as f32) + (player_count as f32))
                .collect();
            core::future::ready(out)
        }
    }

    #[test]
    fn async_leaf_evaluator_owned_default_and_poll_ready_once() {
        let eval = ConstEval;
        let out = poll_ready_once(eval.eval_batch_owned(
            vec![[1.5, 0.0], [2.5, 0.0]],
            vec![vec![[0.0], [0.0]], vec![[0.0]]],
            3,
        ));
        assert_eq!(out, vec![6.5, 6.5]);
    }

    #[test]
    fn gumbel_phase_math_and_halving_rounding_match_expected() {
        assert_eq!(gumbel_phase_count(0), 1);
        assert_eq!(gumbel_phase_count(2), 1);
        assert_eq!(gumbel_phase_count(3), 2);
        assert_eq!(gumbel_phase_count(4), 2);
        assert_eq!(gumbel_phase_count(8), 3);
        assert_eq!(gumbel_phase_count(16), 4);
        assert_eq!(gumbel_phase_visits(32, 0, 2, 4), 4);

        let logits = [0.2f32, 1.5, -0.5, 0.8, 0.1];
        let mut called = 0usize;
        let mut floor_sched = GumbelHalving::new(&logits, 3, 0.0, HalvingRounding::Floor, || {
            called += 1;
            0.5
        });
        assert_eq!(called, 0, "zero noise_scale must not advance RNG");
        assert_eq!(floor_sched.active(), &[1, 3, 0]);
        assert_eq!(floor_sched.phases(), 2);

        let mut ceil_sched = floor_sched.clone();
        ceil_sched.rounding = HalvingRounding::Ceil;
        let sigma = GumbelSigma::new(50.0, 0.25);
        floor_sched.halve(
            &logits,
            4.0,
            sigma,
            |slot| if slot == 0 { 1.0 } else { 0.0 },
        );
        ceil_sched.halve(
            &logits,
            4.0,
            sigma,
            |slot| if slot == 0 { 1.0 } else { 0.0 },
        );
        assert_eq!(floor_sched.active(), &[0]);
        assert_eq!(ceil_sched.active(), &[0, 1]);
    }

    #[test]
    fn completed_q_policy_and_selection_guard_non_finite_values() {
        let sigma = GumbelSigma::new(50.0, 0.25);
        let (imp_logits, policy) = gumbel_completed_q_policy(
            &[4.0, 4.0, 0.0],
            &[3.2, 0.8, 0.0],
            &[4.0, 4.0, 0.0],
            &[0.5, 0.3, 0.2],
            &[0.0, 0.5, -0.5],
            0.5,
            sigma,
        );
        assert_eq!(policy.len(), 3);
        assert!((policy.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert_eq!(
            select_gumbel_root_index(&imp_logits, &policy, &[4.0, 4.0, 0.0], 0.0, || 0.5),
            0
        );
        assert_eq!(
            select_weighted_index(&[f32::NAN, f32::INFINITY, 0.0], 1.0, || 0.5),
            0
        );
        assert_eq!(select_weighted_index(&[1.0, 500.0], 0.06, || 0.5), 1);
        assert_eq!(
            select_weighted_index(&[0.0, 1.0, 0.0], 1.0, || 1.0 + 1e-3),
            1,
            "rounding fallthrough must return the last positive-weight index"
        );
    }

    #[test]
    fn gumbel_sanitizes_non_finite_scores_samples_and_v_mix_inputs() {
        assert!(sample_gumbel_from_unit(f32::NAN).is_finite());
        assert!(sample_gumbel_from_unit(f32::INFINITY).is_finite());
        assert!(sample_gumbel_from_unit(f32::NEG_INFINITY).is_finite());

        let logits = [f32::NAN, -1.0, 0.5, f32::INFINITY];
        let mut sched = GumbelHalving::new(&logits, 3, 0.0, HalvingRounding::Floor, || 0.5);
        assert_eq!(
            sched.active()[0],
            2,
            "+NaN and +Inf must not outrank finite action"
        );

        let sigma = GumbelSigma::new(50.0, 0.25);
        sched.halve(
            &logits,
            4.0,
            sigma,
            |slot| {
                if slot == 1 { 1.0 } else { f32::NAN }
            },
        );
        assert_eq!(
            sched.active(),
            &[1],
            "+NaN Q value must not outrank finite candidate during halving"
        );

        let (imp_logits, policy) = gumbel_completed_q_policy(
            &[4.0, f32::NAN, 2.0],
            &[f32::NAN, 1.0, 1.0],
            &[4.0, 2.0, 2.0],
            &[f32::INFINITY, 0.4, 0.6],
            &[0.2, 0.1, -0.3],
            f32::NAN,
            sigma,
        );
        assert!(imp_logits.iter().all(|v| v.is_finite()));
        assert!(policy.iter().all(|p| p.is_finite() && *p >= 0.0));
        assert!((policy.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }
}
