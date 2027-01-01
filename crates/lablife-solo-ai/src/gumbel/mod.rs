mod batch;
mod cache;
mod obs_hash;
mod tree;

use crate::agents::evaluate_state_lexicographic;
use crate::encoder::{
    ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS, encode_solo_rule_features,
    encode_solo_state_and_actions_into,
};
use crate::fast_net::{SoloFastNet, SoloFastWorkspace, SoloNetEval, SoloRuleCache};
use crate::gumbel::cache::{eval_root_cached, new_leaf_cache};
use crate::gumbel::tree::{
    ObsEdge, ObsNode, compute_pwin_mix, compute_v_mix, edge_completed_q, simulate_from_root_edge,
};
use lablife_nn::{gumbel_sigma_scaled, sample_gumbel_from_unit, softmax_in_place};
use lablife_solo::SoloError;
use lablife_solo::engine::{apply_action_mut, get_legal_actions};
use lablife_solo::types::{SoloAction, SoloOutcome, SoloPhase, SoloState, SplitMix64};

pub use batch::{SearchStepStatus, SoloSearchStepper};
pub use obs_hash::active_obs_hash;

/// Exact blended MCTS leaf & terminal value target in `[-1.0, +1.0]`:
/// `V_mcts = 0.65 * (2 * p_win - 1) + 0.35 * val_z`.
#[inline]
pub fn mcts_value_from_heads(val_z: f32, val_pwin: f32) -> f32 {
    (0.65 * (2.0 * val_pwin - 1.0) + 0.35 * val_z).clamp(-1.0, 1.0)
}

/// Terminal MCTS value on the exact same linear scale as `mcts_value_from_heads`.
#[inline]
pub fn terminal_mcts_value(state: &SoloState) -> (f32, f32, f32) {
    let z = evaluate_state_lexicographic(state);
    let p_win = if matches!(
        state.phase,
        SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        }
    ) {
        1.0
    } else {
        0.0
    };
    (mcts_value_from_heads(z, p_win), z, p_win)
}

/// Controls which root feature buffers `run_solo_gumbel_mcts_with_cache` returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoloFeatureRecording {
    /// Pure evaluation / benchmarks: allocate nothing.
    None,
    /// Fast value-only self-play turns: return `input_feat` only, skipping the ~28.7 KB `action_feats` clone!
    InputOnly,
    /// Full policy+value self-play turns: return both `input_feat` and `action_feats`.
    Full,
}

/// Configuration for Observation-Keyed Single-Observer Gumbel-16 MCTS.
#[derive(Debug, Clone, Copy)]
pub struct SoloGumbelConfig {
    /// `0` = raw neural policy (`pol`), `16..=128` = Gumbel Sequential Halving + Observation-Keyed PUCT.
    pub sims: usize,
    pub gumbel_top_k: usize,
    pub c_puct: f32,
    /// Scale multiplier on root Gumbel(0, 1) noise (`0.0` for deterministic eval, `0.20..0.45` for self-play).
    pub gumbel_noise_scale: f32,
    pub sample_from_improved_policy: bool,
    pub oracle_perfect_info: bool,
    /// Controls root feature recording (`None` for eval/bench, `InputOnly` for fast turns, `Full` for full turns).
    pub record_features: SoloFeatureRecording,
    /// Optional per-sim CRN base seed so paired counterfactual JSD sims draw identical hidden decks.
    pub crn_base_seed: Option<u64>,
}

impl SoloGumbelConfig {
    pub const fn policy_only() -> Self {
        Self {
            sims: 0,
            gumbel_top_k: 16,
            c_puct: 1.25,
            gumbel_noise_scale: 0.0,
            sample_from_improved_policy: false,
            oracle_perfect_info: false,
            record_features: SoloFeatureRecording::None,
            crn_base_seed: None,
        }
    }

    pub const fn eval_az(sims: usize) -> Self {
        Self {
            sims,
            gumbel_top_k: 16,
            c_puct: 1.25,
            gumbel_noise_scale: 0.0,
            sample_from_improved_policy: false,
            oracle_perfect_info: false,
            record_features: SoloFeatureRecording::None,
            crn_base_seed: None,
        }
    }

    pub const fn eval_az_oracle(sims: usize) -> Self {
        Self {
            sims,
            gumbel_top_k: 16,
            c_puct: 1.25,
            gumbel_noise_scale: 0.0,
            sample_from_improved_policy: false,
            oracle_perfect_info: true,
            record_features: SoloFeatureRecording::None,
            crn_base_seed: None,
        }
    }

    pub const fn selfplay(sims: usize, noise_scale: f32) -> Self {
        Self::selfplay_with_k(sims, 20, noise_scale)
    }

    pub const fn selfplay_with_k(sims: usize, gumbel_top_k: usize, noise_scale: f32) -> Self {
        Self {
            sims,
            gumbel_top_k,
            c_puct: 1.25,
            gumbel_noise_scale: noise_scale,
            sample_from_improved_policy: false,
            oracle_perfect_info: false,
            record_features: SoloFeatureRecording::Full,
            crn_base_seed: None,
        }
    }
}

/// Result of a single Gumbel-16 MCTS (or raw policy) root search.
#[derive(Debug, Clone)]
pub struct SoloSearchOutcome {
    pub action: SoloAction,
    pub improved_policy: Vec<(SoloAction, f32)>,
    /// `Q_best - Q_2nd` over visited actions (preferring `visits >= 2`).
    pub q_gap: f32,
    /// `Q_best - Q_median` over all root actions using completed Q values (decision consequence!).
    pub q_consequence: f32,
    /// Search-backed root win probability (`pwin_mix` for `sims > 0`, raw `val_pwin` for `sims == 0`).
    pub est_p_win: f32,
    /// Unsearched raw prior `val_pwin` from the root neural evaluation.
    pub root_prior_pwin: f32,
    pub root_val_z: f32,
    /// `true` when `root_legal.len() == 1` (forced hallway / single-target step; skipped from replay!).
    pub is_forced: bool,
    pub input_feat: Option<[f32; INPUT_DIM]>,
    pub action_feats: Vec<[f32; ACTION_DIM]>,
}

/// In-place zero-clone forced-child advancement (`K == 1` hallway / single-target steps).
pub fn advance_forced_solo_child_mut(
    state: &mut SoloState,
    action: SoloAction,
) -> Result<(), SoloError> {
    apply_action_mut(state, action)?;
    for _ in 0..16 {
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        let legal = get_legal_actions(state, 2);
        if legal.len() != 1 {
            break;
        }
        apply_action_mut(state, legal[0])?;
    }
    Ok(())
}

/// Pure cloning wrapper around `advance_forced_solo_child_mut`.
pub fn advance_forced_solo_child(
    state: &SoloState,
    action: SoloAction,
) -> Result<SoloState, SoloError> {
    let mut cur = state.clone();
    advance_forced_solo_child_mut(&mut cur, action)?;
    Ok(cur)
}

#[inline]
fn sample_gumbel(rng: &mut SplitMix64) -> f32 {
    sample_gumbel_from_unit(rng.next_f64() as f32)
}

/// Calibrated Danihelka et al. (ICLR 2022) Gumbel `AlphaZero` monotone Q-scaling on `[-1, +1]`:
/// `c_visit = 20.0, c_scale = 0.16` (slope `3.36` at `N=1`, `6.40` at `N=20` — matching 2P–6P's
/// `[0, 1]` Jacobian scale so early 1..2-visit leaf noise never obliterates root logits!).
#[inline]
pub fn gumbel_sigma(delta_q: f32, max_visit: u32) -> f32 {
    gumbel_sigma_scaled(delta_q, max_visit as f32, 20.0, 0.16)
}

/// Convenience wrapper that builds a local `SoloRuleCache` + `SoloFastWorkspace`.
pub fn run_solo_gumbel_mcts(
    root_state: &SoloState,
    net: &SoloFastNet,
    cfg: SoloGumbelConfig,
    rng: &mut SplitMix64,
) -> SoloSearchOutcome {
    let rule_feat = encode_solo_rule_features(&root_state.config);
    let rule_cache = net.prepare_rule_cache(&rule_feat);
    let mut ws = SoloFastWorkspace::new();
    run_solo_gumbel_mcts_with_cache(root_state, net, &rule_cache, &mut ws, cfg, rng)
}

fn finalize_policy_only_root(
    root_legal: &[SoloAction],
    root_ev: &SoloNetEval,
    root_input: Option<&[f32; INPUT_DIM]>,
    root_actions: Vec<[f32; ACTION_DIM]>,
) -> SoloSearchOutcome {
    let mut best_i = 0usize;
    let mut best_p = f32::NEG_INFINITY;
    let mut second_p = f32::NEG_INFINITY;
    for (i, &p) in root_ev.priors.iter().enumerate() {
        if p > best_p {
            second_p = best_p;
            best_p = p;
            best_i = i;
        } else if p > second_p {
            second_p = p;
        }
    }
    let mut sorted_p = root_ev.priors.clone();
    sorted_p.sort_by(f32::total_cmp);
    let med_p = sorted_p[sorted_p.len() / 2];
    let policy: Vec<(SoloAction, f32)> = root_legal
        .iter()
        .copied()
        .zip(root_ev.priors.iter().copied())
        .collect();
    SoloSearchOutcome {
        action: root_legal[best_i],
        improved_policy: policy,
        q_gap: (best_p - second_p).max(0.0),
        q_consequence: (best_p - med_p).max(0.0),
        est_p_win: root_ev.val_pwin,
        root_prior_pwin: root_ev.val_pwin,
        root_val_z: root_ev.val_z,
        is_forced: false,
        input_feat: root_input.copied(),
        action_feats: root_actions,
    }
}

fn init_gumbel_schedule(
    k: usize,
    root_logits: &[f32],
    cfg: SoloGumbelConfig,
    rng: &mut SplitMix64,
) -> (Vec<f32>, Vec<usize>, usize) {
    let gumbels: Vec<f32> = if cfg.gumbel_noise_scale > 0.0 {
        (0..k)
            .map(|_| sample_gumbel(rng) * cfg.gumbel_noise_scale)
            .collect()
    } else {
        vec![0.0f32; k]
    };

    // Carbon High `[HIGH-3]`: `m_init <= sims / 8` guarantees `>= 2` Phase-0 visits per
    // candidate across `sims = 64` (`m_init=8`), `96` (`m_init=12`), and `128` (`m_init=16`)!
    let m_init = k.min(cfg.gumbel_top_k.max(2)).min((cfg.sims / 8).max(2));
    let mut active: Vec<usize> = (0..k).collect();
    active
        .sort_by(|&a, &b| (gumbels[b] + root_logits[b]).total_cmp(&(gumbels[a] + root_logits[a])));
    active.truncate(m_init);

    let mut phases = 0usize;
    let mut rem = active.len();
    while rem > 1 {
        phases += 1;
        rem = rem.div_ceil(2);
    }
    (gumbels, active, phases.max(1))
}

fn halve_active_candidates(
    arena: &[ObsNode],
    root_v: f32,
    root_logits: &[f32],
    gumbels: &[f32],
    active: &mut Vec<usize>,
) {
    let max_v = arena[0].edges.iter().map(|e| e.visits).max().unwrap_or(1);
    let v_mix = compute_v_mix(root_v, &arena[0].edges);
    active.sort_by(|&a, &b| {
        let qa = edge_completed_q(&arena[0].edges[a], v_mix);
        let qb = edge_completed_q(&arena[0].edges[b], v_mix);
        let sa = gumbels[a] + root_logits[a] + gumbel_sigma(qa - v_mix, max_v);
        let sb = gumbels[b] + root_logits[b] + gumbel_sigma(qb - v_mix, max_v);
        sb.total_cmp(&sa)
    });
    let next_len = active.len().div_ceil(2).max(1);
    active.truncate(next_len);
}

#[allow(clippy::too_many_arguments)]
fn finalize_gumbel_root(
    root_legal: &[SoloAction],
    arena: &[ObsNode],
    root_ev: &SoloNetEval,
    root_v: f32,
    gumbels: &[f32],
    active: &[usize],
    cfg: SoloGumbelConfig,
    rng: &mut SplitMix64,
    root_input: Option<&[f32; INPUT_DIM]>,
    root_actions: Vec<[f32; ACTION_DIM]>,
) -> SoloSearchOutcome {
    let k = root_legal.len();
    let max_v = arena[0].edges.iter().map(|e| e.visits).max().unwrap_or(1);
    let v_mix = compute_v_mix(root_v, &arena[0].edges);
    let pwin_mix = compute_pwin_mix(root_ev.val_pwin, &arena[0].edges);

    let mut imp_probs = Vec::with_capacity(k);
    let mut best_q_v2 = f32::NEG_INFINITY;
    let mut second_q_v2 = f32::NEG_INFINITY;
    let mut best_q_v1 = f32::NEG_INFINITY;
    let mut second_q_v1 = f32::NEG_INFINITY;
    let mut visited_qs = Vec::with_capacity(k);
    let mut best_action_idx = active.first().copied().unwrap_or(0);
    let mut best_score = f32::NEG_INFINITY;

    for i in 0..k {
        let e = &arena[0].edges[i];
        let q = edge_completed_q(e, v_mix);
        if e.visits >= 2 {
            if q > best_q_v2 {
                second_q_v2 = best_q_v2;
                best_q_v2 = q;
            } else if q > second_q_v2 {
                second_q_v2 = q;
            }
        }
        if e.visits >= 1 {
            visited_qs.push(q);
            if q > best_q_v1 {
                second_q_v1 = best_q_v1;
                best_q_v1 = q;
            } else if q > second_q_v1 {
                second_q_v1 = q;
            }
        }
        let il = root_ev.logits[i] + gumbel_sigma(q - v_mix, max_v);
        imp_probs.push(il);

        if active.contains(&i) {
            let sc = gumbels[i] + il;
            if sc > best_score {
                best_score = sc;
                best_action_idx = i;
            }
        }
    }

    softmax_in_place(&mut imp_probs);

    if cfg.sample_from_improved_policy {
        let u = rng.next_f64() as f32;
        let mut cdf = 0.0f32;
        for (i, &p) in imp_probs.iter().enumerate() {
            cdf += p;
            if u <= cdf || i + 1 == k {
                best_action_idx = i;
                break;
            }
        }
    }

    let improved_policy: Vec<(SoloAction, f32)> =
        root_legal.iter().copied().zip(imp_probs).collect();
    let q_gap = if second_q_v2.is_finite() {
        (best_q_v2 - second_q_v2).max(0.0)
    } else if second_q_v1.is_finite() {
        (best_q_v1 - second_q_v1).max(0.0)
    } else {
        0.0
    };
    let q_consequence = if visited_qs.len() >= 2 {
        visited_qs.sort_by(f32::total_cmp);
        let med_q = visited_qs[visited_qs.len() / 2];
        let top_q = *visited_qs.last().unwrap_or(&v_mix);
        (top_q - med_q).max(0.0)
    } else {
        0.0
    };

    let best_edge = &arena[0].edges[best_action_idx];
    let est_p_win = if best_edge.visits >= 2 {
        (0.75 * (best_edge.pwin_sum / best_edge.visits as f32) + 0.25 * pwin_mix).clamp(0.0, 1.0)
    } else {
        pwin_mix.clamp(0.0, 1.0)
    };

    SoloSearchOutcome {
        action: root_legal[best_action_idx],
        improved_policy,
        q_gap,
        q_consequence,
        est_p_win,
        root_prior_pwin: root_ev.val_pwin,
        root_val_z: root_ev.val_z,
        is_forced: false,
        input_feat: root_input.copied(),
        action_feats: root_actions,
    }
}

/// Runs Observation-Keyed Single-Observer Gumbel-16 MCTS (or raw policy when `cfg.sims == 0`),
/// reusing a per-game `SoloRuleCache` and `SoloFastWorkspace`!
pub fn run_solo_gumbel_mcts_with_cache(
    root_state: &SoloState,
    net: &SoloFastNet,
    rule_cache: &SoloRuleCache,
    ws: &mut SoloFastWorkspace,
    cfg: SoloGumbelConfig,
    rng: &mut SplitMix64,
) -> SoloSearchOutcome {
    let root_legal = get_legal_actions(root_state, MAX_CANDIDATE_ACTIONS);
    if root_legal.is_empty() {
        return SoloSearchOutcome {
            action: SoloAction::DeclinePower,
            improved_policy: Vec::new(),
            q_gap: 0.0,
            q_consequence: 0.0,
            est_p_win: 0.0,
            root_prior_pwin: 0.0,
            root_val_z: -1.0,
            is_forced: true,
            input_feat: None,
            action_feats: Vec::new(),
        };
    }
    if root_legal.len() == 1 {
        let a = root_legal[0];
        return SoloSearchOutcome {
            action: a,
            improved_policy: vec![(a, 1.0)],
            q_gap: 0.0,
            q_consequence: 0.0,
            est_p_win: 0.5,
            root_prior_pwin: 0.5,
            root_val_z: 0.0,
            is_forced: true,
            input_feat: None,
            action_feats: Vec::new(),
        };
    }

    // Pure policy tier (`pol`): evaluate root directly without allocating `LeafCache` or hashing!
    if cfg.sims == 0 {
        let (input, k) = encode_solo_state_and_actions_into(
            root_state,
            &root_legal,
            &rule_cache.rule_feat,
            &mut ws.leaf_actions,
        );
        let root_actions = match cfg.record_features {
            SoloFeatureRecording::Full => ws.leaf_actions[..k].to_vec(),
            SoloFeatureRecording::None | SoloFeatureRecording::InputOnly => Vec::new(),
        };
        let root_input = match cfg.record_features {
            SoloFeatureRecording::None => None,
            SoloFeatureRecording::InputOnly | SoloFeatureRecording::Full => Some(input),
        };
        let root_ev = net.evaluate_leaf_in_ws(&input, k, rule_cache, ws);
        return finalize_policy_only_root(&root_legal, &root_ev, root_input.as_ref(), root_actions);
    }

    let mut cache = new_leaf_cache(cfg.sims);
    let (root_ev, root_input, root_actions) = eval_root_cached(
        net,
        rule_cache,
        ws,
        root_state,
        &root_legal,
        cfg.record_features,
        &mut cache,
    );
    let root_v = mcts_value_from_heads(root_ev.val_z, root_ev.val_pwin);
    let k = root_legal.len();

    let mut arena: Vec<ObsNode> = Vec::with_capacity(cfg.sims + 2);
    let root_edges: Vec<ObsEdge> = root_legal
        .iter()
        .copied()
        .zip(root_ev.priors.iter().copied())
        .map(|(action, prior)| ObsEdge {
            action,
            prior,
            visits: 0,
            value_sum: 0.0,
            pwin_sum: 0.0,
            children: Vec::new(),
        })
        .collect();
    arena.push(ObsNode {
        v_eval: root_v,
        v_sum: root_v,
        pwin_eval: root_ev.val_pwin,
        visits: 1,
        edges: root_edges,
    });

    let (gumbels, mut active, phases) = init_gumbel_schedule(k, &root_ev.logits, cfg, rng);
    let mut sims_left = cfg.sims;
    let mut sim_counter = 0u64;
    let mut path: Vec<(usize, usize)> = Vec::with_capacity(24);

    for phase_idx in 0..phases {
        if sims_left == 0 || active.is_empty() {
            break;
        }
        let phases_rem = phases - phase_idx;
        let phase_budget = if phase_idx + 1 == phases {
            sims_left
        } else {
            (sims_left / phases_rem).max(active.len())
        };
        let visits_each = (phase_budget / active.len()).max(1);

        let mut completed_full_round = true;
        for _ in 0..visits_each {
            for &root_ei in &active {
                if sims_left == 0 {
                    completed_full_round = false;
                    break;
                }
                sims_left -= 1;
                sim_counter += 1;
                let mut local_crn_rng;
                let sim_rng: &mut SplitMix64 = if let Some(base) = cfg.crn_base_seed {
                    local_crn_rng =
                        SplitMix64::new(base ^ sim_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    &mut local_crn_rng
                } else {
                    &mut *rng
                };
                simulate_from_root_edge(
                    root_state,
                    root_ei,
                    net,
                    rule_cache,
                    ws,
                    cfg.c_puct,
                    cfg.oracle_perfect_info,
                    &mut arena,
                    &mut cache,
                    &mut path,
                    sim_rng,
                );
            }
            if sims_left == 0 {
                break;
            }
        }

        if completed_full_round && active.len() > 1 && phase_idx + 1 < phases {
            halve_active_candidates(&arena, root_v, &root_ev.logits, &gumbels, &mut active);
        }
    }

    while sims_left > 0 && !active.is_empty() {
        let root_ei = active[sims_left % active.len()];
        sims_left -= 1;
        sim_counter += 1;
        let mut local_crn_rng;
        let sim_rng: &mut SplitMix64 = if let Some(base) = cfg.crn_base_seed {
            local_crn_rng = SplitMix64::new(base ^ sim_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            &mut local_crn_rng
        } else {
            &mut *rng
        };
        simulate_from_root_edge(
            root_state,
            root_ei,
            net,
            rule_cache,
            ws,
            cfg.c_puct,
            cfg.oracle_perfect_info,
            &mut arena,
            &mut cache,
            &mut path,
            sim_rng,
        );
    }

    finalize_gumbel_root(
        &root_legal,
        &arena,
        &root_ev,
        root_v,
        &gumbels,
        &active,
        cfg,
        rng,
        root_input.as_ref(),
        root_actions,
    )
}
