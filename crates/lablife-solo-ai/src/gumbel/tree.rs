use crate::encoder::{
    ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM, encode_solo_state_and_actions_into,
};
use crate::fast_net::{SoloFastNet, SoloFastWorkspace, SoloNetEval, SoloRuleCache};
use crate::gumbel::obs_hash::{active_obs_hash, fast_leaf_cache_key_128};
use crate::gumbel::{advance_forced_solo_child_mut, mcts_value_from_heads, terminal_mcts_value};
use lablife_nn::LeafCache;
use lablife_solo::cards::determinize_hidden_cards;
use lablife_solo::engine::get_legal_actions;
use lablife_solo::types::{SoloAction, SoloPhase, SoloState, SplitMix64};
use std::sync::Arc;

pub(super) struct ObsEdge {
    pub(super) action: SoloAction,
    pub(super) prior: f32,
    pub(super) visits: u32,
    pub(super) value_sum: f32,
    pub(super) pwin_sum: f32,
    pub(super) children: Vec<(u64, usize)>,
}

pub(super) struct ObsNode {
    pub(super) v_eval: f32,
    pub(super) v_sum: f32,
    pub(super) pwin_eval: f32,
    pub(super) visits: u32,
    pub(super) edges: Vec<ObsEdge>,
}

#[inline]
pub(super) fn edge_completed_q(e: &ObsEdge, v_mix: f32) -> f32 {
    if e.visits > 0 {
        e.value_sum / e.visits as f32
    } else {
        v_mix
    }
}

pub(super) fn compute_v_mix(root_v: f32, edges: &[ObsEdge]) -> f32 {
    let mut sum_n = 0.0f32;
    let mut sum_p = 0.0f32;
    let mut sum_pq = 0.0f32;
    for e in edges {
        if e.visits > 0 {
            let n = e.visits as f32;
            sum_n += n;
            sum_p += e.prior;
            sum_pq += e.prior * (e.value_sum / n);
        }
    }
    if sum_p > 1e-8 {
        (root_v + sum_n * (sum_pq / sum_p)) / (1.0 + sum_n)
    } else {
        root_v
    }
}

pub(super) fn compute_pwin_mix(root_pwin: f32, edges: &[ObsEdge]) -> f32 {
    let mut sum_n = 0.0f32;
    let mut sum_p = 0.0f32;
    let mut sum_pw = 0.0f32;
    for e in edges {
        if e.visits > 0 {
            let n = e.visits as f32;
            sum_n += n;
            sum_p += e.prior;
            sum_pw += e.prior * (e.pwin_sum / n);
        }
    }
    if sum_p > 1e-8 {
        (root_pwin + sum_n * (sum_pw / sum_p)) / (1.0 + sum_n)
    } else {
        root_pwin
    }
}

/// Outcome of descending one simulation path from `root_ei` to a terminal, cached, or uncached leaf.
pub(super) enum LeafDescent {
    Terminal {
        leaf_v: f32,
        leaf_pwin: f32,
    },
    Cached {
        node_idx: usize,
        chosen_ei: usize,
        obs_key: u64,
        legal: Vec<SoloAction>,
        ev: Arc<SoloNetEval>,
    },
    NeedsEval {
        node_idx: usize,
        chosen_ei: usize,
        obs_key: u64,
        cache_key: u128,
        legal: Vec<SoloAction>,
        k: usize,
    },
}

#[inline]
pub(super) fn backprop_path(
    arena: &mut [ObsNode],
    path: &[(usize, usize)],
    leaf_v: f32,
    leaf_pwin: f32,
) {
    for &(ni, ei) in path {
        arena[ni].visits += 1;
        arena[ni].v_sum += leaf_v;
        let e = &mut arena[ni].edges[ei];
        e.visits += 1;
        e.value_sum += leaf_v;
        e.pwin_sum += leaf_pwin;
    }
}

pub(super) fn expand_and_backprop(
    arena: &mut Vec<ObsNode>,
    path: &[(usize, usize)],
    node_idx: usize,
    chosen_ei: usize,
    obs_key: u64,
    legal: Vec<SoloAction>,
    ev: &SoloNetEval,
) {
    let v = mcts_value_from_heads(ev.val_z, ev.val_pwin);
    let pw = ev.val_pwin;
    let edges = legal
        .into_iter()
        .zip(ev.priors.iter().copied())
        .map(|(action, prior)| ObsEdge {
            action,
            prior,
            visits: 0,
            value_sum: 0.0,
            pwin_sum: 0.0,
            children: Vec::new(),
        })
        .collect();
    let child_idx = arena.len();
    arena.push(ObsNode {
        v_eval: v,
        v_sum: v,
        pwin_eval: pw,
        visits: 1,
        edges,
    });
    arena[node_idx].edges[chosen_ei]
        .children
        .push((obs_key, child_idx));
    backprop_path(arena, path, v, pw);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn descend_from_root_edge(
    root_state: &SoloState,
    root_ei: usize,
    rule_feat: &[f32; RULE_DIM],
    c_puct: f32,
    oracle_perfect_info: bool,
    arena: &[ObsNode],
    cache: &mut LeafCache<Arc<SoloNetEval>>,
    path: &mut Vec<(usize, usize)>,
    input_dst: &mut [f32; INPUT_DIM],
    leaf_actions_dst: &mut [[f32; ACTION_DIM]],
    rng: &mut SplitMix64,
) -> LeafDescent {
    let mut det = root_state.clone();
    if !oracle_perfect_info {
        determinize_hidden_cards(&mut det, rng);
    }
    path.clear();

    let mut node_idx = 0usize;
    let mut chosen_ei = root_ei;
    let mut depth = 0usize;

    loop {
        path.push((node_idx, chosen_ei));
        let act = arena[node_idx].edges[chosen_ei].action;
        if advance_forced_solo_child_mut(&mut det, act).is_err() {
            return LeafDescent::Terminal {
                leaf_v: -1.0,
                leaf_pwin: 0.0,
            };
        }
        depth += 1;

        if matches!(det.phase, SoloPhase::GameOver { .. }) {
            let (tv, _, tp) = terminal_mcts_value(&det);
            return LeafDescent::Terminal {
                leaf_v: tv,
                leaf_pwin: tp,
            };
        }

        let obs_key = active_obs_hash(&det);
        let existing_child = arena[node_idx].edges[chosen_ei]
            .children
            .iter()
            .find(|&&(k, _)| k == obs_key)
            .map(|&(_, idx)| idx);

        if let Some(child_idx) = existing_child {
            if depth >= 18 || arena[child_idx].edges.is_empty() {
                return LeafDescent::Terminal {
                    leaf_v: arena[child_idx].v_eval,
                    leaf_pwin: arena[child_idx].pwin_eval,
                };
            }
            node_idx = child_idx;
            let parent_visits = arena[node_idx].visits.max(1) as f32;
            let parent_sqrt = parent_visits.sqrt();
            let v_mean = arena[node_idx].v_sum / parent_visits;
            // Carbon High `[solo-v7b]` Point #4: steeper FPU reduction (`0.28`) and tighter
            // `c_puct` (`0.85`) when `k_int > 12` so visits deepen top candidates through `Move`!
            let visited_prior_sum: f32 = arena[node_idx]
                .edges
                .iter()
                .filter(|e| e.visits > 0)
                .map(|e| e.prior)
                .sum();
            let is_wide_int = arena[node_idx].edges.len() > 12;
            let fpu_scale = if is_wide_int { 0.28 } else { 0.14 };
            let int_c_puct = if is_wide_int {
                c_puct.min(0.85)
            } else {
                c_puct
            };
            let fpu = (v_mean - fpu_scale * visited_prior_sum.sqrt()).clamp(-1.0, 1.0);
            let mut best_ei = 0usize;
            let mut best_ucb = f32::NEG_INFINITY;
            for (ei, e) in arena[node_idx].edges.iter().enumerate() {
                let q = if e.visits > 0 {
                    e.value_sum / e.visits as f32
                } else {
                    fpu
                };
                let u = int_c_puct * e.prior * parent_sqrt / (1.0 + e.visits as f32);
                let sc = q + u;
                if sc > best_ucb {
                    best_ucb = sc;
                    best_ei = ei;
                }
            }
            chosen_ei = best_ei;
        } else {
            let legal = get_legal_actions(&det, MAX_CANDIDATE_ACTIONS);
            if legal.is_empty() {
                let (tv, _, tp) = terminal_mcts_value(&det);
                return LeafDescent::Terminal {
                    leaf_v: tv,
                    leaf_pwin: tp,
                };
            }
            let cache_key = fast_leaf_cache_key_128(&det, obs_key, legal.len());
            if let Some(hit) = cache.get(cache_key) {
                return LeafDescent::Cached {
                    node_idx,
                    chosen_ei,
                    obs_key,
                    legal,
                    ev: Arc::clone(hit),
                };
            }
            let (input, k) =
                encode_solo_state_and_actions_into(&det, &legal, rule_feat, leaf_actions_dst);
            *input_dst = input;
            return LeafDescent::NeedsEval {
                node_idx,
                chosen_ei,
                obs_key,
                cache_key,
                legal,
                k,
            };
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn simulate_from_root_edge(
    root_state: &SoloState,
    root_ei: usize,
    net: &SoloFastNet,
    rule_cache: &SoloRuleCache,
    ws: &mut SoloFastWorkspace,
    c_puct: f32,
    oracle_perfect_info: bool,
    arena: &mut Vec<ObsNode>,
    cache: &mut LeafCache<Arc<SoloNetEval>>,
    path: &mut Vec<(usize, usize)>,
    rng: &mut SplitMix64,
) {
    let mut input = [0.0f32; INPUT_DIM];
    match descend_from_root_edge(
        root_state,
        root_ei,
        &rule_cache.rule_feat,
        c_puct,
        oracle_perfect_info,
        arena,
        cache,
        path,
        &mut input,
        &mut ws.leaf_actions,
        rng,
    ) {
        LeafDescent::Terminal { leaf_v, leaf_pwin } => {
            backprop_path(arena, path, leaf_v, leaf_pwin);
        }
        LeafDescent::Cached {
            node_idx,
            chosen_ei,
            obs_key,
            legal,
            ev,
        } => {
            expand_and_backprop(arena, path, node_idx, chosen_ei, obs_key, legal, &ev);
        }
        LeafDescent::NeedsEval {
            node_idx,
            chosen_ei,
            obs_key,
            cache_key,
            legal,
            k,
        } => {
            let ev = Arc::new(net.evaluate_leaf_in_ws(&input, k, rule_cache, ws));
            cache.insert(cache_key, Arc::clone(&ev));
            expand_and_backprop(arena, path, node_idx, chosen_ei, obs_key, legal, &ev);
        }
    }
}
