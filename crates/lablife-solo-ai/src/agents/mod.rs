mod greedy;
mod ismcts;
mod value;

use crate::agents::greedy::greedy_action_score;
use crate::agents::ismcts::run_so_ismcts_inner;
use crate::encoder::{MAX_CANDIDATE_ACTIONS, SoloActionEncodeCtx, quick_play_card_score_with_ctx};
use lablife_nn::softmax_in_place;
use lablife_solo::engine::{get_all_legal_actions, get_legal_actions};
use lablife_solo::types::{SoloAction, SoloPhase, SoloState, SplitMix64};
use std::cmp::Ordering;

pub use ismcts::{
    choose_action_with_q_policy, choose_action_with_q_policy_sims,
    choose_action_with_q_policy_sims_with_legal,
};
pub use value::{evaluate_state_lexicographic, is_progress_value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoloAgentTier {
    Random,
    Greedy,
    Ismcts32,
    Ismcts128,
    /// Matched-budget 128-sim perfect-information Oracle (zero 3× compute confound vs `Exp128`!).
    Oracle128,
    NeuralPolicy,
    AlphaZero,
    /// Matched-budget perfect-information `AlphaZero` Oracle (same `az_sims` as `AlphaZero`!).
    AlphaZeroOracle,
}

impl SoloAgentTier {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Random => "rnd",
            Self::Greedy => "grd",
            Self::Ismcts32 => "clb32",
            Self::Ismcts128 => "exp128",
            Self::Oracle128 => "orc128",
            Self::NeuralPolicy => "pol",
            Self::AlphaZero => "az",
            Self::AlphaZeroOracle => "az_orc",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SoloAgentConfig {
    pub tier: SoloAgentTier,
    pub c_puct: f32,
    /// Optional per-sim CRN base seed so paired counterfactual JSD sims draw identical hidden decks.
    pub crn_base_seed: Option<u64>,
}

impl SoloAgentConfig {
    pub const fn for_tier(tier: SoloAgentTier) -> Self {
        Self {
            tier,
            c_puct: 1.2,
            crn_base_seed: None,
        }
    }

    #[must_use]
    pub const fn with_crn_seed(mut self, seed: u64) -> Self {
        self.crn_base_seed = Some(seed);
        self
    }
}

/// Structured result from a CPU agent decision (`Random`, `Greedy`, `Ismcts32`, `Ismcts128`, `Oracle128`).
#[derive(Debug, Clone)]
pub struct SoloActionDecision {
    pub action: SoloAction,
    pub policy: Vec<(SoloAction, f32)>,
    pub q_gap: f32,
    pub q_consequence: f32,
    pub est_p_win: f32,
    pub is_forced: bool,
}

/// Descending `f32` comparator that sorts `NaN` strictly after all finite/infinite values so a
/// `NaN` score can never land at index `0` and poison `max_s` or `best_a`.
#[inline]
pub(crate) fn cmp_f32_desc_finite_first(a: f32, b: f32) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => b.total_cmp(&a),
    }
}

/// Returns the maximum finite value in `vals`, ignoring `NaN` and `±Inf`.
#[inline]
pub(crate) fn safe_max_finite(vals: impl Iterator<Item = f32>) -> Option<f32> {
    let mut best = f32::NEG_INFINITY;
    let mut found = false;
    for v in vals {
        if v.is_finite() && (!found || v > best) {
            best = v;
            found = true;
        }
    }
    found.then_some(best)
}

/// Converts `(action, score)` pairs into a `NaN`/`-Inf`-safe probability distribution via
/// `lablife_nn::softmax_in_place` at `temperature`.
pub(crate) fn softmax_action_scores(
    scored: &[(SoloAction, f32)],
    temperature: f32,
) -> Vec<(SoloAction, f32)> {
    let inv_t = 1.0 / temperature.max(1e-6);
    let mut probs: Vec<f32> = scored.iter().map(|&(_, s)| s * inv_t).collect();
    softmax_in_place(&mut probs);
    scored.iter().map(|&(a, _)| a).zip(probs).collect()
}

/// Converts visit-weighted `(action, visits, q)` entries into a `NaN`/`-Inf`-safe probability
/// distribution equivalent to `visits * exp((q - max_q) / temperature)` via `softmax_in_place`.
pub(crate) fn softmax_visit_weighted_q(
    entries: &[(SoloAction, u32, f32)],
    temperature: f32,
) -> Vec<(SoloAction, f32)> {
    let inv_t = 1.0 / temperature.max(1e-6);
    let mut probs: Vec<f32> = entries
        .iter()
        .map(|&(_, v, q)| q * inv_t + (v.max(1) as f32).ln())
        .collect();
    softmax_in_place(&mut probs);
    entries.iter().map(|&(a, _, _)| a).zip(probs).collect()
}

/// Selects an action and returns a structured `SoloActionDecision`.
pub fn choose_action_with_policy(
    state: &SoloState,
    cfg: SoloAgentConfig,
    rng: &mut SplitMix64,
) -> SoloActionDecision {
    choose_action_with_policy_inner(state, None, cfg, rng)
}

/// Same as `choose_action_with_policy`, reusing caller-computed `legal` (`MAX_CANDIDATE_ACTIONS`)
/// on capped tiers (`Greedy` / `Ismcts*`) to avoid computing `get_legal_actions` twice per move.
pub fn choose_action_with_policy_with_legal(
    state: &SoloState,
    legal: &[SoloAction],
    cfg: SoloAgentConfig,
    rng: &mut SplitMix64,
) -> SoloActionDecision {
    choose_action_with_policy_inner(state, Some(legal), cfg, rng)
}

fn choose_action_with_policy_inner(
    state: &SoloState,
    precomputed_legal: Option<&[SoloAction]>,
    cfg: SoloAgentConfig,
    rng: &mut SplitMix64,
) -> SoloActionDecision {
    match cfg.tier {
        SoloAgentTier::Random => {
            let legal = get_all_legal_actions(state);
            let is_forced = legal.len() <= 1;
            let idx = rng.gen_range_usize(legal.len());
            let act = legal[idx];
            let p = 1.0 / legal.len().max(1) as f32;
            let policy = legal.into_iter().map(|a| (a, p)).collect();
            SoloActionDecision {
                action: act,
                policy,
                q_gap: 0.0,
                q_consequence: 0.0,
                est_p_win: 0.5,
                is_forced,
            }
        }
        SoloAgentTier::Greedy => {
            let owned_legal: Vec<SoloAction>;
            let legal: &[SoloAction] = if let Some(l) = precomputed_legal {
                l
            } else {
                owned_legal = get_legal_actions(state, MAX_CANDIDATE_ACTIONS);
                &owned_legal
            };
            if legal.len() <= 1 {
                let a = legal.first().copied().unwrap_or(SoloAction::DeclinePower);
                let q = greedy_action_score(state, a);
                return SoloActionDecision {
                    action: a,
                    policy: vec![(a, 1.0)],
                    q_gap: 0.0,
                    q_consequence: 0.0,
                    est_p_win: f32::midpoint(q, 1.0).clamp(0.06, 0.94),
                    is_forced: true,
                };
            }
            // Real 1-turn macro lookahead on `PlayCard` via hoisted `quick_play_card_score_with_ctx`!
            let is_play = matches!(state.phase, SoloPhase::PlayCard { .. });
            let play_ctx = is_play.then(|| SoloActionEncodeCtx::new(state));
            let mut scored: Vec<(SoloAction, f32)> = legal
                .iter()
                .copied()
                .map(|a| {
                    let s = if let (
                        Some(ctx),
                        SoloAction::PlayCard {
                            card_id,
                            coord,
                            rotation,
                        },
                    ) = (&play_ctx, a)
                    {
                        quick_play_card_score_with_ctx(state, ctx, card_id, coord, rotation)
                    } else {
                        greedy_action_score(state, a)
                    };
                    (a, s)
                })
                .collect();
            scored.sort_by(|a, b| cmp_f32_desc_finite_first(a.1, b.1));
            let best_a = scored[0].0;
            let q_best = scored[0].1;
            let q_2nd = scored[1].1;
            let q_med = scored[scored.len() / 2].1;
            let q_gap = if q_best.is_finite() && q_2nd.is_finite() {
                (q_best - q_2nd).max(0.0)
            } else {
                0.0
            };
            let q_consequence = if q_best.is_finite() && q_med.is_finite() {
                (q_best - q_med).max(0.0)
            } else {
                0.0
            };
            let policy = softmax_action_scores(&scored, 0.12);
            let z = evaluate_state_lexicographic(state);
            SoloActionDecision {
                action: best_a,
                policy,
                q_gap,
                q_consequence,
                est_p_win: ((z + 0.75) / 1.50).clamp(0.06, 0.94),
                is_forced: false,
            }
        }
        SoloAgentTier::Ismcts32
        | SoloAgentTier::Ismcts128
        | SoloAgentTier::Oracle128
        | SoloAgentTier::NeuralPolicy
        | SoloAgentTier::AlphaZero
        | SoloAgentTier::AlphaZeroOracle => {
            let (sims, rollout_cap, oracle) = match cfg.tier {
                SoloAgentTier::Ismcts128 => (128usize, 22usize, false),
                SoloAgentTier::Oracle128 | SoloAgentTier::AlphaZeroOracle => {
                    (128usize, 22usize, true)
                }
                SoloAgentTier::Ismcts32
                | SoloAgentTier::Random
                | SoloAgentTier::Greedy
                | SoloAgentTier::NeuralPolicy
                | SoloAgentTier::AlphaZero => (32usize, 14usize, false),
            };
            run_so_ismcts_inner(
                state,
                precomputed_legal,
                sims,
                rollout_cap,
                cfg.c_puct,
                oracle,
                false,
                false,
                cfg.crn_base_seed,
                rng,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn softmax_and_desc_sort_never_poison_on_nan_or_neg_inf() {
        let a0 = SoloAction::DeclinePower;
        let a1 = SoloAction::PowerGusto;
        let a2 = SoloAction::PowerGreed;

        // NaN must sort AFTER finite values so scored[0] is never poisoned!
        let mut mixed = vec![(a0, f32::NAN), (a1, 0.42), (a2, f32::NEG_INFINITY)];
        mixed.sort_by(|a, b| cmp_f32_desc_finite_first(a.1, b.1));
        assert_eq!(mixed[0].0, a1);
        assert_eq!(mixed[2].0, a0);

        // Softmax over mixed [finite, -Inf, NaN] puts full finite mass on finite entry
        let p_mixed = softmax_action_scores(&mixed, 0.12);
        assert!(p_mixed.iter().all(|&(_, p)| p.is_finite() && p >= 0.0));
        let sum_m: f32 = p_mixed.iter().map(|&(_, p)| p).sum();
        assert!((sum_m - 1.0).abs() < 1e-5);
        assert!((p_mixed[0].1 - 1.0).abs() < 1e-5);

        // All non-finite [NaN, -Inf, NaN] falls back cleanly to uniform probabilities (zero NaN/panic)
        let all_bad = vec![(a0, f32::NAN), (a1, f32::NEG_INFINITY), (a2, f32::NAN)];
        let p_bad = softmax_action_scores(&all_bad, 0.12);
        assert!(p_bad.iter().all(|&(_, p)| p.is_finite() && p >= 0.0));
        let sum_b: f32 = p_bad.iter().map(|&(_, p)| p).sum();
        assert!((sum_b - 1.0).abs() < 1e-5);

        // Visit-weighted Q softmax also resists NaN and -Inf cleanly
        let vw_bad = vec![(a0, 4, f32::NAN), (a1, 2, -0.1), (a2, 1, f32::NEG_INFINITY)];
        let p_vw = softmax_visit_weighted_q(&vw_bad, 0.035);
        assert!(p_vw.iter().all(|&(_, p)| p.is_finite() && p >= 0.0));
        let sum_vw: f32 = p_vw.iter().map(|&(_, p)| p).sum();
        assert!((sum_vw - 1.0).abs() < 1e-5);
        assert!((p_vw[1].1 - 1.0).abs() < 1e-5);

        let vw_all_bad = vec![(a0, 3, f32::NEG_INFINITY), (a1, 5, f32::NAN)];
        let p_vw_all = softmax_visit_weighted_q(&vw_all_bad, 0.035);
        assert!(p_vw_all.iter().all(|&(_, p)| p.is_finite() && p >= 0.0));
        let sum_vwa: f32 = p_vw_all.iter().map(|&(_, p)| p).sum();
        assert!((sum_vwa - 1.0).abs() < 1e-5);
    }
}
