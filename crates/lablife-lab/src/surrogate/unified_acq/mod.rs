//! Game-agnostic unified Bayesian sequential batch acquisition kernel.
//!
//! Unifies frontier exploitation and uncertainty-driven coverage under a single randomized
//! posterior-sampling distribution with sequential conditional Gaussian rank-one updating
//! (Kriging Believer). Supports Gaussian and variance-normalized Student-t scaling, 1D/2D
//! utopia-referenced augmented Chebyshev Pareto scalarization with frozen domain scales,
//! single-shot TS and truncated scalarized Top-Two TS, heterogeneous cost budgets, group floor
//! constraints, isolated per-step keyed CRN streams, and explicit numerical diagnostics.

mod math;
#[cfg(test)]
mod tests;

pub use math::{StreamRng, cholesky_lower_with_diagnostics, draw_correlated_vector};

use crate::error::{LabError, LabResult};
use serde::{Deserialize, Serialize};

/// Golden ratio conjugate `(sqrt(5) - 1) / 2` for low-discrepancy Pareto trade-off weights.
const PHI_CONJ: f64 = 0.618_033_988_749_894_9;
/// Upper bound on candidate group identifiers to prevent unchecked allocation `DoS`.
const MAX_GROUPS: usize = 4096;
/// Upper bound on TTTS challenger retries per step so per-step RNG tags stay strictly disjoint.
const MAX_TTTS_RETRIES: usize = 1024;

/// Sampling tail distribution applied to posterior draws.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AcqDistribution {
    /// Standard calibrated Gaussian posterior sampling (`scale_mult = kappa`).
    Gaussian,
    /// Variance-normalized heavy-tailed Student-t scaling (`scale_mult = kappa * sqrt((nu - 2) / u)`
    /// for `u ~ ChiSq(nu)`, `nu > 2`, capped at `8 * kappa` for numerical hygiene).
    StudentT { df_nu: f64 },
}

/// Action-selection rule over each posterior landscape draw.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AcqSelector {
    /// Single-shot Thompson Sampling over queryable (`eligible && !converged`) actions.
    Thompson,
    /// Truncated scalarized Top-Two Thompson Sampling for re-measurable noisy arms:
    /// retains converged incumbents in winner comparison `I1`, selects `I1` with probability
    /// `beta` (when queryable), otherwise resamples with fixed preference weight `lambda_t`
    /// up to `max_retries` times to find queryable challenger `I2 != I1` (falling back to the
    /// strongest queryable alternative if exhausted).
    TruncatedTopTwo { beta: f64, max_retries: usize },
}

/// Multi-objective scalarization rule for 2D `(obj0, obj1)` landscapes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ScalarizationMode {
    /// Augmented Chebyshev scalarization with randomized golden-ratio low-discrepancy weights.
    GoldenRatioChebyshev { rho: f64 },
    /// Augmented Chebyshev scalarization with i.i.d. uniform `(0, 1)` weights.
    UniformChebyshev { rho: f64 },
    /// Standardized weighted linear sum with randomized golden-ratio weights.
    LinearWeighted,
}

/// Stopping rule for a sequential acquisition batch.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AcqBudget {
    /// Select up to `max_picks` actions.
    Count(usize),
    /// Select actions while cumulative `cost <= max_cost`, capped at `max_picks`.
    /// When `allow_overshoot_first` is true, the first pick may exceed `max_cost` so batches
    /// never return empty if every candidate exceeds `max_cost`.
    CostLimit {
        max_cost: f64,
        max_picks: usize,
        allow_overshoot_first: bool,
    },
}

/// Static candidate metadata supplied to [`select_unified_batch`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AcqCandidateSpec {
    pub group: usize,
    pub cost: f64,
    pub eligible: bool,
    /// Under `TruncatedTopTwo`, converged arms remain as comparison incumbents `I1` while
    /// forcing a queryable (`!converged`) challenger pick. Under `Thompson`, converged arms
    /// are excluded from selection.
    pub converged: bool,
}

/// One action's joint posterior realization produced by a [`PosteriorAdapter`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct JointActionDraw {
    pub obj0: f64,
    pub obj1: f64,
    pub feasible: bool,
    /// Fallback tie-break preference score used only if every eligible action draws infeasible.
    pub feasibility_prob: f64,
}

/// Observable numerical and algorithmic counters emitted by every acquisition batch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcqDiagnostics {
    pub jitter_escalations: usize,
    pub cholesky_fallbacks: usize,
    pub nonfinite_draws: usize,
    pub ttts_challenger_requests: usize,
    pub ttts_challenger_resamples: usize,
    pub ttts_runner_up_fallbacks: usize,
    pub constrained_floor_picks: usize,
    pub feasibility_fallbacks: usize,
}

/// Configuration for [`select_unified_batch`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedAcqConfig {
    pub distribution: AcqDistribution,
    /// Overall exploration radius multiplier (`1.0` = exact posterior calibration).
    pub kappa: f64,
    pub selector: AcqSelector,
    pub scalarization: ScalarizationMode,
    pub budget: AcqBudget,
    /// Enables sequential conditional Gaussian rank-one updating (Kriging Believer) after picks.
    pub enable_kriging_believer: bool,
    /// Per-group minimum required counts (empty = no floor constraints; supported with `Count`).
    pub group_floors: Vec<usize>,
    /// Existing group counts prior to this batch (`0` for per-batch floors; cumulative counts
    /// for cumulative calibration-pair floors).
    pub group_initial_counts: Vec<usize>,
    pub seed: u64,
}

impl Default for UnifiedAcqConfig {
    fn default() -> Self {
        Self {
            distribution: AcqDistribution::Gaussian,
            kappa: 1.0,
            selector: AcqSelector::Thompson,
            scalarization: ScalarizationMode::GoldenRatioChebyshev { rho: 0.05 },
            budget: AcqBudget::Count(8),
            enable_kriging_believer: true,
            group_floors: Vec::new(),
            group_initial_counts: Vec::new(),
            seed: 2026,
        }
    }
}

/// Output of [`select_unified_batch`].
#[derive(Debug, Clone, PartialEq)]
pub struct UnifiedBatchResult {
    pub selected_indices: Vec<usize>,
    pub total_cost: f64,
    pub diagnostics: AcqDiagnostics,
}

/// Domain-specific posterior adapter decoupled from the unified acquisition kernel.
pub trait PosteriorAdapter {
    /// Exact candidate count expected by this adapter (`== candidates.len()`).
    fn candidate_count(&self) -> usize;
    fn num_objectives(&self) -> usize;
    fn objective_scales(&self) -> [f64; 2];
    fn draw_joint_landscape(
        &self,
        scale_mult: f64,
        rng: &mut StreamRng,
        diag: &mut AcqDiagnostics,
        out: &mut [JointActionDraw],
    );
    fn apply_fantasy_update(&mut self, action_idx: usize, diag: &mut AcqDiagnostics);
}

fn validate_inputs(
    candidates: &[AcqCandidateSpec],
    adapter_candidates: usize,
    adapter_objectives: usize,
    cfg: &UnifiedAcqConfig,
) -> LabResult<usize> {
    if !(1..=2).contains(&adapter_objectives) {
        return Err(LabError::InvalidFactorSpace(format!(
            "adapter num_objectives must be 1 or 2, got {adapter_objectives}"
        )));
    }
    if adapter_candidates != candidates.len() {
        return Err(LabError::InvalidFactorSpace(format!(
            "candidate length {} does not match adapter candidate_count {}",
            candidates.len(),
            adapter_candidates
        )));
    }
    if !cfg.kappa.is_finite() || cfg.kappa < 0.0 {
        return Err(LabError::InvalidFactorSpace(format!(
            "kappa must be finite and >= 0, got {}",
            cfg.kappa
        )));
    }
    if let AcqDistribution::StudentT { df_nu } = cfg.distribution
        && (!df_nu.is_finite() || df_nu <= 2.0)
    {
        return Err(LabError::InvalidFactorSpace(format!(
            "Student-t df_nu must be finite and > 2.0, got {df_nu}"
        )));
    }
    if let AcqSelector::TruncatedTopTwo { beta, max_retries } = cfg.selector {
        if !beta.is_finite() || !(0.0..=1.0).contains(&beta) {
            return Err(LabError::InvalidFactorSpace(format!(
                "TruncatedTopTwo beta must be finite in [0, 1], got {beta}"
            )));
        }
        if max_retries > MAX_TTTS_RETRIES {
            return Err(LabError::InvalidFactorSpace(format!(
                "TruncatedTopTwo max_retries {max_retries} exceeds MAX_TTTS_RETRIES ({MAX_TTTS_RETRIES})"
            )));
        }
    }
    match cfg.scalarization {
        ScalarizationMode::GoldenRatioChebyshev { rho }
        | ScalarizationMode::UniformChebyshev { rho } => {
            if !rho.is_finite() || rho < 0.0 {
                return Err(LabError::InvalidFactorSpace(format!(
                    "Chebyshev rho must be finite and >= 0, got {rho}"
                )));
            }
        }
        ScalarizationMode::LinearWeighted => {}
    }
    if let AcqBudget::CostLimit { max_cost, .. } = cfg.budget {
        if !max_cost.is_finite() || max_cost < 0.0 {
            return Err(LabError::InvalidFactorSpace(format!(
                "CostLimit max_cost must be finite and >= 0, got {max_cost}"
            )));
        }
        if cfg.group_floors.iter().any(|&f| f > 0) {
            return Err(LabError::InvalidFactorSpace(
                "CostLimit combined with non-zero group_floors is unsupported; use Count budget"
                    .to_owned(),
            ));
        }
    }
    if cfg.group_floors.len() > MAX_GROUPS || cfg.group_initial_counts.len() > MAX_GROUPS {
        return Err(LabError::InvalidFactorSpace(format!(
            "group floor configuration exceeds MAX_GROUPS ({MAX_GROUPS})"
        )));
    }
    let mut n_groups = cfg.group_floors.len().max(cfg.group_initial_counts.len());
    for (idx, c) in candidates.iter().enumerate() {
        if !c.cost.is_finite() || c.cost < 0.0 {
            return Err(LabError::InvalidFactorSpace(format!(
                "candidate {idx} cost must be finite and >= 0, got {}",
                c.cost
            )));
        }
        let g_next = c.group.checked_add(1).ok_or_else(|| {
            LabError::InvalidFactorSpace(format!("candidate {idx} group id overflow"))
        })?;
        if g_next > MAX_GROUPS {
            return Err(LabError::InvalidFactorSpace(format!(
                "candidate {idx} group {} exceeds MAX_GROUPS ({MAX_GROUPS})",
                c.group
            )));
        }
        n_groups = n_groups.max(g_next);
    }
    Ok(n_groups)
}

pub(super) fn sample_scale_mult(dist: AcqDistribution, kappa: f64, rng: &mut StreamRng) -> f64 {
    match dist {
        AcqDistribution::Gaussian => kappa,
        AcqDistribution::StudentT { df_nu } => {
            let u = rng.next_chi_sq(df_nu).max(1e-12);
            let raw = kappa * ((df_nu - 2.0) / u).sqrt();
            raw.min(8.0 * kappa.max(1e-6))
        }
    }
}

fn draw_tie_hash(seed: u64, step: usize, idx: usize) -> u64 {
    let mut x = seed
        ^ (step as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (idx as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[derive(Debug, Clone, Copy, Default)]
struct RankedDrawPick {
    /// Best overall candidate (may be converged under `TruncatedTopTwo`).
    overall_best: Option<usize>,
    /// Strongest queryable (`!converged` and affordable) candidate.
    queryable_best1: Option<usize>,
    /// Second strongest queryable (`!converged` and affordable) candidate.
    queryable_best2: Option<usize>,
}

fn update_top_two(
    best1: &mut Option<(f64, u64, usize)>,
    best2: &mut Option<(f64, u64, usize)>,
    cand: (f64, u64, usize),
) {
    let better = |a: (f64, u64, usize), b: (f64, u64, usize)| {
        a.0.total_cmp(&b.0).then_with(|| b.1.cmp(&a.1)).is_gt()
    };
    if best1.is_none_or(|b1| better(cand, b1)) {
        *best2 = *best1;
        *best1 = Some(cand);
    } else if best2.is_none_or(|b2| better(cand, b2)) {
        *best2 = Some(cand);
    }
}

fn is_valid_draw(d: &JointActionDraw, n_obj: usize) -> bool {
    d.obj0.is_finite() && (n_obj < 2 || d.obj1.is_finite()) && d.feasibility_prob.is_finite()
}

#[allow(clippy::too_many_arguments)]
fn score_draw_and_rank(
    draws: &[JointActionDraw],
    candidates: &[AcqCandidateSpec],
    picked: &[bool],
    allowed_groups: Option<&[bool]>,
    remaining_budget: Option<f64>,
    allow_converged_incumbent: bool,
    n_obj: usize,
    scales: [f64; 2],
    scalarization: ScalarizationMode,
    lambda: f64,
    seed: u64,
    step: usize,
    diag: &mut AcqDiagnostics,
) -> RankedDrawPick {
    let is_queryable = |i: usize| -> bool {
        let c = &candidates[i];
        if !c.eligible || picked[i] || c.converged {
            return false;
        }
        if let Some(rem) = remaining_budget
            && c.cost > rem + 1e-9
        {
            return false;
        }
        if let Some(mask) = allowed_groups
            && !mask.get(c.group).copied().unwrap_or(false)
        {
            return false;
        }
        true
    };
    let in_pool = |i: usize| -> bool {
        if is_queryable(i) {
            return true;
        }
        let c = &candidates[i];
        if !allow_converged_incumbent || !c.eligible || !c.converged {
            return false;
        }
        allowed_groups.is_none_or(|mask| mask.get(c.group).copied().unwrap_or(false))
    };

    let mut any_feasible_queryable = false;
    let mut utopia0 = f64::NEG_INFINITY;
    let mut utopia1 = f64::NEG_INFINITY;
    for (i, d) in draws.iter().enumerate() {
        if !in_pool(i) {
            continue;
        }
        if !is_valid_draw(d, n_obj) {
            diag.nonfinite_draws += 1;
            continue;
        }
        if d.feasible {
            if is_queryable(i) {
                any_feasible_queryable = true;
            }
            utopia0 = utopia0.max(d.obj0);
            if n_obj >= 2 {
                utopia1 = utopia1.max(d.obj1);
            }
        }
    }

    if !any_feasible_queryable {
        diag.feasibility_fallbacks += 1;
        let mut o1: Option<(f64, u64, usize)> = None;
        let mut o2: Option<(f64, u64, usize)> = None;
        let mut q1: Option<(f64, u64, usize)> = None;
        let mut q2: Option<(f64, u64, usize)> = None;
        for (i, d) in draws.iter().enumerate() {
            if !in_pool(i) || !is_valid_draw(d, n_obj) {
                continue;
            }
            let key = (d.feasibility_prob, draw_tie_hash(seed, step, i), i);
            update_top_two(&mut o1, &mut o2, key);
            if is_queryable(i) {
                update_top_two(&mut q1, &mut q2, key);
            }
        }
        return RankedDrawPick {
            overall_best: o1.map(|x| x.2),
            queryable_best1: q1.map(|x| x.2),
            queryable_best2: q2.map(|x| x.2),
        };
    }

    let s0 = scales[0].max(1e-9);
    let s1 = scales[1].max(1e-9);
    let w0 = lambda.clamp(0.0, 1.0);
    let w1 = 1.0 - w0;

    let mut o1: Option<(f64, u64, usize)> = None;
    let mut o2: Option<(f64, u64, usize)> = None;
    let mut q1: Option<(f64, u64, usize)> = None;
    let mut q2: Option<(f64, u64, usize)> = None;
    for (i, d) in draws.iter().enumerate() {
        if !in_pool(i) || !d.feasible || !is_valid_draw(d, n_obj) {
            continue;
        }
        let score = if n_obj <= 1 {
            d.obj0 / s0
        } else {
            let d0 = ((utopia0 - d.obj0) / s0).max(0.0);
            let d1 = ((utopia1 - d.obj1) / s1).max(0.0);
            match scalarization {
                ScalarizationMode::GoldenRatioChebyshev { rho }
                | ScalarizationMode::UniformChebyshev { rho } => {
                    -(w0 * d0).max(w1 * d1) - rho * (w0 * d0 + w1 * d1)
                }
                ScalarizationMode::LinearWeighted => -(w0 * d0 + w1 * d1),
            }
        };
        if !score.is_finite() {
            diag.nonfinite_draws += 1;
            continue;
        }
        let key = (score, draw_tie_hash(seed, step, i), i);
        update_top_two(&mut o1, &mut o2, key);
        if is_queryable(i) {
            update_top_two(&mut q1, &mut q2, key);
        }
    }
    RankedDrawPick {
        overall_best: o1.map(|x| x.2),
        queryable_best1: q1.map(|x| x.2),
        queryable_best2: q2.map(|x| x.2),
    }
}

/// Runs unified sequential Bayesian batch acquisition over `candidates` using `adapter`.
pub fn select_unified_batch<A: PosteriorAdapter>(
    candidates: &[AcqCandidateSpec],
    adapter: &mut A,
    cfg: &UnifiedAcqConfig,
) -> LabResult<UnifiedBatchResult> {
    let n_groups = validate_inputs(
        candidates,
        adapter.candidate_count(),
        adapter.num_objectives(),
        cfg,
    )?;
    let n = candidates.len();
    let (max_picks, max_cost, allow_overshoot_first) = match cfg.budget {
        AcqBudget::Count(k) => (k.min(n), f64::INFINITY, true),
        AcqBudget::CostLimit {
            max_cost,
            max_picks,
            allow_overshoot_first,
        } => (max_picks.min(n), max_cost, allow_overshoot_first),
    };
    let mut diag = AcqDiagnostics::default();
    if max_picks == 0 || n == 0 {
        return Ok(UnifiedBatchResult {
            selected_indices: Vec::new(),
            total_cost: 0.0,
            diagnostics: diag,
        });
    }

    let mut group_counts = vec![0usize; n_groups];
    for (g, &init) in cfg.group_initial_counts.iter().enumerate() {
        if g < n_groups {
            group_counts[g] = init;
        }
    }

    let mut picked = vec![false; n];
    let mut selected_indices = Vec::with_capacity(max_picks);
    let mut total_cost = 0.0;
    let mut draws = vec![JointActionDraw::default(); n];

    let mut rng_scalar = StreamRng::from_seed_tag(cfg.seed, 2);
    let phase0 = rng_scalar.next_f64();

    let n_obj = adapter.num_objectives();
    let scales = adapter.objective_scales();
    let allow_conv = matches!(cfg.selector, AcqSelector::TruncatedTopTwo { .. });

    for step in 0..max_picks {
        let remaining_budget =
            if !max_cost.is_finite() || (selected_indices.is_empty() && allow_overshoot_first) {
                None
            } else {
                Some((max_cost - total_cost).max(0.0))
            };

        let mut avail_by_group = vec![0usize; n_groups];
        for (i, c) in candidates.iter().enumerate() {
            let affordable = remaining_budget.is_none_or(|rem| c.cost <= rem + 1e-9);
            if c.eligible && !picked[i] && !c.converged && affordable && c.group < n_groups {
                avail_by_group[c.group] += 1;
            }
        }
        let mut total_deficit = 0usize;
        let mut deficit_groups = vec![false; n_groups];
        for g in 0..n_groups {
            let floor = cfg.group_floors.get(g).copied().unwrap_or(0);
            let need = floor.saturating_sub(group_counts[g]).min(avail_by_group[g]);
            if need > 0 {
                total_deficit += need;
                deficit_groups[g] = true;
            }
        }
        let rem_slots = max_picks.saturating_sub(selected_indices.len());
        let enforce_floor = total_deficit > 0 && total_deficit >= rem_slots;
        let allowed_groups = enforce_floor.then_some(deficit_groups.as_slice());

        let lambda = match cfg.scalarization {
            ScalarizationMode::GoldenRatioChebyshev { .. } | ScalarizationMode::LinearWeighted => {
                (phase0 + (step as f64) * PHI_CONJ).fract()
            }
            ScalarizationMode::UniformChebyshev { .. } => rng_scalar.next_f64(),
        };

        // Strictly isolated per-step keyed streams (M3): scale, posterior, TTTS coin, retries.
        let step_base = (step as u64).wrapping_mul(0x1_0000);
        let mut rng_scale = StreamRng::from_seed_tag(cfg.seed, step_base.wrapping_add(10));
        let mut rng_post = StreamRng::from_seed_tag(cfg.seed, step_base.wrapping_add(20));
        let mut rng_ttts = StreamRng::from_seed_tag(cfg.seed, step_base.wrapping_add(30));

        let s_mult = sample_scale_mult(cfg.distribution, cfg.kappa, &mut rng_scale);
        adapter.draw_joint_landscape(s_mult, &mut rng_post, &mut diag, &mut draws);

        let ranked = score_draw_and_rank(
            &draws,
            candidates,
            &picked,
            allowed_groups,
            remaining_budget,
            allow_conv,
            n_obj,
            scales,
            cfg.scalarization,
            lambda,
            cfg.seed,
            step,
            &mut diag,
        );
        let Some(first) = ranked.overall_best else {
            break;
        };

        let chosen = match cfg.selector {
            AcqSelector::Thompson => ranked.queryable_best1,
            AcqSelector::TruncatedTopTwo { beta, max_retries } => {
                let first_is_queryable = !candidates[first].converged && !picked[first];
                let must_challenge = !first_is_queryable || rng_ttts.next_f64() >= beta;
                if must_challenge {
                    diag.ttts_challenger_requests += 1;
                    let mut challenger: Option<usize> = None;
                    for retry in 0..max_retries {
                        diag.ttts_challenger_resamples += 1;
                        let r_tag = step_base.wrapping_add(100 + (retry as u64) * 2);
                        let mut rng_rs = StreamRng::from_seed_tag(cfg.seed, r_tag);
                        let mut rng_rp = StreamRng::from_seed_tag(cfg.seed, r_tag + 1);
                        let s_r = sample_scale_mult(cfg.distribution, cfg.kappa, &mut rng_rs);
                        adapter.draw_joint_landscape(s_r, &mut rng_rp, &mut diag, &mut draws);
                        let r_pick = score_draw_and_rank(
                            &draws,
                            candidates,
                            &picked,
                            allowed_groups,
                            remaining_budget,
                            allow_conv,
                            n_obj,
                            scales,
                            cfg.scalarization,
                            lambda,
                            cfg.seed.wrapping_add(1_000 + retry as u64),
                            step,
                            &mut diag,
                        );
                        if let Some(cand) = r_pick.overall_best
                            && cand != first
                            && !candidates[cand].converged
                            && !picked[cand]
                        {
                            challenger = Some(cand);
                            break;
                        }
                    }
                    if let Some(ch) = challenger {
                        Some(ch)
                    } else {
                        diag.ttts_runner_up_fallbacks += 1;
                        // Strongest queryable alternative distinct from `first`, else `first` if queryable.
                        ranked
                            .queryable_best1
                            .filter(|&j| j != first)
                            .or(ranked.queryable_best2)
                            .or(ranked.queryable_best1)
                    }
                } else {
                    Some(first)
                }
            }
        };

        let Some(pick_idx) = chosen else {
            break;
        };
        if enforce_floor {
            diag.constrained_floor_picks += 1;
        }
        picked[pick_idx] = true;
        selected_indices.push(pick_idx);
        total_cost += candidates[pick_idx].cost;
        if candidates[pick_idx].group < n_groups {
            let g = candidates[pick_idx].group;
            group_counts[g] = group_counts[g].saturating_add(1);
        }
        if cfg.enable_kriging_believer {
            adapter.apply_fantasy_update(pick_idx, &mut diag);
        }
    }

    Ok(UnifiedBatchResult {
        selected_indices,
        total_cost,
        diagnostics: diag,
    })
}
