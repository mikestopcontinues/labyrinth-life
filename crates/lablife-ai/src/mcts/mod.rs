mod config;
mod gumbel;
mod session;
mod tree;

pub use config::{
    AlphaZeroTier, AsyncLeafEvaluator, CachedFastNet, EvalOutput, MctsConfig, SearchResult,
    SearchStrategy,
};
pub use session::{
    MctsSession, SessionPrevMeta, abs_to_ego, determinize_hidden_info, terminal_outcome,
};
pub use tree::hash_encoded_leaf_128;

use crate::encoder::{
    ACTION_DIM, MAX_PLAYERS, STATE_DIM, encode_state_and_actions_legal, get_candidate_actions,
};
use crate::fast_net::FastNet;
use config::uniform_eval_output;
use gumbel::{
    GumbelRunParams, add_dirichlet_noise, build_gumbel_root_policy, run_gumbel_halving_async,
    select_index_from_weights,
};
use lablife_nn::poll_ready_once;
use lablife_rules::engine::get_acting_player_index;
use lablife_rules::types::{GameAction, GamePhase, GameState, PlayerId};
use session::{CachedTree, MctsNode, actor_val_sum, ego_team_val, ego_to_abs};
use tree::{DecisionTransTable, RootSlotPlan, descend_and_eval_batch_async};

/// Runs one determinized tree (reusing `existing_tree` if present) and returns:
/// `(visit_counts, q_sums, q_counts, updated_tree)`.
#[allow(clippy::too_many_arguments)]
async fn run_single_determinized_tree_async<E>(
    existing_tree: Option<CachedTree>,
    det_root: GameState,
    root_actor: PlayerId,
    root_actions: &[GameAction],
    ego_v: [f32; MAX_PLAYERS],
    root_logits: &[f32],
    mut root_priors: Vec<f32>,
    eval: &E,
    strategy: SearchStrategy,
    rng_state: &mut u32,
    trans: &mut DecisionTransTable,
) -> (Vec<f32>, Vec<f32>, Vec<f32>, CachedTree)
where
    E: AsyncLeafEvaluator<STATE_DIM, ACTION_DIM, Output = EvalOutput>,
{
    let n = det_root.players.len();
    let k = root_actions.len();
    let (simulations, applied_dirichlet) = match strategy {
        SearchStrategy::Direct { .. } => (0, false),
        SearchStrategy::Puct {
            simulations,
            dirichlet_alpha,
            dirichlet_eps,
            ..
        } => {
            let apply = dirichlet_eps > 0.0;
            if apply {
                add_dirichlet_noise(&mut root_priors, dirichlet_alpha, dirichlet_eps, rng_state);
            }
            (simulations, apply)
        }
        SearchStrategy::Gumbel { simulations, .. } => (simulations, false),
    };

    let mut reused_valid_sims = 0usize;
    let (mut nodes, root_idx) = if let Some(mut ct) = existing_tree {
        let r = &mut ct.nodes[ct.root_idx];
        if !r.expanded || r.actions.len() != k || r.actions.as_slice() != root_actions {
            r.actions = root_actions.to_vec();
            r.children = vec![None; k];
            r.logits = root_logits.to_vec();
            r.priors = root_priors;
            r.eval_ego_v = ego_v;
            r.noised_priors = applied_dirichlet;
            r.expanded = true;
            if r.visits == 0 {
                r.visits = 1;
                r.value_sum = ego_to_abs(&ego_v, root_actor, n);
            }
        } else {
            reused_valid_sims = (r.visits as usize).saturating_sub(1);
            r.logits = root_logits.to_vec();
            r.priors = root_priors;
            r.eval_ego_v = ego_v;
            r.noised_priors = applied_dirichlet;
        }
        (ct.nodes, ct.root_idx)
    } else {
        let mut nodes: Vec<MctsNode> = Vec::with_capacity(simulations + 4);
        let mut root = MctsNode::new(det_root);
        root.actions = root_actions.to_vec();
        root.children = vec![None; k];
        root.logits = root_logits.to_vec();
        root.priors = root_priors;
        root.eval_ego_v = ego_v;
        root.noised_priors = applied_dirichlet;
        root.expanded = true;
        root.visits = 1;
        root.value_sum = ego_to_abs(&ego_v, root_actor, n);
        nodes.push(root);
        (nodes, 0)
    };

    let actor_u = root_actor as usize;
    match strategy {
        SearchStrategy::Gumbel {
            simulations,
            determinizations,
            top_k,
            c_puct,
            fpu_reduction,
            temperature,
            gumbel_noise,
            fast_argmax_clinch,
        } if k > 1 && simulations >= 4 => {
            let can_fast_clinch =
                fast_argmax_clinch && determinizations <= 1 && !gumbel_noise && temperature <= 0.05;
            run_gumbel_halving_async(
                &mut nodes,
                root_idx,
                actor_u,
                n,
                ego_v,
                root_logits,
                GumbelRunParams {
                    simulations,
                    top_k,
                    c_puct,
                    fpu_reduction,
                    gumbel_noise,
                    can_fast_clinch,
                },
                eval,
                rng_state,
                trans,
            )
            .await;
        }
        SearchStrategy::Direct { .. } => {}
        SearchStrategy::Puct {
            simulations,
            c_puct,
            fpu_reduction,
            ..
        }
        | SearchStrategy::Gumbel {
            simulations,
            c_puct,
            fpu_reduction,
            ..
        } => {
            // Gentle Visit-Only Virtual-Loss Batched PUCT (B=4 for >=48 sims, B=2 for >=16 sims):
            // preserves full tree depth and sharp policy targets while accelerating leaves!
            let min_fresh_puct = (simulations / 4).max(4).min(simulations);
            let target_puct_sims = simulations
                .saturating_sub(reused_valid_sims)
                .max(min_fresh_puct);
            let leaf_batch = if simulations >= 48 {
                4usize
            } else if simulations >= 16 {
                2usize
            } else {
                1usize
            };
            let mut remaining = target_puct_sims;
            while remaining > 0 {
                let b = remaining.min(leaf_batch);
                descend_and_eval_batch_async(
                    &mut nodes,
                    root_idx,
                    RootSlotPlan::Puct {
                        root_actor: actor_u,
                        count: b,
                    },
                    n,
                    eval,
                    c_puct,
                    fpu_reduction,
                    rng_state,
                    trans,
                )
                .await;
                remaining -= b;
            }
        }
    }

    let r = &nodes[root_idx];
    let mut visits = vec![0.0f32; k];
    let mut q_sums = vec![0.0f32; k];
    let mut q_counts = vec![0.0f32; k];
    for i in 0..k {
        if let Some(c_idx) = r.children[i] {
            let cn = &nodes[c_idx];
            if cn.visits > 0 {
                let v = cn.visits as f32;
                visits[i] = v;
                q_sums[i] = actor_val_sum(&cn.value_sum, actor_u);
                q_counts[i] = v;
            }
        }
    }

    (
        visits,
        q_sums,
        q_counts,
        CachedTree {
            nodes,
            root_idx,
            pending_auto_steps: 0,
        },
    )
}

fn build_puct_root_policy(
    agg_visits: &[f32],
    agg_q_sum: &[f32],
    agg_q_cnt: &[f32],
    root_ego_v: f32,
    prune_policy_target: bool,
    temperature: f32,
    rng_state: &mut u32,
) -> (Vec<f32>, usize) {
    let k = agg_visits.len();
    let sum_v: f32 = agg_visits.iter().sum();
    let policy: Vec<f32> = if sum_v > 0.0 {
        if prune_policy_target {
            // KataGo-style policy target pruning: strip low-Q exploration probes
            // and gently sharpen visit weights so the policy head learns a crisp prior
            // across K=40..64 actions without collapsing to one-hot.
            let mut best_i = 0usize;
            let mut best_v = -1.0f32;
            for (i, &v) in agg_visits.iter().take(k).enumerate() {
                if v > best_v {
                    best_v = v;
                    best_i = i;
                }
            }
            let best_q = if agg_q_cnt[best_i] > 0.0 {
                agg_q_sum[best_i] / agg_q_cnt[best_i]
            } else {
                root_ego_v
            };
            let mut pruned = vec![0.0f32; k];
            let mut p_sum = 0.0f32;
            for i in 0..k {
                let v = agg_visits[i];
                if v <= 0.0 {
                    continue;
                }
                let qi = if agg_q_cnt[i] > 0.0 {
                    agg_q_sum[i] / agg_q_cnt[i]
                } else {
                    0.0
                };
                if i != best_i && v <= 2.0 && qi < best_q - 0.015 {
                    continue;
                }
                let w = v.powf(1.30);
                pruned[i] = w;
                p_sum += w;
            }
            if p_sum > 0.0 {
                for w in &mut pruned {
                    *w /= p_sum;
                }
                pruned
            } else {
                agg_visits.iter().map(|&v| v / sum_v).collect()
            }
        } else {
            agg_visits.iter().map(|&v| v / sum_v).collect()
        }
    } else {
        vec![1.0 / (k as f32); k]
    };
    let chosen = select_index_from_weights(agg_visits, temperature, rng_state);
    (policy, chosen)
}

fn equal_root_value(n: usize) -> [f32; MAX_PLAYERS] {
    let mut eq = [0.0f32; MAX_PLAYERS];
    let count = n.clamp(1, MAX_PLAYERS);
    eq[..count].fill(1.0 / (count as f32));
    eq
}

fn empty_actions_result(root_state: &GameState, n: usize, root_actor: PlayerId) -> SearchResult {
    let root_value = terminal_outcome(root_state).map_or_else(
        || equal_root_value(n),
        |abs| abs_to_ego(&abs, root_actor, n),
    );
    SearchResult {
        chosen_action: GameAction::PowerFizzle,
        state_feat: [0.0f32; STATE_DIM],
        action_feats: Vec::new(),
        visit_policy: Vec::new(),
        root_value,
        root_actor,
        kl_policy_prior: 0.0,
        prior_top1_overthrown: false,
        q_spread: 0.0,
    }
}

fn forced_single_action_result(
    chosen_action: GameAction,
    n: usize,
    root_actor: PlayerId,
) -> SearchResult {
    SearchResult {
        chosen_action,
        state_feat: [0.0f32; STATE_DIM],
        action_feats: Vec::new(),
        visit_policy: vec![1.0],
        root_value: equal_root_value(n),
        root_actor,
        kl_policy_prior: 0.0,
        prior_top1_overthrown: false,
        q_spread: 0.0,
    }
}

/// Runs fair Information-Set Determinized Multiplayer MCTS asynchronously over any `AsyncLeafEvaluator`.
pub async fn run_mcts_with_session_async<E>(
    root_state: &GameState,
    eval: &E,
    cfg: &MctsConfig,
    rng_state: &mut u32,
    mut session: Option<&mut MctsSession>,
) -> SearchResult
where
    E: AsyncLeafEvaluator<STATE_DIM, ACTION_DIM, Output = EvalOutput>,
{
    let n = root_state.players.len();
    let root_actor = get_acting_player_index(root_state).unwrap_or(root_state.active_player_index);
    let total_sims = cfg.simulations();
    let temperature = cfg.temperature();

    // On blind-draw decision roots (ChooseVoidGoal, or ChoosePower offering Luck/Greed/Philosophy),
    // automatically split the simulation budget across >= 8 independent determinizations so
    // MCTS estimates E[V(drawn)] instead of probability-matching a single sampled card!
    let is_blind_void_root = matches!(root_state.phase, GamePhase::ChooseVoidGoal { .. })
        && root_state.ruleset.goal_swap != lablife_rules::types::GoalSwapMode::KeepGoalHand;
    let is_blind_root = is_blind_void_root
        || matches!(root_state.phase, GamePhase::ChoosePower { played_card_id, .. } if {
            let ps = root_state.card(played_card_id).powers;
            (ps.contains(&lablife_rules::types::Power::Luck)
                && root_state.ruleset.luck_mode().is_some())
                || (ps.contains(&lablife_rules::types::Power::Philosophy)
                    && matches!(
                        root_state.ruleset.philosophy_mode(),
                        Some(
                            lablife_rules::types::PhilosophyMode::DiscardBlindTop
                                | lablife_rules::types::PhilosophyMode::DiscardDraw2Pick1
                                | lablife_rules::types::PhilosophyMode::DiscardDraw1Hand
                        )
                    ))
                || ps.contains(&lablife_rules::types::Power::Greed)
        });

    let cached_root_eval = if !cfg.record_features && !is_blind_root && total_sims > 0 {
        session
            .as_deref()
            .and_then(|sess| sess.peek_cached_root_eval(root_state, root_actor))
    } else {
        None
    };

    let (root_actions, root_state_feat, root_action_feats, ego_v, root_logits, root_priors) =
        if let Some((acts, ev, logits, priors)) = cached_root_eval {
            if acts.is_empty() {
                return empty_actions_result(root_state, n, root_actor);
            }
            if acts.len() == 1 {
                return forced_single_action_result(acts[0], n, root_actor);
            }
            (acts, [0.0f32; STATE_DIM], Vec::new(), ev, logits, priors)
        } else {
            let root_actions = get_candidate_actions(root_state, rng_state);
            if root_actions.is_empty() {
                return empty_actions_result(root_state, n, root_actor);
            }
            if root_actions.len() == 1 {
                return forced_single_action_result(root_actions[0], n, root_actor);
            }

            let (sf, af) = encode_state_and_actions_legal(root_state, &root_actions);
            let (ev, logits, priors, saved_sf, saved_af) = if cfg.record_features {
                let root_s_arr = [sf];
                let root_a_arr = [af.as_slice()];
                let (ev, logits, priors) = eval
                    .eval_batch(&root_s_arr, &root_a_arr, n)
                    .await
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| uniform_eval_output(n, root_actions.len()));
                (ev, logits, priors, sf, af)
            } else {
                let (ev, logits, priors) = eval
                    .eval_batch_owned(vec![sf], vec![af], n)
                    .await
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| uniform_eval_output(n, root_actions.len()));
                (ev, logits, priors, [0.0f32; STATE_DIM], Vec::new())
            };
            (root_actions, saved_sf, saved_af, ev, logits, priors)
        };

    // Policy-Only fast mode (Novice difficulty: 0 tree simulations)
    if total_sims == 0 {
        let chosen_idx = select_index_from_weights(&root_priors, temperature, rng_state);
        return SearchResult {
            chosen_action: root_actions[chosen_idx],
            state_feat: root_state_feat,
            action_feats: root_action_feats,
            visit_policy: root_priors,
            root_value: ego_v,
            root_actor,
            kl_policy_prior: 0.0,
            prior_top1_overthrown: false,
            q_spread: 0.0,
        };
    }

    let mut reusable: Vec<CachedTree> = if let Some(ref mut sess) = session {
        if is_blind_root {
            sess.clear();
            Vec::new()
        } else {
            sess.take_matching_trees(root_state, root_actor)
        }
    } else {
        Vec::new()
    };

    let k = root_actions.len();
    let base_dets = cfg.determinizations().max(1);
    let eff_cfg = if is_blind_root && total_sims >= 16 && base_dets < 8 {
        let d = 8usize;
        cfg.with_eval_budget(d, (total_sims / d).max(2))
    } else {
        cfg.with_eval_budget(base_dets, total_sims)
    };
    let dets = eff_cfg.determinizations();
    let mut agg_visits = vec![0.0f32; k];
    let mut agg_q_sum = vec![0.0f32; k];
    let mut agg_q_cnt = vec![0.0f32; k];

    let mut new_trees = Vec::with_capacity(dets);
    let mut agg_root_abs_val = [0.0f32; MAX_PLAYERS];
    let mut agg_root_visits = 0.0f32;
    let mut trans_table = DecisionTransTable::new((eff_cfg.simulations() * dets * 2).max(256));
    for _ in 0..dets {
        let cached = reusable.pop();
        let det_root = if cached.is_some() {
            root_state.clone()
        } else {
            determinize_hidden_info(root_state, root_actor, rng_state)
        };
        let (visits, qs, qc, tree) = run_single_determinized_tree_async(
            cached,
            det_root,
            root_actor,
            &root_actions,
            ego_v,
            &root_logits,
            root_priors.clone(),
            eval,
            eff_cfg.strategy,
            rng_state,
            &mut trans_table,
        )
        .await;
        for i in 0..k {
            agg_visits[i] += visits[i];
            agg_q_sum[i] += qs[i];
            agg_q_cnt[i] += qc[i];
        }
        let rnode = &tree.nodes[tree.root_idx];
        if rnode.visits > 0 {
            agg_root_visits += rnode.visits as f32;
            for p in 0..n {
                agg_root_abs_val[p] += rnode.value_sum[p];
            }
        }
        new_trees.push(tree);
    }

    let root_value = if agg_root_visits > 0.0 {
        let mut abs_v = [0.0f32; MAX_PLAYERS];
        for p in 0..n {
            abs_v[p] = (agg_root_abs_val[p] / agg_root_visits).clamp(0.0, 1.0);
        }
        abs_to_ego(&abs_v, root_actor, n)
    } else {
        ego_v
    };

    if let Some(sess) = session {
        if is_blind_root {
            sess.clear();
        } else {
            sess.store_trees(new_trees, root_state, root_actor);
        }
    }

    let (visit_policy, chosen_idx) = match cfg.strategy {
        SearchStrategy::Gumbel { .. } => build_gumbel_root_policy(
            &agg_visits,
            &agg_q_sum,
            &agg_q_cnt,
            &root_priors,
            &root_logits,
            &ego_v,
            n,
            temperature,
            rng_state,
        ),
        SearchStrategy::Puct {
            prune_policy_target,
            ..
        } => build_puct_root_policy(
            &agg_visits,
            &agg_q_sum,
            &agg_q_cnt,
            ego_team_val(&ego_v),
            prune_policy_target,
            temperature,
            rng_state,
        ),
        SearchStrategy::Direct { .. } => (root_priors.clone(), 0),
    };

    let mut prior_top = 0usize;
    let mut prior_max = f32::NEG_INFINITY;
    let mut search_top = 0usize;
    let mut search_max = f32::NEG_INFINITY;
    let mut kl_policy_prior = 0.0f32;
    let mut visited_qs: Vec<f32> = Vec::with_capacity(k);
    for i in 0..k {
        if root_priors[i] > prior_max {
            prior_max = root_priors[i];
            prior_top = i;
        }
        if visit_policy[i] > search_max {
            search_max = visit_policy[i];
            search_top = i;
        }
        if visit_policy[i] > 1e-6 {
            kl_policy_prior += visit_policy[i] * (visit_policy[i] / root_priors[i].max(1e-6)).ln();
        }
        if agg_q_cnt[i] > 0.0 {
            visited_qs.push(agg_q_sum[i] / agg_q_cnt[i]);
        }
    }
    let q_spread = if visited_qs.len() >= 2 {
        visited_qs.sort_by(f32::total_cmp);
        let q_max = visited_qs[visited_qs.len() - 1];
        let q_med = visited_qs[visited_qs.len() / 2];
        (q_max - q_med).max(0.0)
    } else {
        0.0
    };

    SearchResult {
        chosen_action: root_actions[chosen_idx],
        state_feat: root_state_feat,
        action_feats: root_action_feats,
        visit_policy,
        root_value,
        root_actor,
        kl_policy_prior: kl_policy_prior.max(0.0),
        prior_top1_overthrown: search_top != prior_top,
        q_spread,
    }
}

/// Runs fair Information-Set Determinized Multiplayer MCTS reusing a caller-owned `CachedFastNet`
/// (amortizing `MpRuleCache` across an entire game as well as all simulations within a search).
#[inline]
pub fn run_mcts_with_cached_net(
    root_state: &GameState,
    eval: &CachedFastNet<'_>,
    cfg: &MctsConfig,
    rng_state: &mut u32,
    session: Option<&mut MctsSession>,
) -> SearchResult {
    eval.reset_search_root();
    poll_ready_once(run_mcts_with_session_async(
        root_state, eval, cfg, rng_state, session,
    ))
}

/// Runs fair Information-Set Determinized Multiplayer MCTS (with optional within-turn subtree reuse),
/// caching `MpRuleCache` once per search root across all determinizations and leaf batches.
#[inline]
pub fn run_mcts_with_session(
    root_state: &GameState,
    net: &FastNet,
    cfg: &MctsConfig,
    rng_state: &mut u32,
    session: Option<&mut MctsSession>,
) -> SearchResult {
    let cached = CachedFastNet::new(net);
    run_mcts_with_cached_net(root_state, &cached, cfg, rng_state, session)
}

/// Stateless convenience entrypoint (no cross-turn session reuse).
#[inline]
pub fn run_mcts(
    root_state: &GameState,
    net: &FastNet,
    cfg: &MctsConfig,
    rng_state: &mut u32,
) -> SearchResult {
    run_mcts_with_session(root_state, net, cfg, rng_state, None)
}
