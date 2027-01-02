use super::placement::{has_any_placement_for_hand, is_maze_sealed_deadlock};
use super::powers::{enter_greed_play, finish_after_power, finish_after_power_no_draw};
use super::public_viewer_mask;
use super::scoring::{
    check_victory_at_turn_start, end_in_draw, finish_hazard_step, record_completed_turn_telemetry,
    start_move_for_active,
};
use crate::types::{
    ActiveMoveContext, AfterMove, GameOverReason, GamePhase, GameState, GoalPickResume,
    GoalSwapMode, GoalSwapResume, LuckMode, PendingPowerContext, PlayerId, Power, PowerSourceKey,
    SideHustleChainState, TurnResume,
};
use lablife_core::{CardId, shuffle_with_rng};

#[inline]
pub(super) fn replace_player_goal(state: &mut GameState, player_idx: usize, new_goal: CardId) {
    if let Some(old) = state.players[player_idx].goal_card_id.replace(new_goal) {
        state.discard_pile.push(old);
    }
}

pub(super) fn reshuffle_discard_if_needed(state: &mut GameState) {
    if !state.draw_pile.is_empty() || state.discard_pile.is_empty() {
        return;
    }
    let (shuffled, next_rng) = shuffle_with_rng(&state.discard_pile, state.rng_state);
    state.rng_state = next_rng;
    state.draw_pile = shuffled;
    state.discard_pile.clear();
    state.telemetry.reshuffles += 1;
}

pub(super) fn ensure_draw_pile_for_luck(state: &mut GameState) {
    let needed = match state.ruleset.luck_mode() {
        None | Some(LuckMode::ReplaceHand) => return,
        Some(LuckMode::Draw2Keep3) => 2,
        Some(LuckMode::Draw3Keep3) => 3,
    };
    if state.draw_pile.len() >= needed || state.discard_pile.is_empty() {
        return;
    }
    let (shuffled, next_rng) = shuffle_with_rng(&state.discard_pile, state.rng_state);
    state.rng_state = next_rng;
    state.draw_pile.extend(shuffled);
    state.discard_pile.clear();
    state.telemetry.reshuffles += 1;
}

pub(super) fn perform_void_goal_swap(state: &mut GameState, mv: ActiveMoveContext) {
    let m_idx = mv.target_player_id as usize;
    match state.ruleset.goal_swap {
        GoalSwapMode::Draw2Pick1 => {
            reshuffle_discard_if_needed(state);
            if !state.draw_pile.is_empty() {
                let first = state.draw_pile.remove(0);
                reshuffle_discard_if_needed(state);
                if state.draw_pile.is_empty() {
                    replace_player_goal(state, m_idx, first);
                    finish_hazard_step(state, mv);
                } else {
                    let second = state.draw_pile.remove(0);
                    state.phase = GamePhase::SelectSwappedGoal {
                        player_id: mv.target_player_id,
                        candidates: vec![first, second],
                        resume: GoalSwapResume::VoidMove { mv },
                    };
                }
                return;
            }
        }
        GoalSwapMode::BlindTop => {
            reshuffle_discard_if_needed(state);
            if !state.draw_pile.is_empty() {
                let new_goal = state.draw_pile.remove(0);
                replace_player_goal(state, m_idx, new_goal);
                finish_hazard_step(state, mv);
                return;
            }
        }
        GoalSwapMode::Draw1PickHand => {
            if let Some(old) = state.players[m_idx].goal_card_id.take() {
                state.discard_pile.push(old);
            }
            reshuffle_discard_if_needed(state);
            if !state.draw_pile.is_empty() {
                let drawn = state.draw_pile.remove(0);
                state.players[m_idx].push_hand_card(drawn, 0);
            }
            if !state.players[m_idx].hand.is_empty() {
                state.phase = GamePhase::PickGoalFromHand {
                    player_id: mv.target_player_id,
                    disallow_card_id: None,
                    resume: GoalPickResume::VoidMove { mv },
                };
                return;
            }
        }
        GoalSwapMode::KeepGoalHand => {
            if !state.players[m_idx].hand.is_empty()
                && let Some(old) = state.players[m_idx].goal_card_id.take()
            {
                let public_mask = public_viewer_mask(state.players.len());
                state.players[m_idx].push_hand_card(old, public_mask);
                state.phase = GamePhase::PickGoalFromHand {
                    player_id: mv.target_player_id,
                    disallow_card_id: Some(old),
                    resume: GoalPickResume::VoidMove { mv },
                };
                return;
            }
        }
    }
    finish_hazard_step(state, mv);
}

pub(super) fn start_active_turn(state: &mut GameState) {
    state.turn_moved = false;
    state.turn_played_card = false;
    state.pending_hand_trim = false;
    state.bonus_move_steps = 0;
    state.move_start_had_safe_path = false;
    state.move_start_had_safe_neg_path = false;
    state.side_hustle_followup = None;
    state.turn_scored_coords.clear();

    let active_idx = state.active_player_index as usize;
    state.turn_start_score = state.players[active_idx].score;
    state.turn_raw_score_delta = 0;
    state.turn_scored_positive = false;
    if check_victory_at_turn_start(state) {
        return;
    }
    for &cid in &state.players[active_idx].hand {
        let p = state.card(cid).powers;
        state.telemetry.hand_turns_held[p[0].index()] += 1;
        state.telemetry.hand_turns_held[p[1].index()] += 1;
    }

    let hand = state.players[active_idx].hand.clone();
    if !hand.is_empty() && has_any_placement_for_hand(state, &hand) {
        state.phase = GamePhase::ChooseTurnOrder;
    } else if !hand.is_empty() && is_maze_sealed_deadlock(state) {
        end_in_draw(state, GameOverReason::DeadlockTie);
    } else {
        start_move_for_active(state, AfterMove::EndTurn);
    }
}

pub(super) fn advance_turn(state: &mut GameState) {
    record_completed_turn_telemetry(state);
    if super::chapters::try_start_next_chapter_pivot(state) {
        return;
    }
    finish_advance_turn(state);
}

pub(super) fn finish_advance_turn(state: &mut GameState) {
    if state.draw_pile.is_empty()
        && state.discard_pile.is_empty()
        && state.players.iter().all(|p| p.hand.is_empty())
    {
        end_in_draw(state, GameOverReason::DrawExhausted);
        return;
    }

    state.active_player_index =
        ((state.active_player_index as usize + 1) % state.players.len()) as PlayerId;
    state.turn += 1;
    start_active_turn(state);
}

pub(super) fn complete_post_draw_resume(state: &mut GameState, resume: TurnResume) {
    if !matches!(
        resume,
        TurnResume::GreedFirstDraw { .. } | TurnResume::GreedBonus { .. }
    ) && let Some((cid, other_power, first_bit)) = state.side_hustle_followup.take()
    {
        let src = PowerSourceKey::Played(cid);
        let sh_greed_depth = u8::from(first_bit == Power::Greed.bit());
        let child = PendingPowerContext {
            power: other_power,
            source_key: src,
            chain_sources: vec![src],
            chain_powers_mask: first_bit | other_power.bit(),
            greed_depth: sh_greed_depth,
        };
        if super::actions::power_is_live(state, &child) {
            state.telemetry.side_hustle_triggers += 1;
            state.phase = GamePhase::ChoosePower {
                played_card_id: cid,
                is_greed_bonus: true,
                greed_depth: sh_greed_depth,
                side_hustle_chain: Some(Box::new(SideHustleChainState {
                    chain_sources: vec![src],
                    chain_powers_mask: first_bit,
                })),
            };
            return;
        }
    }

    match resume {
        TurnResume::AfterPlayMove => start_move_for_active(state, AfterMove::EndTurn),
        TurnResume::GreedFirstDraw { greed_depth } => {
            draw_card_for_active(state, TurnResume::GreedBonus { greed_depth });
        }
        TurnResume::GreedBonus { greed_depth } => enter_greed_play(state, greed_depth),
        TurnResume::EndTurn | TurnResume::LuckDraw { .. } | TurnResume::PhilosophyDraw { .. } => {
            advance_turn(state);
        }
    }
}

pub(super) fn finish_or_trim_hand(state: &mut GameState, resume: TurnResume) {
    let enforce_cap = state.pending_hand_trim
        || matches!(resume, TurnResume::EndTurn | TurnResume::AfterPlayMove);
    if enforce_cap {
        state.pending_hand_trim = false;
        let active_idx = state.active_player_index as usize;
        let max_hand = state.max_hand_size();
        if state.players[active_idx].hand.len() > max_hand as usize {
            state.phase = GamePhase::TrimHand { max_hand, resume };
            return;
        }
    }
    complete_post_draw_resume(state, resume);
}

pub(super) fn draw_card_for_active(state: &mut GameState, resume: TurnResume) {
    reshuffle_discard_if_needed(state);

    if state.draw_pile.is_empty() {
        match resume {
            TurnResume::EndTurn
            | TurnResume::AfterPlayMove
            | TurnResume::GreedFirstDraw { .. }
            | TurnResume::GreedBonus { .. } => finish_or_trim_hand(state, resume),
            TurnResume::PhilosophyDraw { is_greed_bonus } => {
                finish_after_power(state, is_greed_bonus);
            }
            TurnResume::LuckDraw { .. } => finish_after_power_no_draw(state),
        }
        return;
    }

    let drawn = state.draw_pile.remove(0);
    state.players[state.active_player_index as usize].push_hand_card(drawn, 0);

    match resume {
        TurnResume::EndTurn
        | TurnResume::AfterPlayMove
        | TurnResume::GreedFirstDraw { .. }
        | TurnResume::GreedBonus { .. } => finish_or_trim_hand(state, resume),
        TurnResume::PhilosophyDraw { is_greed_bonus } => {
            finish_after_power(state, is_greed_bonus);
        }
        TurnResume::LuckDraw {
            remaining,
            is_greed_bonus,
        } => {
            if remaining > 1 {
                draw_card_for_active(
                    state,
                    TurnResume::LuckDraw {
                        remaining: remaining - 1,
                        is_greed_bonus,
                    },
                );
            } else {
                finish_after_power_no_draw(state);
            }
        }
    }
}
