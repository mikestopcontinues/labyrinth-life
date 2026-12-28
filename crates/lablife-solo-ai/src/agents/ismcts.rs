use crate::agents::greedy::{fast_rollout, greedy_action_score, rollout_eval_pair};
use crate::agents::value::evaluate_state_lexicographic;
use crate::agents::{
    cmp_f32_desc_finite_first, safe_max_finite, softmax_visit_weighted_q, SoloActionDecision,
    SoloAgentConfig, SoloAgentTier,
};
use crate::encoder::{
    quick_overlay_action_score_with_ctx, quick_play_card_score_with_ctx, SoloActionEncodeCtx,
    MAX_CANDIDATE_ACTIONS,
};
use lablife_nn::softmax_in_place;
use lablife_solo::cards::determinize_hidden_cards;
use lablife_solo::engine::{apply_action_mut, get_legal_actions};
use lablife_solo::types::{SoloAction, SoloPhase, SoloState, SplitMix64};

struct IsmctsEdge {
    action: SoloAction,
    prior: f32,
    visits: u32,
    avail_visits: u32,
    value_sum: f32,
    pwin_sum: f32,
    child: Option<usize>,
}

struct IsmctsNode {
    edges: Vec<IsmctsEdge>,
}

impl IsmctsNode {
    fn new() -> Self {
        Self { edges: Vec::new() }
    }
}

/// Selects an action using coord-diversified Top-12 progressively widened `Ismcts`
/// and returns a sharpened multi-visit Q-policy (`T = 0.035`, linear `visits` weighting).
pub fn choose_action_with_q_policy(
    state: &SoloState,
    cfg: SoloAgentConfig,
    rng: &mut SplitMix64,
) -> SoloActionDecision {
    let (sims, rollout_cap, oracle) = match cfg.tier {
        SoloAgentTier::Ismcts128 => (128usize, 22usize, false),
        SoloAgentTier::Oracle128 | SoloAgentTier::AlphaZeroOracle => (128usize, 22usize, true),
        SoloAgentTier::Ismcts32
        | SoloAgentTier::Random
        | SoloAgentTier::Greedy
        | SoloAgentTier::NeuralPolicy
        | SoloAgentTier::AlphaZero => (32usize, 14usize, false),
    };
    run_so_ismcts_inner(
        state,
        None,
        sims,
        rollout_cap,
        cfg.c_puct,
        oracle,
        true,
        false,
        cfg.crn_base_seed,
        rng,
    )
}

/// Warm-start teacher: runs heuristic-priored `Ismcts` (`PUCT` + forced-chain skip) on Top-12
/// coord-diversified candidates and emits a smooth **Full-`K` Empirical-Bayes Shrinkage** target
/// across all legal actions (`0..K`), eliminating the 52-action zero-support cliff and rollout noise!
pub fn choose_action_with_q_policy_sims(
    state: &SoloState,
    sims: usize,
    rollout_cap: usize,
    c_puct: f32,
    rng: &mut SplitMix64,
) -> SoloActionDecision {
    run_so_ismcts_inner(
        state,
        None,
        sims,
        rollout_cap,
        c_puct,
        false,
        true,
        true,
        None,
        rng,
    )
}

/// Same as `choose_action_with_q_policy_sims`, reusing caller-computed `legal` (`MAX_CANDIDATE_ACTIONS`)
/// to avoid computing `get_legal_actions` twice per warm-start move!
pub fn choose_action_with_q_policy_sims_with_legal(
    state: &SoloState,
    legal: &[SoloAction],
    sims: usize,
    rollout_cap: usize,
    c_puct: f32,
    rng: &mut SplitMix64,
) -> SoloActionDecision {
    run_so_ismcts_inner(
        state,
        Some(legal),
        sims,
        rollout_cap,
        c_puct,
        false,
        true,
        true,
        None,
        rng,
    )
}

/// Computes fast observable quick-scores for every legal action in one hoisted context pass.
fn score_all_root_actions(state: &SoloState, legal: &[SoloAction]) -> Vec<f32> {
    let ctx = SoloActionEncodeCtx::for_actions(state, legal);
    legal
        .iter()
        .map(|&a| {
            if let SoloAction::PlayCard {
                card_id,
                coord,
                rotation,
            } = a
            {
                quick_play_card_score_with_ctx(state, &ctx, card_id, coord, rotation)
            } else if let Some(ov_sc) = quick_overlay_action_score_with_ctx(state, &ctx, a) {
                ov_sc
            } else {
                greedy_action_score(state, a)
            }
        })
        .collect()
}

/// Coord-diversified Top-12 progressive widening candidate pre-filter:
/// guarantees at most 1 slot per hand card (only if within `max_s - 0.30`), then fills Top-12 by
/// score with `<= 2` rotations per `(card_id, coord)` and zero random garbage slots!
fn select_widened_root_candidates(
    state: &SoloState,
    legal: &[SoloAction],
    quick_scores: &[f32],
) -> Vec<(SoloAction, f32)> {
    const TARGET_K: usize = 12;
    if legal.len() <= TARGET_K {
        return legal
            .iter()
            .copied()
            .zip(quick_scores.iter().copied())
            .collect();
    }
    let is_play = matches!(state.phase, SoloPhase::PlayCard { .. });
    let mut scored: Vec<(usize, SoloAction, f32)> = legal
        .iter()
        .enumerate()
        .map(|(idx, &a)| (idx, a, quick_scores[idx]))
        .collect();
    scored.sort_by(|a, b| cmp_f32_desc_finite_first(a.2, b.2));
    let max_s = scored[0].2;

    let mut chosen_mask = vec![false; legal.len()];
    let mut out = Vec::with_capacity(TARGET_K);

    if is_play {
        // Pass 1: guarantee at most 1 top placement per competitive hand card (`>= max_s - 0.30`)!
        let mut used_pairs: Vec<(u16, lablife_rules::types::HexCoord)> =
            Vec::with_capacity(TARGET_K);
        for &hc in &state.hand {
            for &(idx, act, sc) in &scored {
                if chosen_mask[idx] || (max_s.is_finite() && sc < max_s - 0.30) {
                    continue;
                }
                if let SoloAction::PlayCard { card_id, coord, .. } = act
                    && card_id == hc
                    && !used_pairs.contains(&(card_id, coord))
                {
                    chosen_mask[idx] = true;
                    used_pairs.push((card_id, coord));
                    out.push((act, sc));
                    break;
                }
            }
            if out.len() >= TARGET_K {
                break;
            }
        }
        // Pass 2: fill remaining slots up to `TARGET_K` by highest score with `<= 2` rots per `(card, coord)`.
        for &(idx, act, sc) in &scored {
            if out.len() >= TARGET_K {
                break;
            }
            if chosen_mask[idx] {
                continue;
            }
            if let SoloAction::PlayCard { card_id, coord, .. } = act {
                let pair_cnt = used_pairs
                    .iter()
                    .filter(|&&(c, p)| c == card_id && p == coord)
                    .count();
                if pair_cnt >= 2 {
                    continue;
                }
                used_pairs.push((card_id, coord));
            }
            chosen_mask[idx] = true;
            out.push((act, sc));
        }
    }

    for &(idx, act, sc) in &scored {
        if out.len() >= TARGET_K {
            break;
        }
        if !chosen_mask[idx] {
            chosen_mask[idx] = true;
            out.push((act, sc));
        }
    }
    out
}

/// True Single-Observer ISMCTS (Cowling et al. 2012) with per-sim deterministic CRN sub-seeds,
/// real rollout win-rate tracking (`pwin_sum`), zero-clone `apply_action_mut` rollouts, and
/// borrowed `&root_legal`!
#[allow(clippy::too_many_arguments)]
pub(super) fn run_so_ismcts_inner(
    root_state: &SoloState,
    precomputed_legal: Option<&[SoloAction]>,
    sims: usize,
    rollout_cap: usize,
    c_puct: f32,
    oracle_perfect_info: bool,
    q_sharpened_dist: bool,
    full_k_shrinkage: bool,
    crn_base_seed: Option<u64>,
    rng: &mut SplitMix64,
) -> SoloActionDecision {
    let owned_root_legal: Vec<SoloAction>;
    let all_root_legal: &[SoloAction] = if let Some(legal) = precomputed_legal {
        legal
    } else {
        owned_root_legal = get_legal_actions(root_state, MAX_CANDIDATE_ACTIONS);
        &owned_root_legal
    };
    if all_root_legal.len() <= 1 {
        let a = all_root_legal
            .first()
            .copied()
            .unwrap_or(SoloAction::DeclinePower);
        let q = evaluate_state_lexicographic(root_state);
        return SoloActionDecision {
            action: a,
            policy: vec![(a, 1.0)],
            q_gap: 0.0,
            q_consequence: 0.0,
            est_p_win: ((q + 0.75) / 1.50).clamp(0.06, 0.94),
            is_forced: true,
        };
    }
    let quick_scores = if full_k_shrinkage || (q_sharpened_dist && all_root_legal.len() > 12) {
        score_all_root_actions(root_state, all_root_legal)
    } else {
        Vec::new()
    };
    let (root_legal, root_priors): (Vec<SoloAction>, Vec<f32>) =
        if q_sharpened_dist && (all_root_legal.len() > 12 || full_k_shrinkage) {
            let picked =
                select_widened_root_candidates(root_state, all_root_legal, &quick_scores);
            // Carbon High `[MEDIUM-B5]`: softened prior temperature (`0.18`) + `15%` uniform floor
            // ensures all 12 widened candidates receive meaningful exploration sims!
            let mut priors: Vec<f32> = picked.iter().map(|&(_, sc)| sc / 0.18).collect();
            softmax_in_place(&mut priors);
            let u_floor = 0.15 / (priors.len().max(1) as f32);
            for p in &mut priors {
                *p = 0.85 * *p + u_floor;
            }
            (picked.into_iter().map(|(a, _)| a).collect(), priors)
        } else {
            let n = all_root_legal.len();
            (all_root_legal.to_vec(), vec![1.0 / n as f32; n])
        };

    let mut arena: Vec<IsmctsNode> = Vec::with_capacity(sims + 1);
    arena.push(IsmctsNode::new());
    for (&a, &prior) in root_legal.iter().zip(&root_priors) {
        arena[0].edges.push(IsmctsEdge {
            action: a,
            prior,
            visits: 0,
            avail_visits: 0,
            value_sum: 0.0,
            pwin_sum: 0.0,
            child: None,
        });
    }

    let mut path: Vec<(usize, usize)> = Vec::with_capacity(24);
    let mut legal_edge_indices: Vec<usize> = Vec::with_capacity(MAX_CANDIDATE_ACTIONS);
    let mut unvisited: Vec<usize> = Vec::with_capacity(MAX_CANDIDATE_ACTIONS);
    let mut child_legal_buf: Vec<SoloAction>;

    for sim_idx in 0..sims {
        let mut local_crn_rng;
        let sim_rng: &mut SplitMix64 = if let Some(base) = crn_base_seed {
            local_crn_rng =
                SplitMix64::new(base ^ ((sim_idx as u64) + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            &mut local_crn_rng
        } else {
            &mut *rng
        };

        let mut det = root_state.clone();
        if !oracle_perfect_info {
            determinize_hidden_cards(&mut det, sim_rng);
        }
        path.clear();
        let mut node_idx = 0usize;
        let mut depth = 0usize;

        let (leaf_value, leaf_pwin) = loop {
            if matches!(det.phase, SoloPhase::GameOver { .. }) || depth >= 16 {
                break rollout_eval_pair(&det);
            }
            let legal_slice: &[SoloAction] = if node_idx == 0 {
                &root_legal
            } else {
                child_legal_buf = get_legal_actions(&det, MAX_CANDIDATE_ACTIONS);
                &child_legal_buf
            };
            if legal_slice.is_empty() {
                break rollout_eval_pair(&det);
            }

            legal_edge_indices.clear();
            let node_edges = &mut arena[node_idx].edges;
            let prev_len = node_edges.len();
            if prev_len == 0 {
                let init_prior = 1.0 / legal_slice.len().max(1) as f32;
                node_edges.reserve(legal_slice.len());
                for (ei, &a) in legal_slice.iter().enumerate() {
                    node_edges.push(IsmctsEdge {
                        action: a,
                        prior: init_prior,
                        visits: 0,
                        avail_visits: 1,
                        value_sum: 0.0,
                        pwin_sum: 0.0,
                        child: None,
                    });
                    legal_edge_indices.push(ei);
                }
            } else {
                let init_prior = 1.0 / legal_slice.len().max(1) as f32;
                for (idx, &a) in legal_slice.iter().enumerate() {
                    let ei = if idx < prev_len && node_edges[idx].action == a {
                        idx
                    } else if let Some(pos) = node_edges.iter().position(|e| e.action == a) {
                        pos
                    } else {
                        let pos = node_edges.len();
                        node_edges.push(IsmctsEdge {
                            action: a,
                            prior: init_prior,
                            visits: 0,
                            avail_visits: 0,
                            value_sum: 0.0,
                            pwin_sum: 0.0,
                            child: None,
                        });
                        pos
                    };
                    node_edges[ei].avail_visits += 1;
                    legal_edge_indices.push(ei);
                }
            }

            unvisited.clear();
            for &ei in &legal_edge_indices {
                if arena[node_idx].edges[ei].visits == 0 {
                    unvisited.push(ei);
                }
            }

            if !unvisited.is_empty() {
                let chosen_ei = if full_k_shrinkage && node_idx == 0 {
                    // Visit highest-prior widened candidates first!
                    *unvisited
                        .iter()
                        .max_by(|&&a, &&b| {
                            cmp_f32_desc_finite_first(
                                arena[0].edges[b].prior,
                                arena[0].edges[a].prior,
                            )
                        })
                        .unwrap_or(&unvisited[0])
                } else {
                    unvisited[sim_rng.gen_range_usize(unvisited.len())]
                };
                let act = arena[node_idx].edges[chosen_ei].action;
                let step_res = if full_k_shrinkage {
                    crate::gumbel::advance_forced_solo_child_mut(&mut det, act)
                } else {
                    apply_action_mut(&mut det, act)
                };
                if step_res.is_err() {
                    break rollout_eval_pair(&det);
                }
                let child_idx = arena.len();
                arena.push(IsmctsNode::new());
                arena[node_idx].edges[chosen_ei].child = Some(child_idx);
                path.push((node_idx, chosen_ei));
                break fast_rollout(&mut det, rollout_cap, sim_rng);
            }

            let mut best_ei = legal_edge_indices[0];
            let mut best_ucb = f32::NEG_INFINITY;
            let parent_v_sqrt = if full_k_shrinkage && node_idx == 0 {
                (arena[0].edges.iter().map(|e| e.visits).sum::<u32>().max(1) as f32).sqrt()
            } else {
                1.0
            };
            for &ei in &legal_edge_indices {
                let e = &arena[node_idx].edges[ei];
                let q = e.value_sum / e.visits.max(1) as f32;
                let explore = if full_k_shrinkage && node_idx == 0 {
                    // Heuristic-priored PUCT (`c_puct = 0.60`, Carbon High `[MEDIUM-B5]`):
                    // focuses sims on top contenders while still giving 2-turn setup moves >= 3..6 visits!
                    0.60 * e.prior * parent_v_sqrt / (1.0 + e.visits as f32)
                } else {
                    c_puct * ((e.avail_visits.max(1) as f32).ln() / e.visits.max(1) as f32).sqrt()
                };
                let ucb = q + explore;
                if ucb > best_ucb {
                    best_ucb = ucb;
                    best_ei = ei;
                }
            }

            let act = arena[node_idx].edges[best_ei].action;
            let step_res = if full_k_shrinkage {
                crate::gumbel::advance_forced_solo_child_mut(&mut det, act)
            } else {
                apply_action_mut(&mut det, act)
            };
            if step_res.is_err() {
                break rollout_eval_pair(&det);
            }
            path.push((node_idx, best_ei));
            depth += 1;

            if let Some(ci) = arena[node_idx].edges[best_ei].child {
                node_idx = ci;
            } else {
                let child_idx = arena.len();
                arena.push(IsmctsNode::new());
                arena[node_idx].edges[best_ei].child = Some(child_idx);
                break fast_rollout(&mut det, rollout_cap, sim_rng);
            }
        };

        for &(ni, ei) in &path {
            let e = &mut arena[ni].edges[ei];
            e.visits += 1;
            e.value_sum += leaf_value;
            e.pwin_sum += leaf_pwin;
        }
    }

    let total_visits: f32 = arena[0]
        .edges
        .iter()
        .map(|e| e.visits as f32)
        .sum::<f32>()
        .max(1.0);
    let mut ranked: Vec<(SoloAction, u32, f32, f32)> = arena[0]
        .edges
        .iter()
        .map(|e| {
            if e.visits > 0 {
                (
                    e.action,
                    e.visits,
                    e.value_sum / e.visits as f32,
                    e.pwin_sum / e.visits as f32,
                )
            } else {
                (e.action, 0, -1.0, 0.0)
            }
        })
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| cmp_f32_desc_finite_first(a.2, b.2)));

    let best_act = ranked[0].0;
    let q_best = ranked[0].2;
    let est_p_win = ranked[0].3.clamp(0.0, 1.0);
    let visited_qs: Vec<f32> = ranked
        .iter()
        .filter(|x| x.1 >= 2 && x.2.is_finite())
        .map(|x| x.2)
        .collect();
    let q_gap = if visited_qs.len() >= 2 {
        let mut s = visited_qs;
        s.sort_by(|a, b| cmp_f32_desc_finite_first(*a, *b));
        (s[0] - s[1]).max(0.0)
    } else if ranked.len() >= 2 && ranked[1].1 > 0 && q_best.is_finite() && ranked[1].2.is_finite()
    {
        (q_best - ranked[1].2).max(0.0)
    } else {
        0.0
    };
    let mut all_visited_qs: Vec<f32> = ranked
        .iter()
        .filter(|x| x.1 > 0 && x.2.is_finite())
        .map(|x| x.2)
        .collect();
    let q_consequence = if all_visited_qs.len() >= 2 {
        all_visited_qs.sort_by(f32::total_cmp);
        let med = all_visited_qs[all_visited_qs.len() / 2];
        let top = *all_visited_qs.last().unwrap_or(&q_best);
        (top - med).max(0.0)
    } else {
        0.0
    };

    let policy = if full_k_shrinkage {
        // Carbon High `[solo-v7b]` Point #3: True Convex Empirical-Bayes Shrinkage with
        // variance-normalized MCTS evidence so `PatronTour`'s smaller 22-step rollout Q spread
        // (`~0.04..0.07`) cleanly overrides `Greedy` (`1.6%` win rate) while tied rollouts still
        // break smoothly via deterministic `base` (`KL ~ 0.30–0.40`)!
        let max_s = safe_max_finite(quick_scores.iter().copied()).unwrap_or(0.0);
        let (q_sum, q_cnt) = arena[0]
            .edges
            .iter()
            .filter(|e| e.visits > 0)
            .fold((0.0f32, 0u32), |(acc, n), e| {
                (acc + e.value_sum / e.visits as f32, n + 1)
            });
        let q_baseline = if q_cnt > 0 {
            q_sum / q_cnt as f32
        } else {
            0.0
        };
        let q_var = if q_cnt >= 2 {
            arena[0]
                .edges
                .iter()
                .filter(|e| e.visits > 0)
                .map(|e| {
                    let dq = (e.value_sum / e.visits as f32) - q_baseline;
                    dq * dq
                })
                .sum::<f32>()
                / q_cnt as f32
        } else {
            0.045 * 0.045
        };
        let q_std = q_var.sqrt().clamp(0.030, 0.060);
        let best_visits = ranked.first().map_or(0, |x| x.1);

        let mut probs = Vec::with_capacity(all_root_legal.len());
        for (&a, &sc) in all_root_legal.iter().zip(&quick_scores) {
            let base = if sc.is_finite() {
                (sc - max_s) / 0.115
            } else {
                f32::NEG_INFINITY
            };
            let mut l = if let Some(e) =
                arena[0].edges.iter().find(|e| e.action == a && e.visits > 0)
            {
                let v = e.visits as f32;
                let q = e.value_sum / v;
                let w = v / (v + 8.0);
                (1.0 - 0.55 * w) * base + w * ((q - q_baseline) / q_std)
            } else {
                base
            };
            if a == best_act && best_visits >= 24 {
                l += 0.35;
            }
            probs.push(l);
        }
        softmax_in_place(&mut probs);
        all_root_legal.iter().copied().zip(probs).collect()
    } else if q_sharpened_dist {
        let has_multi = ranked.iter().any(|x| x.1 >= 2);
        let min_visits = if has_multi { 2 } else { 1 };
        let max_q = safe_max_finite(
            ranked
                .iter()
                .filter(|x| x.1 >= min_visits)
                .map(|x| x.2),
        );
        let filtered: Vec<(SoloAction, u32, f32)> = ranked
            .iter()
            .filter(|x| {
                x.1 >= min_visits
                    && max_q.is_none_or(|mq| !(x.1 <= 4 && x.2 < mq - 0.12))
            })
            .map(|&(a, v, q, _)| (a, v, q))
            .collect();
        if filtered.is_empty() {
            vec![(best_act, 1.0)]
        } else {
            softmax_visit_weighted_q(&filtered, 0.035)
        }
    } else {
        ranked
            .into_iter()
            .filter(|x| x.1 > 0)
            .map(|(a, v, _, _)| (a, v as f32 / total_visits))
            .collect()
    };

    SoloActionDecision {
        action: best_act,
        policy,
        q_gap,
        q_consequence,
        est_p_win,
        is_forced: false,
    }
}
