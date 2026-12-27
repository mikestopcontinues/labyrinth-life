use super::config::{uniform_eval_output, AsyncLeafEvaluator, EvalOutput, MctsConfig};
use super::session::{actor_val_sum, ego_to_abs, MctsNode};
use crate::encoder::{
    encode_state_and_actions_legal, get_candidate_actions, ACTION_DIM, MAX_PLAYERS, STATE_DIM,
};
use core::hash::{BuildHasherDefault, Hasher};
use lablife_rules::engine::{apply_action, apply_action_mut, get_legal_actions};
use lablife_rules::types::{GameAction, GamePhase, GameState, GoalSwapSource};
use std::collections::HashMap;

/// Zero-overhead identity hasher for pre-hashed 128-bit `(u64, u64)` keys (eliminates SipHash-1-3).
#[derive(Default)]
pub(super) struct PrehashedU64Hasher(u64);

impl Hasher for PrehashedU64Hasher {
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
    fn write_u64(&mut self, i: u64) {
        if self.0 == 0 {
            self.0 = i;
        }
    }
}

/// 4-way ILP 128-bit hash over exact `(state_feat, action_feats)` neural-net inputs (~100 ns/leaf).
/// Breaks the serial multiply dependency chain so Apple Silicon executes 4 lanes per cycle while
/// staying L1-hot inside a single MCTS decision (`< 4 KB`).
#[inline]
#[must_use]
pub fn hash_encoded_leaf_128(sf: &[f32; STATE_DIM], af: &[[f32; ACTION_DIM]]) -> (u64, u64) {
    const P1: u64 = 0x0000_0100_0000_01b3;
    const P2: u64 = 0xbf58_476d_1ce4_e5b9;
    const P3: u64 = 0x94d0_49bb_1331_11eb;
    const P4: u64 = 0x517c_c1b7_2722_0a95;

    let k = af.len() as u64;
    let mut h0: u64 = 0xcbf2_9ce4_8422_2325 ^ k.wrapping_mul(P1);
    let mut h1: u64 = 0x9e37_79b9_7f4a_7c15 ^ k.wrapping_mul(P2);
    let mut h2: u64 = 0xa076_1d64_78bd_642f ^ k.wrapping_mul(P3);
    let mut h3: u64 = 0xe703_7ed1_a0b4_28db ^ k.wrapping_mul(P4);

    // STATE_DIM (384) and ACTION_DIM (128) are both exact multiples of 8 f32s (4 u64s).
    let (s_octs, _) = sf.as_chunks::<8>();
    for c in s_octs {
        let w0 = u64::from(c[0].to_bits()) | (u64::from(c[1].to_bits()) << 32);
        let w1 = u64::from(c[2].to_bits()) | (u64::from(c[3].to_bits()) << 32);
        let w2 = u64::from(c[4].to_bits()) | (u64::from(c[5].to_bits()) << 32);
        let w3 = u64::from(c[6].to_bits()) | (u64::from(c[7].to_bits()) << 32);
        h0 = (h0 ^ w0).wrapping_mul(P1);
        h1 = (h1 ^ w1).wrapping_mul(P2);
        h2 = (h2 ^ w2).wrapping_mul(P3);
        h3 = (h3 ^ w3).wrapping_mul(P4);
    }
    for act in af {
        let (a_octs, _) = act.as_chunks::<8>();
        for c in a_octs {
            let w0 = u64::from(c[0].to_bits()) | (u64::from(c[1].to_bits()) << 32);
            let w1 = u64::from(c[2].to_bits()) | (u64::from(c[3].to_bits()) << 32);
            let w2 = u64::from(c[4].to_bits()) | (u64::from(c[5].to_bits()) << 32);
            let w3 = u64::from(c[6].to_bits()) | (u64::from(c[7].to_bits()) << 32);
            h0 = (h0 ^ w0).wrapping_mul(P1);
            h1 = (h1 ^ w1).wrapping_mul(P2);
            h2 = (h2 ^ w2).wrapping_mul(P3);
            h3 = (h3 ^ w3).wrapping_mul(P4);
        }
    }
    let lo = (h0 ^ h2.rotate_left(29)).wrapping_mul(P2);
    let hi = (h1 ^ h3.rotate_left(31)).wrapping_mul(P3);
    (lo ^ (lo >> 33), hi ^ (hi >> 31))
}

pub(super) type DecisionTransTable =
    HashMap<(u64, u64), EvalOutput, BuildHasherDefault<PrehashedU64Hasher>>;

#[inline]
pub(super) fn advance_forced_child(parent_state: &GameState, action: GameAction) -> (GameState, u8) {
    let Ok(mut next_state) = apply_action(parent_state, action) else {
        return (parent_state.clone(), 0);
    };
    let mut auto_steps = 0u8;
    while !matches!(next_state.phase, GamePhase::GameOver { .. }) && auto_steps < 12 {
        // Interior ChooseVoidGoal must NOT peek at determinized draw_pile[0] via hindsight branching!
        // Resolve interior ChooseVoidGoal via public board-match expectation (+ public Crossroads if Crossroads3).
        if let GamePhase::ChooseVoidGoal { player_id, .. } = next_state.phase {
            let want_swap = crate::heuristic::should_swap_void_goal(&next_state, player_id);
            let forced = get_legal_actions(&next_state, 4);
            let chosen = if want_swap
                && forced.contains(&GameAction::ChooseVoidGoal { swap_goal: true })
            {
                GameAction::ChooseVoidGoal { swap_goal: true }
            } else {
                GameAction::ChooseVoidGoal { swap_goal: false }
            };
            if apply_action_mut(&mut next_state, chosen).is_err() {
                break;
            }
            auto_steps += 1;
            continue;
        }
        if let GamePhase::SelectSwappedGoal {
            player_id,
            ref source,
            ..
        } = next_state.phase
        {
            let mut stack_cands = [0u16; 4];
            let mut overflow_cands = Vec::new();
            let src_slice: &[lablife_core::CardId] = match source {
                GoalSwapSource::Crossroads => &next_state.crossroads_cards,
                GoalSwapSource::Drawn(c) => c,
            };
            let cands: &[lablife_core::CardId] = if src_slice.len() <= stack_cands.len() {
                stack_cands[..src_slice.len()].copy_from_slice(src_slice);
                &stack_cands[..src_slice.len()]
            } else {
                overflow_cands.extend_from_slice(src_slice);
                &overflow_cands
            };
            if !cands.is_empty() {
                let mut max_matches = 0u32;
                let mut match_counts = [0u32; 4];
                let mut overflow_matches = Vec::new();
                let counts: &[u32] = if cands.len() <= match_counts.len() {
                    for (i, &cid) in cands.iter().enumerate() {
                        let m = crate::heuristic::count_board_matches_for_card(&next_state, cid);
                        match_counts[i] = m;
                        if m > max_matches {
                            max_matches = m;
                        }
                    }
                    &match_counts[..cands.len()]
                } else {
                    overflow_matches.reserve(cands.len());
                    for &cid in cands {
                        let m = crate::heuristic::count_board_matches_for_card(&next_state, cid);
                        overflow_matches.push(m);
                        if m > max_matches {
                            max_matches = m;
                        }
                    }
                    &overflow_matches
                };

                let mut tied_count = 0usize;
                let mut best_cid = cands[0];
                for (&cid, &m) in cands.iter().zip(counts.iter()) {
                    if m == max_matches {
                        best_cid = cid;
                        tied_count += 1;
                    }
                }

                if tied_count > 1 {
                    let steps = lablife_rules::types::STEPS_PER_MOVE;
                    let ex_opt = next_state.players[player_id as usize].explorer;
                    let mut scratch = ex_opt.map(|_| next_state.clone());
                    let mut best_outlook: Option<f32> = None;
                    for (&cid, &m) in cands.iter().zip(counts.iter()) {
                        if m != max_matches {
                            continue;
                        }
                        let outlook = if let (Some(ex), Some(sc)) = (ex_opt, scratch.as_mut()) {
                            sc.copy_from(&next_state);
                            if apply_action_mut(
                                sc,
                                GameAction::SelectSwappedGoal { card_id: cid },
                            )
                            .is_ok()
                            {
                                crate::heuristic::evaluate_move_outlook(
                                    sc, player_id, ex, steps, true, 1,
                                )
                            } else {
                                0.0
                            }
                        } else {
                            0.0
                        };
                        if best_outlook
                            .is_none_or(|prev| outlook.total_cmp(&prev) != std::cmp::Ordering::Less)
                        {
                            best_outlook = Some(outlook);
                            best_cid = cid;
                        }
                    }
                }

                if apply_action_mut(
                    &mut next_state,
                    GameAction::SelectSwappedGoal { card_id: best_cid },
                )
                .is_err()
                {
                    break;
                }
                auto_steps += 1;
                continue;
            }
        }
        let forced = get_legal_actions(&next_state, 2);
        if forced.len() == 1 {
            if apply_action_mut(&mut next_state, forced[0]).is_err() {
                break;
            }
            auto_steps += 1;
        } else {
            break;
        }
    }
    (next_state, auto_steps)
}

#[inline]
pub(super) fn select_puct_slot(
    nodes: &[MctsNode],
    node_idx: usize,
    actor: usize,
    c_puct: f32,
    fpu_reduction: f32,
) -> usize {
    let node = &nodes[node_idx];
    let is_twin = node.state.is_twin_explorers;
    let total_v = (node.visits + node.in_flight as u32).max(1) as f32;
    let parent_sqrt = total_v.sqrt();
    let parent_q = if node.visits > 0 {
        actor_val_sum(is_twin, &node.value_sum, actor) / (node.visits as f32)
    } else if is_twin {
        0.5
    } else {
        1.0 / (node.state.players.len().max(1) as f32)
    };
    let fpu_q = (parent_q - fpu_reduction).clamp(0.0, 1.0);

    let mut best_slot = 0usize;
    let mut best_ucb = f32::NEG_INFINITY;
    for (i, &prior) in node.priors.iter().enumerate() {
        let (q, cv) = match node.children[i] {
            Some(c_idx) => {
                let cn = &nodes[c_idx];
                let eff_v = cn.visits + cn.in_flight as u32;
                if cn.visits > 0 {
                    let base_q = actor_val_sum(is_twin, &cn.value_sum, actor) / (cn.visits as f32);
                    let vl_q = (base_q - 0.04 * (cn.in_flight as f32)).max(0.0);
                    (vl_q, eff_v)
                } else {
                    let vl_q = (fpu_q - 0.04 * (cn.in_flight as f32)).max(0.0);
                    (vl_q, eff_v)
                }
            }
            None => (fpu_q, 0),
        };
        let u = c_puct * prior * parent_sqrt / (1.0 + cv as f32);
        let sc = q + u;
        if sc > best_ucb {
            best_ucb = sc;
            best_slot = i;
        }
    }
    best_slot
}

/// Expands & evaluates `unique_leaves` with L1-hot per-decision transposition lookup over exact
/// neural-net input tensors `(sf, af)` (deduplicating both across waves and within the same wave!).
pub(super) async fn expand_and_eval_leaves_async<E: AsyncLeafEvaluator>(
    nodes: &mut [MctsNode],
    unique_leaves: &[usize],
    n: usize,
    eval: &E,
    rng_state: &mut u32,
    trans: &mut DecisionTransTable,
) -> Vec<(usize, [f32; MAX_PLAYERS])> {
    let mut evaluated_vals: Vec<(usize, [f32; MAX_PLAYERS])> =
        Vec::with_capacity(unique_leaves.len());
    if unique_leaves.is_empty() {
        return evaluated_vals;
    }

    let mut miss_keys: Vec<(u64, u64)> = Vec::new();
    let mut state_feats: Vec<[f32; STATE_DIM]> = Vec::new();
    let mut action_vecs: Vec<Vec<[f32; ACTION_DIM]>> = Vec::new();
    let mut miss_consumers: Vec<(usize, Vec<GameAction>, usize)> = Vec::new();

    for &leaf_idx in unique_leaves {
        let cand = get_candidate_actions(&nodes[leaf_idx].state, rng_state);
        let (sf, af) = encode_state_and_actions_legal(&nodes[leaf_idx].state, &cand);
        let key = hash_encoded_leaf_128(&sf, &af);
        if let Some((ev, logits, priors)) = trans.get(&key) {
            let leaf_actor = nodes[leaf_idx]
                .actor_id
                .unwrap_or(nodes[leaf_idx].state.active_player_index);
            nodes[leaf_idx].actions = cand;
            nodes[leaf_idx].children = vec![None; nodes[leaf_idx].actions.len()];
            nodes[leaf_idx].logits.clone_from(logits);
            nodes[leaf_idx].priors.clone_from(priors);
            nodes[leaf_idx].eval_ego_v = *ev;
            nodes[leaf_idx].expanded = true;
            evaluated_vals.push((leaf_idx, ego_to_abs(ev, leaf_actor, n)));
        } else if let Some(pos) = miss_keys.iter().position(|&k| k == key) {
            miss_consumers.push((leaf_idx, cand, pos));
        } else {
            let pos = miss_keys.len();
            miss_keys.push(key);
            state_feats.push(sf);
            action_vecs.push(af);
            miss_consumers.push((leaf_idx, cand, pos));
        }
    }

    if !state_feats.is_empty() {
        let batch_out = eval.eval_batch_owned(state_feats, action_vecs, n).await;
        for (key, out) in miss_keys.iter().zip(batch_out.iter()) {
            trans.insert(*key, out.clone());
        }
        for (leaf_idx, cand, pos) in miss_consumers {
            let (ev, logits, priors) = batch_out
                .get(pos)
                .cloned()
                .unwrap_or_else(|| uniform_eval_output(n, cand.len()));
            let leaf_actor = nodes[leaf_idx]
                .actor_id
                .unwrap_or(nodes[leaf_idx].state.active_player_index);
            nodes[leaf_idx].actions = cand;
            nodes[leaf_idx].children = vec![None; nodes[leaf_idx].actions.len()];
            nodes[leaf_idx].logits = logits;
            nodes[leaf_idx].priors = priors;
            nodes[leaf_idx].eval_ego_v = ev;
            nodes[leaf_idx].expanded = true;
            evaluated_vals.push((leaf_idx, ego_to_abs(&ev, leaf_actor, n)));
        }
    }

    evaluated_vals
}

/// Specifies how the first root child slot is selected for each descent in a batched MCTS wave.
#[derive(Clone, Copy)]
pub(super) enum RootSlotPlan<'a> {
    /// Run `count` descents choosing the root slot dynamically via PUCT (`fpu_reduction * 0.75`).
    Puct { root_actor: usize, count: usize },
    /// Run `count` descents all entering the same forced root `slot`.
    Repeated { slot: usize, count: usize },
    /// Run one descent for each explicit root slot in `slots`.
    Explicit(&'a [usize]),
}

/// Unified batched async PUCT descent, leaf evaluation, and multiplayer virtual-loss backup
/// serving PUCT batches, single-child descents, and Gumbel multi-slot sweeps.
#[allow(clippy::too_many_arguments)]
pub(super) async fn descend_and_eval_batch_async<E: AsyncLeafEvaluator>(
    nodes: &mut Vec<MctsNode>,
    root_idx: usize,
    plan: RootSlotPlan<'_>,
    n: usize,
    eval: &E,
    cfg: &MctsConfig,
    rng_state: &mut u32,
    trans: &mut DecisionTransTable,
) {
    let batch_len = match plan {
        RootSlotPlan::Puct { count, .. } | RootSlotPlan::Repeated { count, .. } => count,
        RootSlotPlan::Explicit(slots) => slots.len(),
    };
    if batch_len == 0 {
        return;
    }

    let mut paths: Vec<(Vec<usize>, usize)> = Vec::with_capacity(batch_len);
    let mut unique_leaves: Vec<usize> = Vec::with_capacity(batch_len);

    for i in 0..batch_len {
        let mut path: Vec<usize> = Vec::with_capacity(16);
        path.push(root_idx);
        let first_slot = match plan {
            RootSlotPlan::Puct { root_actor, .. } => select_puct_slot(
                nodes,
                root_idx,
                root_actor,
                cfg.c_puct,
                cfg.fpu_reduction * 0.75,
            ),
            RootSlotPlan::Repeated { slot, .. } => slot,
            RootSlotPlan::Explicit(slots) => slots[i],
        };

        let mut curr = if let Some(child_idx) = nodes[root_idx].children[first_slot] {
            child_idx
        } else {
            let action = nodes[root_idx].actions[first_slot];
            let (next_state, auto_steps) = advance_forced_child(&nodes[root_idx].state, action);
            let new_idx = nodes.len();
            nodes.push(MctsNode::new_with_auto_steps(next_state, auto_steps));
            nodes[root_idx].children[first_slot] = Some(new_idx);
            new_idx
        };

        loop {
            path.push(curr);
            if nodes[curr].terminal_values.is_some()
                || !nodes[curr].expanded
                || nodes[curr].actions.is_empty()
            {
                break;
            }
            let Some(actor_id) = nodes[curr].actor_id else {
                break;
            };
            let best_slot = select_puct_slot(
                nodes,
                curr,
                actor_id as usize,
                cfg.c_puct,
                cfg.fpu_reduction,
            );
            if let Some(next_idx) = nodes[curr].children[best_slot] {
                curr = next_idx;
            } else {
                let action = nodes[curr].actions[best_slot];
                let (next_state, auto_steps) = advance_forced_child(&nodes[curr].state, action);
                let new_idx = nodes.len();
                nodes.push(MctsNode::new_with_auto_steps(next_state, auto_steps));
                nodes[curr].children[best_slot] = Some(new_idx);
                curr = new_idx;
                path.push(curr);
                break;
            }
        }

        // Apply virtual loss along path so concurrent descents spread cleanly across leaves.
        for &node_idx in &path {
            nodes[node_idx].in_flight += 1;
        }
        if nodes[curr].terminal_values.is_none()
            && !nodes[curr].expanded
            && !unique_leaves.contains(&curr)
        {
            unique_leaves.push(curr);
        }
        paths.push((path, curr));
    }

    let evaluated_vals =
        expand_and_eval_leaves_async(nodes, &unique_leaves, n, eval, rng_state, trans).await;

    for (path, leaf_idx) in paths {
        let leaf_vals = if let Some(tv) = nodes[leaf_idx].terminal_values {
            tv
        } else if let Some(&(_, vals)) = evaluated_vals.iter().find(|&&(idx, _)| idx == leaf_idx) {
            vals
        } else if nodes[leaf_idx].visits > 0 {
            let v = nodes[leaf_idx].visits as f32;
            let mut avg = [0.0f32; MAX_PLAYERS];
            for p in 0..n {
                avg[p] = nodes[leaf_idx].value_sum[p] / v;
            }
            avg
        } else {
            let mut eq = [0.0f32; MAX_PLAYERS];
            let share = 1.0 / (n.max(1) as f32);
            for v in eq.iter_mut().take(n) {
                *v = share;
            }
            eq
        };
        for node_idx in path {
            nodes[node_idx].in_flight -= 1;
            nodes[node_idx].visits += 1;
            for p in 0..n {
                nodes[node_idx].value_sum[p] += leaf_vals[p];
            }
        }
    }
}
