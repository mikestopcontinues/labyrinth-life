use super::placement::{has_any_placement_for_hand, is_maze_sealed_deadlock};
use super::powers::finish_after_power;
use super::turn_flow::{finish_advance_turn, finish_or_trim_hand};
use super::{
    is_command_penalty_shielded, is_player_warded, move_scorer_id, shares_power_with_goal,
};
use crate::graph::{HexFootprint, StepOutcome, step_explorer};
use crate::types::{
    ActiveMoveContext, AfterMove, ExhaustionResume, ExplorerState, FreshHexMode, GameOverReason,
    GamePhase, GameState, HazardMoveMode, HexCoord, OverdriveMode, PlayerId, PlayerState,
    STEPS_PER_MOVE,
};

pub(super) fn adjust_score(
    player: &mut PlayerState,
    delta: i16,
    turn: u32,
    allow_negative: bool,
) -> i16 {
    let raw = player.score.saturating_add(delta);
    let next = if allow_negative { raw } else { raw.max(0) };
    let applied = next.saturating_sub(player.score);
    player.score = next;
    if applied != 0 {
        player.last_score_change_turn = turn;
    }
    applied
}

/// Applies a raw score delta to `scorer_id` with Ward / Command-PositionalOnly negative-delta
/// shielding, turn telemetry accounting, and (when `count_move_gain` is true) positive-gain
/// telemetry + Chapter milestone pivot marking.
pub(super) fn apply_shielded_score_delta(
    state: &mut GameState,
    scorer_id: PlayerId,
    target_player_id: PlayerId,
    raw_delta: i16,
    count_move_gain: bool,
) -> i16 {
    let delta = if (is_player_warded(state, scorer_id)
        || is_command_penalty_shielded(state, target_player_id))
        && raw_delta < 0
    {
        0
    } else {
        raw_delta
    };
    if scorer_id == state.active_player_index {
        state.turn_raw_score_delta = state.turn_raw_score_delta.saturating_add(delta);
        if count_move_gain && delta > 0 {
            state.turn_scored_positive = true;
            state.telemetry.self_move_gain_pts = state
                .telemetry
                .self_move_gain_pts
                .saturating_add(u32::from(delta.unsigned_abs()));
        }
    } else if delta < 0 {
        state.telemetry.command_damage_pts = state
            .telemetry
            .command_damage_pts
            .saturating_add(u32::from(delta.unsigned_abs()));
    }
    let allow_neg = state.ruleset.allow_negative_scores;
    let turn = state.turn;
    adjust_score(
        &mut state.players[scorer_id as usize],
        delta,
        turn,
        allow_neg,
    );
    if count_move_gain && delta > 0 {
        super::chapters::mark_pending_chapter_pivot(state, scorer_id);
    }
    delta
}

/// Scores entering `coord` for `scorer_id` (matching Goal powers against `FreshHex` rules, else
/// `mismatch_points`) and applies the shielded delta with move-gain telemetry and chapter pivots.
pub(super) fn score_entered_card(
    state: &mut GameState,
    scorer_id: PlayerId,
    target_player_id: PlayerId,
    coord: HexCoord,
) {
    let Some(placed) = state.board.get(&coord) else {
        return;
    };
    let entered_card_id = placed.card_id;
    let matches =
        shares_power_with_goal(state, &state.players[scorer_id as usize], entered_card_id);
    let raw_delta = if matches {
        if state.ruleset.fresh_hex_mode == FreshHexMode::Off {
            state.effective_match_points()
        } else if state.turn_scored_coords.contains(&(scorer_id, coord)) {
            state.telemetry.same_turn_rescore_blocked += 1;
            0
        } else {
            state.turn_scored_coords.push((scorer_id, coord));
            state.effective_match_points()
        }
    } else {
        state.ruleset.mismatch_points
    };
    apply_shielded_score_delta(state, scorer_id, target_player_id, raw_delta, true);
}

pub(super) fn record_completed_turn_telemetry(state: &mut GameState) {
    let active_idx = state.active_player_index as usize;
    state.telemetry.total_player_turns += 1;
    if state.players[active_idx].score < state.turn_start_score {
        state.telemetry.endowment_loss_turns += 1;
    }
    if state.turn_raw_score_delta < 0 {
        state.telemetry.unclamped_punished_turns += 1;
    }
    if state.turn_scored_positive {
        state.telemetry.scoring_turns += 1;
    }
}

pub(super) fn end_in_draw(state: &mut GameState, reason: GameOverReason) {
    if reason == GameOverReason::DeadlockTie {
        state.telemetry.deadlock_tie = true;
    }
    state.phase = GamePhase::GameOver {
        winner_ids: Vec::new(),
        reason,
    };
}

pub(super) fn check_overdrive_victory(state: &mut GameState) -> bool {
    if state.ruleset.overdrive_mode != OverdriveMode::LowerTargetByTwo
        || !state.is_overdrive_active()
        || matches!(state.phase, GamePhase::GameOver { .. })
    {
        return false;
    }
    let target = state.effective_target_points();
    let active = state.active_player_index;
    let mut best: Option<(i16, bool, PlayerId)> = None;
    for p in &state.players {
        let score = super::twin::effective_team_score(state, p.id);
        if score < target || (p.id != active && !state.ruleset.command_can_win_on_other_turn) {
            continue;
        }
        let cand = (score, p.id == active, p.id);
        let better = best.is_none_or(|(bs, ba, bid)| {
            cand.0 > bs || (cand.0 == bs && ((cand.1 && !ba) || (cand.1 == ba && cand.2 < bid)))
        });
        if better {
            best = Some(cand);
        }
    }
    best.is_some_and(|(_, _, winner)| check_victory_after_score(state, winner))
}

fn check_victory_inner(
    state: &mut GameState,
    player_id: PlayerId,
    record_turn_telemetry: bool,
) -> bool {
    if super::twin::effective_team_score(state, player_id) < state.effective_target_points() {
        return false;
    }
    if player_id != state.active_player_index && !state.ruleset.command_can_win_on_other_turn {
        return false;
    }
    if state.ruleset.last_lap_finale {
        state.final_round_triggered = true;
        return false;
    }
    if record_turn_telemetry {
        record_completed_turn_telemetry(state);
    }
    state.phase = GamePhase::GameOver {
        winner_ids: super::twin::winning_seats_for_seat(state, player_id),
        reason: GameOverReason::TargetReached,
    };
    true
}

pub(super) fn check_victory_after_score(state: &mut GameState, player_id: PlayerId) -> bool {
    check_victory_inner(state, player_id, true)
}

pub(super) fn check_victory_at_turn_start(state: &mut GameState) -> bool {
    check_victory_inner(state, state.active_player_index, false)
}

pub(super) fn start_move_for_active(state: &mut GameState, after_move: AfterMove) {
    let steps = STEPS_PER_MOVE.saturating_add(state.bonus_move_steps);
    state.bonus_move_steps = 0;
    start_move_for_active_steps(state, steps, after_move);
}

pub(super) fn start_move_for_active_steps(state: &mut GameState, steps: u8, after_move: AfterMove) {
    let active = state.active_player_index;
    state.telemetry.total_move_turns += 1;
    let mut init_scored = HexFootprint::new();
    if state.ruleset.fresh_hex_mode != FreshHexMode::Off {
        for &(pid, c) in &state.turn_scored_coords {
            if pid == active {
                init_scored.record(c);
            }
        }
    }
    let best_safe = state.players[active as usize]
        .explorer
        .and_then(|ex| best_safe_full_path_delta(state, active, ex, steps, init_scored));
    state.move_start_had_safe_path = best_safe.is_some();
    state.move_start_had_safe_neg_path = state.ruleset.dead_end_penalty == 0
        && state.ruleset.mismatch_points < 0
        && (state.players[active as usize].score > 0 || state.ruleset.allow_negative_scores)
        && best_safe.is_some_and(|d| d < 0);
    state.phase = GamePhase::Move(ActiveMoveContext {
        target_player_id: active,
        controller_player_id: active,
        steps_remaining: steps,
        after_move,
    });
}

pub(super) fn finish_move_phase(state: &mut GameState, mv: ActiveMoveContext) {
    state.move_start_had_safe_path = false;
    state.move_start_had_safe_neg_path = false;
    if state.paused_move.is_none()
        && !matches!(mv.after_move, AfterMove::FinishPower { .. })
        && mv.controller_player_id == mv.target_player_id
        && let Some(greed_depth) = state.deferred_greed_depth.take()
    {
        state.turn_moved = true;
        // Player already drew 1 refill card when pausing mid-stride; draw the 1 Greed bonus card now.
        super::market::enter_draft_market_or_draw(
            state,
            ExhaustionResume::GreedBonus { greed_depth },
        );
        return;
    }
    match mv.after_move {
        AfterMove::PlayCard => {
            state.turn_moved = true;
            if state.turn_played_card {
                finish_or_trim_hand(state, ExhaustionResume::EndTurn);
                return;
            }
            let active_idx = state.active_player_index as usize;
            if state.players[active_idx].hand.is_empty() {
                super::market::enter_draft_market_or_draw(state, ExhaustionResume::EndTurn);
                return;
            }
            let hand = state.players[active_idx].hand.clone();
            if !has_any_placement_for_hand(state, &hand) {
                if is_maze_sealed_deadlock(state) {
                    end_in_draw(state, GameOverReason::DeadlockTie);
                    return;
                }
                super::market::enter_draft_market_or_draw(state, ExhaustionResume::EndTurn);
                return;
            }
            state.phase = GamePhase::PlayCard {
                is_greed_bonus: false,
                greed_depth: 0,
            };
        }
        AfterMove::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
        } => {
            state.turn_moved = true;
            super::phase_handlers::enter_choose_power_or_skip(
                state,
                played_card_id,
                is_greed_bonus,
                greed_depth,
            );
        }
        AfterMove::FinishPower { is_greed_bonus } => finish_after_power(state, is_greed_bonus),
        AfterMove::EndTurn => {
            state.turn_moved = true;
            finish_or_trim_hand(state, ExhaustionResume::EndTurn);
        }
        AfterMove::ChapterPivotEndTurn => finish_advance_turn(state),
    }
}

pub(super) fn finish_hazard_step(state: &mut GameState, mv: ActiveMoveContext, is_void: bool) {
    let should_ricochet = match state.ruleset.hazard_move_mode {
        HazardMoveMode::StopOnHazard => false,
        HazardMoveMode::Ricochet => true,
        HazardMoveMode::RicochetWallsStopVoid => !is_void,
    };
    if should_ricochet && mv.steps_remaining > 1 {
        state.phase = GamePhase::Move(ActiveMoveContext {
            steps_remaining: mv.steps_remaining - 1,
            ..mv
        });
    } else {
        finish_move_phase(state, mv);
    }
}

pub(super) fn finish_valid_step(
    state: &mut GameState,
    mv: ActiveMoveContext,
    next: ExplorerState,
    entered_coord: Option<HexCoord>,
) {
    let m_idx = mv.target_player_id as usize;
    state.players[m_idx].explorer = Some(next);

    let scorer_id = move_scorer_id(state, mv);
    if let Some(coord) = entered_coord {
        score_entered_card(state, scorer_id, mv.target_player_id, coord);
    }

    if check_victory_after_score(state, scorer_id) {
        return;
    }

    if mv.steps_remaining > 1 {
        state.phase = GamePhase::Move(ActiveMoveContext {
            steps_remaining: mv.steps_remaining - 1,
            ..mv
        });
    } else {
        finish_move_phase(state, mv);
    }
}

fn best_safe_full_path_delta(
    state: &GameState,
    player_id: PlayerId,
    explorer: ExplorerState,
    steps: u8,
    scored: HexFootprint,
) -> Option<i16> {
    if steps == 0 {
        return Some(0);
    }
    let player = &state.players[player_id as usize];
    let playmat = state.ruleset.effective_playmat_spec();
    let fresh_hex = state.ruleset.fresh_hex_mode != FreshHexMode::Off;
    let step_gain = |entered: Option<HexCoord>, next_scored: &mut HexFootprint| -> i16 {
        entered.map_or(0, |c| {
            let Some(placed) = state.board.get(&c) else {
                return 0;
            };
            if shares_power_with_goal(state, player, placed.card_id) {
                if fresh_hex && next_scored.contains(c) {
                    0
                } else {
                    if fresh_hex {
                        next_scored.record(c);
                    }
                    state.effective_match_points()
                }
            } else {
                state.ruleset.mismatch_points
            }
        })
    };
    match step_explorer(&state.board, &state.cards, explorer, playmat) {
        StepOutcome::DeadEnd | StepOutcome::Void => None,
        StepOutcome::Move {
            next,
            entered_coord,
        } => {
            let mut next_scored = scored;
            let gain = step_gain(entered_coord, &mut next_scored);
            best_safe_full_path_delta(state, player_id, next, steps - 1, next_scored)
                .map(|rem| gain.saturating_add(rem))
        }
        StepOutcome::Choice { options } => {
            let mut best: Option<i16> = None;
            for opt in options {
                let mut next_scored = scored;
                let gain = step_gain(opt.entered_coord, &mut next_scored);
                if let Some(rem) =
                    best_safe_full_path_delta(state, player_id, opt.next, steps - 1, next_scored)
                {
                    let tot = gain.saturating_add(rem);
                    best = Some(best.map_or(tot, |b| b.max(tot)));
                }
            }
            best
        }
    }
}
