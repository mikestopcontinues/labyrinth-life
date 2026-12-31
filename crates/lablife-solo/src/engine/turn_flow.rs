use super::get_actor_explorer;
use crate::board::best_connected_explorer_on;
use crate::cards::draw_top;
use crate::config::SoloTurnOrderMode;
use crate::modes::{
    apply_end_of_turn_archetype, apply_end_of_turn_erosion, check_clock_expiration, lead_actor,
    lead_move_cadence, on_deck_or_clock_empty, start_turn_phase, validate_pawns_after_rollover,
};
use crate::types::{AfterSoloMove, MoveKind, SoloDefeatReason, SoloOutcome, SoloPhase, SoloState};
use lablife_rules::graph::is_valid_tile_pos;

pub(super) fn resume_after_move(state: &mut SoloState, after: AfterSoloMove) {
    match after {
        AfterSoloMove::PlayCard => {
            state.phase = SoloPhase::PlayCard {
                is_greed_bonus: false,
                greed_depth: 0,
            };
        }
        AfterSoloMove::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
        } => {
            state.phase = SoloPhase::ChoosePower {
                played_card_id,
                is_greed_bonus,
                greed_depth,
            };
        }
        AfterSoloMove::FinishPower {
            is_greed_bonus,
            greed_depth: _,
        } => {
            advance_after_power(state, is_greed_bonus);
        }
        AfterSoloMove::SecondExplorerMove {
            actor,
            steps,
            then_play_card,
        } => {
            let start = get_actor_explorer(state, actor).pos.coord;
            state.phase = SoloPhase::Move {
                actor,
                steps_remaining: steps,
                kind: MoveKind::Normal,
                after: if then_play_card {
                    AfterSoloMove::PlayCard
                } else {
                    AfterSoloMove::EndTurn
                },
                start_coord: start,
                hit_hazard_this_move: false,
                entered_other_hex_this_move: false,
            };
        }
        AfterSoloMove::EndTurn => {
            end_turn(state);
        }
    }
}

pub(super) fn advance_after_power(state: &mut SoloState, _is_greed_bonus: bool) {
    if state.turn_moved {
        resume_after_move(state, AfterSoloMove::EndTurn);
    } else {
        state.phase = begin_primary_move_phase(state, AfterSoloMove::EndTurn);
    }
}

pub(super) fn begin_primary_move_phase(state: &SoloState, after: AfterSoloMove) -> SoloPhase {
    let lead = lead_actor(state);
    let (steps, next_after) = lead_move_cadence(state, after);
    SoloPhase::Move {
        actor: lead,
        steps_remaining: steps,
        kind: MoveKind::Normal,
        after: next_after,
        start_coord: get_actor_explorer(state, lead).pos.coord,
        hit_hazard_this_move: false,
        entered_other_hex_this_move: false,
    }
}

fn end_turn(state: &mut SoloState) {
    if matches!(state.phase, SoloPhase::GameOver { .. }) {
        return;
    }
    if state.telemetry.made_progress_this_turn {
        state.telemetry.no_progress_streak = 0;
    } else {
        state.telemetry.no_progress_streak += 1;
        state.telemetry.max_no_progress_streak = state
            .telemetry
            .max_no_progress_streak
            .max(state.telemetry.no_progress_streak);
    }

    // Track end-of-turn Erosion (`RemoveGoalMatching` / `RemoveAnyUninhabited`).
    apply_end_of_turn_erosion(state);
    if matches!(state.phase, SoloPhase::GameOver { .. }) {
        return;
    }

    // Run archetype end-of-turn hooks (Hunter, Tether/Sync, Theft/Collapse, Rival steal/refill).
    if apply_end_of_turn_archetype(state) {
        return;
    }

    finish_turn_rollover(state);
}

fn finish_turn_rollover(state: &mut SoloState) {
    if matches!(state.phase, SoloPhase::GameOver { .. }) {
        return;
    }

    // Check SeparateClock tick.
    if check_clock_expiration(state) {
        return;
    }

    // Refill hand back to 3 cards.
    while state.hand.len() < 3 {
        let Some(c) = draw_top(state) else {
            // DeckAsClock empties -> immediate loss (except legacy off-board UsurpersWake without win_race_target)!
            state.phase = SoloPhase::GameOver {
                outcome: on_deck_or_clock_empty(state, false),
            };
            return;
        };
        state.hand.push(c);
    }

    // Advance turn counters (keep telemetry.turns == state.turn!).
    if state.turn >= 60 {
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Defeat(SoloDefeatReason::StepBudgetExceeded),
        };
        return;
    }
    state.turn += 1;
    state.telemetry.turns = state.turn;
    state.turn_played_card = false;
    state.turn_moved = false;
    state.turn_chain_powers_mask = 0;
    state.turn_loud = false;
    state.turn_score_gained = 0;
    state.turn_scored_coords.clear();
    state.last_placed_coord = None;
    state.sanctuary_active_turn = None;
    state.telemetry.made_progress_this_turn = false;

    // Ensure explorer (and Twin B in The Other You) are valid in case an edge case removed a card beneath them.
    let playmat = state.config.common.board.playmat_spec();
    if !is_valid_tile_pos(&state.board, &state.cards, state.explorer.pos)
        && let Some(e) = best_connected_explorer_on(
            &state.board,
            &state.cards,
            state.explorer.pos.coord,
            playmat,
        )
    {
        state.explorer = e;
    }
    validate_pawns_after_rollover(state, playmat);

    if let Some(phase) = start_turn_phase(state) {
        state.phase = phase;
        return;
    }

    state.phase = match state.config.common.turn_order {
        SoloTurnOrderMode::PlayThenMove => SoloPhase::PlayCard {
            is_greed_bonus: false,
            greed_depth: 0,
        },
        SoloTurnOrderMode::MoveThenPlay => begin_primary_move_phase(state, AfterSoloMove::PlayCard),
        SoloTurnOrderMode::ChoicePerTurn => SoloPhase::ChooseTurnOrder,
    };
}
