mod eval;
mod outlook;

pub use eval::{
    count_board_goal_matches, count_board_matches_for_card, evaluate_state_for_player,
    opponent_threat_weight, power_base_utility, prune_candidate_actions, prune_candidate_indices,
};
pub(crate) use eval::{evaluate_state_after_resolution, should_swap_void_goal};
pub use outlook::{
    evaluate_hijack_command_outlook, evaluate_move_outlook,
    evaluate_move_outlook_and_runway_with_overlay2,
    evaluate_move_outlook_and_runway_with_overlay2_memo, evaluate_move_outlook_with_overlay,
    measure_safe_runway, measure_safe_runway_with_overlay, measure_safe_runway_with_overlay2,
    OutlookMemo,
};

use crate::heuristic_market::pick_best_by_score;
use lablife_core::next_rng;
use lablife_rules::engine::{apply_action, get_acting_player_index, get_legal_actions};
use lablife_rules::types::{ExplorerState, GameAction, GamePhase, GameState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiDifficulty {
    Easy,
    Medium,
    Hard,
}

pub fn choose_ai_action(
    raw_state: &GameState,
    difficulty: AiDifficulty,
    rng_state: &mut u32,
) -> GameAction {
    let actions = get_legal_actions(raw_state, 250);
    assert!(
        !actions.is_empty(),
        "No legal actions in {:?}",
        raw_state.phase
    );
    if actions.len() == 1 {
        return actions[0];
    }

    let actor_id = get_acting_player_index(raw_state).unwrap_or(raw_state.active_player_index);

    // Scrub hidden draw_pile order (fair determinization) so Heuristic AI can never peek
    // at top-of-deck cards during Move-into-Void, Luck, Greed, or PlayCard lookahead!
    let mut scrubbed = raw_state.clone();
    if scrubbed.draw_pile.len() > 1 {
        let mut s = *rng_state;
        for i in (1..scrubbed.draw_pile.len()).rev() {
            let (ns, r) = next_rng(s);
            s = ns;
            let j = ((r * ((i + 1) as f64)).floor() as usize).min(i);
            scrubbed.draw_pile.swap(i, j);
        }
        *rng_state = s;
    }
    let state = &scrubbed;

    if difficulty == AiDifficulty::Easy {
        let (ns, r) = next_rng(*rng_state);
        *rng_state = ns;
        if r < 0.45 {
            let (ns2, r2) = next_rng(*rng_state);
            *rng_state = ns2;
            let idx = ((r2 * actions.len() as f64).floor() as usize).min(actions.len() - 1);
            return actions[idx];
        }
        let sample = prune_candidate_actions(state, actions, 24, rng_state, actor_id);
        return pick_best_by_score(
            &sample,
            |a| {
                apply_action(state, a).map_or(-1e9, |next| {
                    evaluate_state_for_player(&next, actor_id, AiDifficulty::Easy)
                })
            },
            rng_state,
            6.0,
        );
    }

    match &state.phase {
        GamePhase::Move(mv) => {
            let scorer_id = lablife_rules::engine::move_scorer_id(state, *mv);
            let is_hijack = scorer_id != mv.target_player_id;
            let maximize = mv.controller_player_id == scorer_id;
            let runway = if difficulty == AiDifficulty::Hard {
                lablife_rules::types::STEPS_PER_MOVE
            } else {
                3
            };
            let target_id = mv.target_player_id;
            let prev_score = state.players[scorer_id as usize].score;
            let temp = if difficulty == AiDifficulty::Medium {
                0.4
            } else {
                0.0
            };
            pick_best_by_score(
                &actions,
                |a| {
                    let Ok(next) = apply_action(state, a) else {
                        return -1e9;
                    };
                    if let GamePhase::GameOver { winner_ids, .. } = &next.phase {
                        return if winner_ids.contains(&actor_id) {
                            10_000.0
                        } else {
                            -10_000.0
                        };
                    }
                    let scorer = &next.players[scorer_id as usize];
                    let score_gain = ((scorer.score - prev_score) as f32) * 13.0;
                    if matches!(a, GameAction::PauseMoveToPlay)
                        && let Some(pmv) = next.paused_move
                    {
                        // Evaluate mid-stride play strictly over PlayCard placements and require
                        // strict stride improvement over continuing without pausing!
                        let base_out =
                            state.players[target_id as usize]
                                .explorer
                                .map_or(0.0, |ex| {
                                    evaluate_move_outlook(
                                        state,
                                        target_id,
                                        ex,
                                        pmv.steps_remaining,
                                        true,
                                        runway,
                                    ) * 12.0
                                });
                        let play_acts = get_legal_actions(&next, 32);
                        let mut best_pause = f32::NEG_INFINITY;
                        for pa in play_acts {
                            if !matches!(pa, GameAction::PlayCard { .. }) {
                                continue;
                            }
                            if let Ok(after_play) = apply_action(&next, pa) {
                                let out = after_play.players[target_id as usize]
                                    .explorer
                                    .map_or(0.0, |ex| {
                                        evaluate_move_outlook(
                                            &after_play,
                                            target_id,
                                            ex,
                                            pmv.steps_remaining,
                                            true,
                                            runway,
                                        ) * 12.0
                                    });
                                if out > best_pause {
                                    best_pause = out;
                                }
                            }
                        }
                        if best_pause > f32::NEG_INFINITY {
                            return if pmv.steps_remaining > 0 && best_pause <= base_out + 0.5 {
                                best_pause - 1.5
                            } else {
                                best_pause
                            };
                        }
                    }
                    let rem = if let GamePhase::Move(m2) = &next.phase {
                        m2.steps_remaining
                    } else {
                        0
                    };
                    let outlook = next.players[target_id as usize]
                        .explorer
                        .map_or(0.0, |ex| {
                            if is_hijack {
                                evaluate_hijack_command_outlook(&next, scorer_id, ex, rem) * 12.0
                            } else {
                                evaluate_move_outlook(&next, target_id, ex, rem, maximize, runway)
                                    * 12.0
                            }
                        });
                    let total = score_gain + outlook;
                    if maximize { total } else { -total }
                },
                rng_state,
                temp,
            )
        }
        GamePhase::ChooseVoidGoal { player_id, .. } => {
            // Use ONLY public board matches (+ public Crossroads cards under Crossroads3); never peek at hidden draw_pile!
            let want_swap = should_swap_void_goal(state, *player_id);
            if want_swap && actions.contains(&GameAction::ChooseVoidGoal { swap_goal: true }) {
                GameAction::ChooseVoidGoal { swap_goal: true }
            } else {
                GameAction::ChooseVoidGoal { swap_goal: false }
            }
        }
        GamePhase::SetupGoal { .. } => {
            let player = &state.players[actor_id as usize];
            let temp = if difficulty == AiDifficulty::Medium {
                0.5
            } else {
                0.0
            };
            pick_best_by_score(
                &actions,
                |a| {
                    let GameAction::SetupGoal { card_id } = a else {
                        return 0.0;
                    };
                    let goal = state.card(card_id);
                    let mut syn = 0.0;
                    for &other_id in &player.hand {
                        if other_id == card_id {
                            continue;
                        }
                        if (state.card(other_id).power_mask() & goal.power_mask()) != 0 {
                            syn += 3.0;
                        }
                    }
                    syn
                },
                rng_state,
                temp,
            )
        }
        GamePhase::SetupExplorer { .. } => {
            let cap = if difficulty == AiDifficulty::Hard {
                80
            } else {
                40
            };
            let sample = prune_candidate_actions(state, actions, cap, rng_state, actor_id);
            let runway = if difficulty == AiDifficulty::Hard {
                lablife_rules::types::STEPS_PER_MOVE
            } else {
                3
            };
            let temp = if difficulty == AiDifficulty::Medium {
                0.35
            } else {
                0.0
            };
            pick_best_by_score(
                &sample,
                |a| {
                    let GameAction::SetupExplorer { pos, facing } = a else {
                        return 0.0;
                    };
                    evaluate_move_outlook(
                        state,
                        actor_id,
                        ExplorerState { pos, facing },
                        lablife_rules::types::STEPS_PER_MOVE,
                        true,
                        runway,
                    )
                },
                rng_state,
                temp,
            )
        }
        GamePhase::ChoosePower { .. } => {
            let follow_cap = if difficulty == AiDifficulty::Hard {
                32
            } else {
                16
            };
            let temp = if difficulty == AiDifficulty::Medium {
                0.4
            } else {
                0.0
            };
            let mut local_rng = *rng_state;
            let best = pick_best_by_score(
                &actions,
                |a| {
                    crate::heuristic_market::score_choose_power_action(
                        state,
                        a,
                        actor_id,
                        difficulty,
                        follow_cap,
                        &mut local_rng,
                    )
                },
                rng_state,
                temp,
            );
            *rng_state = local_rng;
            best
        }
        GamePhase::DraftMarket { .. } => {
            let temp = if difficulty == AiDifficulty::Medium {
                0.4
            } else {
                0.0
            };
            pick_best_by_score(
                &actions,
                |a| crate::heuristic_market::score_draft_market_action(state, actor_id, a),
                rng_state,
                temp,
            )
        }
        GamePhase::SetupPlace { .. }
        | GamePhase::ChooseTurnOrder
        | GamePhase::SelectSwappedGoal { .. }
        | GamePhase::PlayCard { .. }
        | GamePhase::ResolvePower { .. }
        | GamePhase::TrimHand { .. }
        | GamePhase::DrawExhausted { .. }
        | GamePhase::GameOver { .. } => {
            let cap = if difficulty == AiDifficulty::Hard {
                46
            } else {
                22
            };
            let candidates = prune_candidate_actions(state, actions, cap, rng_state, actor_id);

            if difficulty == AiDifficulty::Hard
                && matches!(state.phase, GamePhase::PlayCard { .. })
                && let Some(chosen) = crate::heuristic_market::choose_hard_play_card_beam(
                    state,
                    &candidates,
                    actor_id,
                    rng_state,
                )
            {
                return chosen;
            }

            let temp = if difficulty == AiDifficulty::Medium {
                0.45
            } else {
                0.0
            };
            pick_best_by_score(
                &candidates,
                |a| {
                    apply_action(state, a).map_or(-1e9, |next| {
                        evaluate_state_after_resolution(&next, actor_id, difficulty)
                    })
                },
                rng_state,
                temp,
            )
        }
    }
}
