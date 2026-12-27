use super::actions::{has_any_placement_for_hand, is_maze_sealed_deadlock};
use super::powers::{enter_greed_play, finish_after_power, finish_after_power_no_draw};
use super::{
    get_exhaustion_decider_id, get_leader_ids, get_uninhabited_coords, is_command_penalty_shielded,
    is_player_warded, shares_power_with_goal,
};
use crate::graph::{step_explorer, HexFootprint, StepOutcome};
use crate::types::{
    ActiveMoveContext, AfterMove, DeckExhaustionMode, ExhaustionResume, ExplorerState,
    FreshHexMode, GameOverReason, GamePhase, GameState, HazardMoveMode, HexCoord, LuckMode,
    PlayerId, PlayerState, TurnOrderMode, VoidOnEmptyDeck,
};
use labyrinth_deck::shuffle_with_rng;

pub(super) fn adjust_score(player: &mut PlayerState, delta: i16, turn: u32, allow_negative: bool) -> i16 {
    let raw = player.score + delta;
    let next = if allow_negative { raw } else { raw.max(0) };
    let applied = next - player.score;
    player.score = next;
    if applied != 0 {
        player.last_score_change_turn = turn;
    }
    applied
}


pub(super) fn can_invoke_armageddon(state: &GameState) -> bool {
    !get_uninhabited_coords(state).is_empty() || !state.discard_pile.is_empty()
}

pub(super) fn reshuffle_discard_if_needed(state: &mut GameState) {
    let allows = matches!(
        state.ruleset.deck_exhaustion_mode,
        DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::ReshuffleThenSuddenDeath
    );
    if state.sudden_death || !allows || !state.draw_pile.is_empty() || state.discard_pile.is_empty() {
        return;
    }
    let (shuffled, next_rng) = shuffle_with_rng(&state.discard_pile, state.rng_state);
    state.rng_state = next_rng;
    state.draw_pile = shuffled;
    state.discard_pile.clear();
    state.telemetry.reshuffles += 1;
}

pub(super) fn ensure_draw_pile_for_luck(state: &mut GameState) {
    let needed = match state.ruleset.luck_mode {
        LuckMode::DiscardAndDraw | LuckMode::Sanctuary => return,
        LuckMode::TopDeckPower => 1,
        LuckMode::Draw2Keep3 => 2,
        LuckMode::Draw3Keep3 => 3,
    };
    if state.sudden_death || state.draw_pile.len() >= needed || state.discard_pile.is_empty() {
        return;
    }
    let allows = matches!(
        state.ruleset.deck_exhaustion_mode,
        DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::ReshuffleThenSuddenDeath
    );
    if !allows {
        return;
    }
    let (shuffled, next_rng) = shuffle_with_rng(&state.discard_pile, state.rng_state);
    state.rng_state = next_rng;
    state.draw_pile.extend(shuffled);
    state.discard_pile.clear();
    state.telemetry.reshuffles += 1;
}

pub(super) fn finish_hazard_step(state: &mut GameState, mv: ActiveMoveContext, is_void: bool) {
    state.rat_race_ready_coord = None;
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

pub(super) fn end_in_draw(state: &mut GameState, reason: GameOverReason) {
    if reason == GameOverReason::DeadlockTie {
        state.telemetry.deadlock_tie = true;
    }
    state.phase = GamePhase::GameOver {
        winner_ids: Vec::new(),
        reason,
    };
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
    match step_explorer(&state.board, &state.cards, explorer, playmat) {
        StepOutcome::DeadEnd | StepOutcome::Void => None,
        StepOutcome::Move {
            next,
            entered_coord,
        } => {
            let mut next_scored = scored;
            let gain = entered_coord.map_or(0, |c| {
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
            });
            best_safe_full_path_delta(state, player_id, next, steps - 1, next_scored)
                .map(|rem| gain + rem)
        }
        StepOutcome::Choice { options } => {
            let mut best: Option<i16> = None;
            for opt in options {
                let mut next_scored = scored;
                let gain = opt.entered_coord.map_or(0, |c| {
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
                });
                if let Some(rem) =
                    best_safe_full_path_delta(state, player_id, opt.next, steps - 1, next_scored)
                {
                    let tot = gain + rem;
                    best = Some(best.map_or(tot, |b| b.max(tot)));
                }
            }
            best
        }
    }
}

pub(super) fn start_move_for_active(state: &mut GameState, after_move: AfterMove) {
    let steps = crate::types::STEPS_PER_MOVE.saturating_add(state.bonus_move_steps);
    state.bonus_move_steps = 0;
    start_move_for_active_steps(state, steps, after_move);
}

pub(super) fn start_move_for_active_steps(
    state: &mut GameState,
    steps: u8,
    after_move: AfterMove,
) {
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

pub(super) fn start_active_turn(state: &mut GameState) {
    state.turn_moved = false;
    state.turn_played_card = false;
    state.turn_used_avatar = false;
    state.pending_hand_trim = false;
    state.bonus_move_steps = 0;
    state.move_start_had_safe_path = false;
    state.move_start_had_safe_neg_path = false;
    state.turn_used_rat_race = false;
    state.rat_race_ready_coord = None;
    state.side_hustle_followup = None;
    state.paused_move = None;
    state.deferred_greed_depth = None;
    state.turn_scored_coords.clear();
    if state.ruleset.fresh_hex_mode == FreshHexMode::ExcludeTurnStart {
        for p in &state.players {
            if let Some(ex) = p.explorer {
                state.turn_scored_coords.push((p.id, ex.pos.coord));
            }
        }
    }

    let active_idx = state.active_player_index as usize;
    state.turn_start_score = state.players[active_idx].score;
    state.turn_raw_score_delta = 0;
    state.turn_scored_positive = false;
    for &cid in &state.players[active_idx].hand {
        let p = state.card(cid).powers;
        state.telemetry.hand_turns_held[p[0].index()] += 1;
        state.telemetry.hand_turns_held[p[1].index()] += 1;
    }

    if state.ruleset.mid_stride_play {
        start_move_for_active(state, AfterMove::PlayCard);
        return;
    }

    match state.ruleset.turn_order_mode {
        TurnOrderMode::MoveThenPlay => {
            start_move_for_active(state, AfterMove::PlayCard);
        }
        TurnOrderMode::PlayThenMove => {
            let hand = state.players[active_idx].hand.clone();
            if !hand.is_empty() && has_any_placement_for_hand(state, &hand) {
                state.phase = GamePhase::PlayCard {
                    is_greed_bonus: false,
                    greed_depth: 0,
                };
            } else if !hand.is_empty() && is_maze_sealed_deadlock(state) {
                end_in_draw(state, GameOverReason::DeadlockTie);
            } else {
                start_move_for_active(state, AfterMove::EndTurn);
            }
        }
        TurnOrderMode::ChoicePerTurn => {
            let hand = state.players[active_idx].hand.clone();
            if !hand.is_empty() && has_any_placement_for_hand(state, &hand) {
                state.phase = GamePhase::ChooseTurnOrder;
            } else if !hand.is_empty() && is_maze_sealed_deadlock(state) {
                end_in_draw(state, GameOverReason::DeadlockTie);
            } else {
                start_move_for_active(state, AfterMove::EndTurn);
            }
        }
    }
}

pub(super) fn advance_turn(state: &mut GameState) {
    let prev_idx = state.active_player_index as usize;
    state.telemetry.total_player_turns += 1;
    if state.players[prev_idx].score < state.turn_start_score {
        state.telemetry.endowment_loss_turns += 1;
    }
    if state.turn_raw_score_delta < 0 {
        state.telemetry.unclamped_punished_turns += 1;
    }
    if state.turn_scored_positive {
        state.telemetry.scoring_turns += 1;
    }

    // Wave-A Chapters of Life: milestone Goal pivot at end of turn (`6, 12, 18, ... < target`)
    let step = i16::from(state.ruleset.milestone_goal_step);
    let target_pts = state.effective_target_points();
    if step > 0 && !state.final_round_triggered && state.players[prev_idx].score < target_pts {
        let next_threshold = (i16::from(state.players[prev_idx].chapters_completed) + 1) * step;
        if state.players[prev_idx].score >= next_threshold && next_threshold < target_pts {
            let reached = (state.players[prev_idx].score / step).max(1) as u8;
            state.players[prev_idx].chapters_completed =
                state.players[prev_idx].chapters_completed.max(reached);
            if state.draw_pile.len() < 2
                && !state.sudden_death
                && !state.discard_pile.is_empty()
                && matches!(
                    state.ruleset.deck_exhaustion_mode,
                    DeckExhaustionMode::ReshuffleDiscard
                        | DeckExhaustionMode::ReshuffleThenSuddenDeath
                )
            {
                let (shuffled, next_rng) = shuffle_with_rng(&state.discard_pile, state.rng_state);
                state.rng_state = next_rng;
                state.draw_pile.extend(shuffled);
                state.discard_pile.clear();
                state.telemetry.reshuffles += 1;
            }
            if state.draw_pile.len() >= 2 {
                state.telemetry.chapter_pivots += 1;
                let c1 = state.draw_pile.remove(0);
                let c2 = state.draw_pile.remove(0);
                state.phase = GamePhase::SelectSwappedGoal {
                    player_id: prev_idx as PlayerId,
                    source: crate::types::GoalSwapSource::Drawn(vec![c1, c2]),
                    mv: ActiveMoveContext {
                        target_player_id: prev_idx as PlayerId,
                        controller_player_id: prev_idx as PlayerId,
                        steps_remaining: 0,
                        after_move: AfterMove::ChapterPivotEndTurn,
                    },
                };
                return;
            } else if let Some(c1) = state.draw_pile.first().copied() {
                state.telemetry.chapter_pivots += 1;
                state.draw_pile.remove(0);
                if let Some(old) = state.players[prev_idx].goal_card_id {
                    state.discard_pile.push(old);
                }
                state.players[prev_idx].goal_card_id = Some(c1);
            }
        }
    }

    finish_advance_turn(state);
}

pub(super) fn finish_advance_turn(state: &mut GameState) {
    let next_idx = ((state.active_player_index as usize + 1) % state.players.len()) as PlayerId;
    // Wave-A Last Lap: equal-turns final round takes precedence over exhaustion checks when Seat 0
    // would act next; highest score wins, ties broken in favor of earliest seat (first to reach it)!
    if state.ruleset.last_lap_finale && state.final_round_triggered && next_idx == 0 {
        let winners = get_leader_ids(state);
        let winner = winners.into_iter().min().unwrap_or(0);
        state.phase = GamePhase::GameOver {
            winner_ids: vec![winner],
            reason: GameOverReason::TargetReached,
        };
        return;
    }

    if state.ruleset.deck_exhaustion_mode == DeckExhaustionMode::ReshuffleDiscard
        && state.draw_pile.is_empty()
        && state.discard_pile.is_empty()
        && state.players.iter().all(|p| p.hand.is_empty())
    {
        end_in_draw(state, GameOverReason::DrawExhausted);
        return;
    }

    if state.ruleset.deck_exhaustion_mode == DeckExhaustionMode::NoReshuffleDraw
        && state.draw_pile.is_empty()
        && state
            .players
            .iter()
            .all(|p| p.hand.is_empty() || !has_any_placement_for_hand(state, &p.hand))
    {
        end_in_draw(state, GameOverReason::DrawExhausted);
        return;
    }

    if state.sudden_death
        && state
            .players
            .iter()
            .all(|p| p.hand.is_empty() || !has_any_placement_for_hand(state, &p.hand))
    {
        let mut winners = get_leader_ids(state);
        if state.ruleset.last_lap_finale && winners.len() > 1 {
            winners = vec![winners.into_iter().min().unwrap_or(0)];
        }
        state.phase = GamePhase::GameOver {
            winner_ids: winners,
            reason: GameOverReason::SuddenDeathEnded,
        };
        return;
    }

    state.active_player_index = next_idx;
    state.turn += 1;
    start_active_turn(state);
}

pub(super) fn invoke_armageddon(state: &mut GameState, resume: ExhaustionResume) {
    let uninhabited = get_uninhabited_coords(state);
    let mut reclaimed = std::mem::take(&mut state.discard_pile);
    for coord in uninhabited {
        if let Some(placed) = state.board.remove(&coord) {
            reclaimed.push(placed.card_id);
            if let Some(under) = placed.under_stack {
                reclaimed.extend(*under);
            }
        }
    }
    let (shuffled, next_rng) = shuffle_with_rng(&reclaimed, state.rng_state);
    state.rng_state = next_rng;
    state.draw_pile = shuffled;
    state.telemetry.armageddons += 1;
    resume_after_exhaustion(state, resume);
}

pub(super) fn invoke_sudden_death(state: &mut GameState, resume: ExhaustionResume) {
    state.sudden_death = true;
    state.telemetry.sudden_death_triggered = true;
    resume_after_exhaustion(state, resume);
}

pub(super) fn resolve_void_on_empty_deck(state: &mut GameState, player_id: PlayerId, mv: ActiveMoveContext) {
    let p_idx = player_id as usize;
    match state.ruleset.void_on_empty_deck {
        VoidOnEmptyDeck::KeepGoal => {
            finish_hazard_step(state, mv, true);
        }
        VoidOnEmptyDeck::DrawDiscard if !state.discard_pile.is_empty() => {
            let (mut shuffled, next_rng) = shuffle_with_rng(&state.discard_pile, state.rng_state);
            state.rng_state = next_rng;
            let new_goal = shuffled.remove(0);
            if let Some(old) = state.players[p_idx].goal_card_id {
                shuffled.push(old);
            }
            state.discard_pile = shuffled;
            state.players[p_idx].goal_card_id = Some(new_goal);
            finish_hazard_step(state, mv, true);
        }
        VoidOnEmptyDeck::DrawDiscard | VoidOnEmptyDeck::NoGoal => {
            if let Some(old) = state.players[p_idx].goal_card_id.take() {
                state.discard_pile.push(old);
            }
            finish_hazard_step(state, mv, true);
        }
    }
}

pub(super) fn resume_after_exhaustion(state: &mut GameState, resume: ExhaustionResume) {
    match resume {
        ExhaustionResume::VoidGoal { player_id, mv } => {
            if state.draw_pile.is_empty() {
                resolve_void_on_empty_deck(state, player_id, mv);
            } else {
                super::perform_void_goal_swap(state, mv);
            }
        }
        ExhaustionResume::EndTurn
        | ExhaustionResume::AfterPlayMove
        | ExhaustionResume::GreedBonus { .. }
        | ExhaustionResume::LuckDraw { .. }
        | ExhaustionResume::PhilosophyDraw { .. } => draw_card_for_active_or_exhaust(state, resume),
    }
}

pub(super) fn complete_post_draw_resume(state: &mut GameState, resume: ExhaustionResume) {
    // Wave-A Side Hustles: if the single configured side-hustle power stashed the card's other
    // power, offer it now (with `is_greed_bonus: true` so it never double-draws!) if it is live!
    if !matches!(resume, ExhaustionResume::GreedBonus { .. })
        && state.deferred_greed_depth.is_none()
        && let Some((cid, other_power, first_bit)) = state.side_hustle_followup.take()
        && !state.ruleset.is_power_disabled(other_power)
    {
        let src = crate::types::PowerSourceKey::Played(cid);
        let sh_greed_depth = if first_bit == crate::types::Power::Greed.bit() {
            state.ruleset.greed_chain_limit.unwrap_or(1).max(1)
        } else {
            0
        };
        let child = crate::types::PendingPowerContext {
            power: other_power,
            source_key: crate::types::PowerSourceKey::Luck(cid),
            chain_sources: vec![src, crate::types::PowerSourceKey::Luck(cid)],
            chain_powers_mask: first_bit | other_power.bit(),
            greed_depth: sh_greed_depth,
        };
        if super::actions::power_is_live(state, &child) {
            state.telemetry.side_hustle_triggers += 1;
            state.phase = GamePhase::ChoosePower {
                played_card_id: cid,
                is_greed_bonus: true,
                greed_depth: sh_greed_depth,
                luck_chain: Some(Box::new(crate::types::LuckChainState {
                    chain_sources: vec![src],
                    chain_powers_mask: first_bit,
                })),
            };
            return;
        }
    }

    match resume {
        ExhaustionResume::AfterPlayMove => {
            if let Some(mut pmv) = state.paused_move.take() {
                pmv.steps_remaining = pmv.steps_remaining.saturating_add(state.bonus_move_steps);
                state.bonus_move_steps = 0;
                pmv.after_move = AfterMove::EndTurn;
                state.phase = GamePhase::Move(pmv);
            } else {
                start_move_for_active(state, AfterMove::EndTurn);
            }
        }
        ExhaustionResume::GreedBonus { greed_depth } => enter_greed_play(state, greed_depth),
        ExhaustionResume::EndTurn
        | ExhaustionResume::VoidGoal { .. }
        | ExhaustionResume::LuckDraw { .. }
        | ExhaustionResume::PhilosophyDraw { .. } => advance_turn(state),
    }
}

pub(super) fn finish_or_trim_hand(state: &mut GameState, resume: ExhaustionResume) {
    let enforce_cap = state.pending_hand_trim
        || matches!(
            resume,
            ExhaustionResume::EndTurn | ExhaustionResume::AfterPlayMove
        );
    if enforce_cap {
        state.pending_hand_trim = false;
        let active_idx = state.active_player_index as usize;
        let max_hand = 3u8;
        if state.players[active_idx].hand.len() > max_hand as usize {
            state.phase = GamePhase::TrimHand { max_hand, resume };
            return;
        }
    }
    complete_post_draw_resume(state, resume);
}

pub(super) fn draw_card_for_active_or_exhaust(state: &mut GameState, resume: ExhaustionResume) {
    reshuffle_discard_if_needed(state);

    if state.draw_pile.is_empty() {
        let mode = state.ruleset.deck_exhaustion_mode;
        let skip = state.sudden_death
            || matches!(
                mode,
                DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::NoReshuffleDraw
            );

        if skip {
            match resume {
                ExhaustionResume::EndTurn
                | ExhaustionResume::AfterPlayMove
                | ExhaustionResume::GreedBonus { .. } => finish_or_trim_hand(state, resume),
                ExhaustionResume::PhilosophyDraw { is_greed_bonus } => {
                    finish_after_power(state, is_greed_bonus);
                }
                ExhaustionResume::LuckDraw { .. } => {
                    finish_after_power_no_draw(state);
                }
                ExhaustionResume::VoidGoal { .. } => advance_turn(state),
            }
            return;
        }

        let decider = get_exhaustion_decider_id(state);
        match mode {
            DeckExhaustionMode::SuddenDeathOnly | DeckExhaustionMode::ReshuffleThenSuddenDeath => {
                invoke_sudden_death(state, resume);
            }
            DeckExhaustionMode::ArmageddonOnly => {
                if can_invoke_armageddon(state) {
                    invoke_armageddon(state, resume);
                } else {
                    invoke_sudden_death(state, resume);
                }
            }
            DeckExhaustionMode::SuddenDeathOrArmageddon => {
                state.phase = GamePhase::DrawExhausted {
                    decider_player_id: decider,
                    resume,
                };
            }
            DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::NoReshuffleDraw => {
                finish_or_trim_hand(state, ExhaustionResume::EndTurn);
            }
        }
        return;
    }

    let drawn = state.draw_pile.remove(0);
    state.players[state.active_player_index as usize]
        .hand
        .push(drawn);

    match resume {
        ExhaustionResume::EndTurn
        | ExhaustionResume::AfterPlayMove
        | ExhaustionResume::GreedBonus { .. } => finish_or_trim_hand(state, resume),
        ExhaustionResume::PhilosophyDraw { is_greed_bonus } => {
            finish_after_power(state, is_greed_bonus);
        }
        ExhaustionResume::LuckDraw {
            remaining,
            is_greed_bonus,
        } => {
            if remaining > 1 {
                draw_card_for_active_or_exhaust(
                    state,
                    ExhaustionResume::LuckDraw {
                        remaining: remaining - 1,
                        is_greed_bonus,
                    },
                );
            } else {
                finish_after_power_no_draw(state);
            }
        }
        ExhaustionResume::VoidGoal { .. } => advance_turn(state),
    }
}

pub(super) fn finish_move_phase(state: &mut GameState, mv: ActiveMoveContext) {
    state.move_start_had_safe_path = false;
    state.move_start_had_safe_neg_path = false;
    state.rat_race_ready_coord = None;
    if state.paused_move.is_none()
        && !matches!(mv.after_move, AfterMove::FinishPower { .. })
        && mv.controller_player_id == mv.target_player_id
        && let Some(greed_depth) = state.deferred_greed_depth.take()
    {
        state.turn_moved = true;
        // Player already drew 1 refill card when pausing mid-stride; draw the 1 Greed bonus card now.
        draw_card_for_active_or_exhaust(state, ExhaustionResume::GreedBonus { greed_depth });
        return;
    }
    match mv.after_move {
        AfterMove::PlayCard => {
            state.turn_moved = true;
            if state.turn_played_card {
                advance_turn(state);
                return;
            }
            let active_idx = state.active_player_index as usize;
            if state.players[active_idx].hand.is_empty() {
                draw_card_for_active_or_exhaust(state, ExhaustionResume::EndTurn);
                return;
            }
            let hand = state.players[active_idx].hand.clone();
            if !has_any_placement_for_hand(state, &hand) {
                if is_maze_sealed_deadlock(state) {
                    end_in_draw(state, GameOverReason::DeadlockTie);
                    return;
                }
                draw_card_for_active_or_exhaust(state, ExhaustionResume::EndTurn);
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
            state.phase = GamePhase::ChoosePower {
                played_card_id,
                is_greed_bonus,
                greed_depth,
                luck_chain: None,
            };
        }
        AfterMove::FinishPower { is_greed_bonus } => finish_after_power(state, is_greed_bonus),
        AfterMove::EndTurn => {
            state.turn_moved = true;
            advance_turn(state);
        }
        AfterMove::ChapterPivotEndTurn => finish_advance_turn(state),
    }
}

pub(super) fn check_victory_after_score(state: &mut GameState, player_id: PlayerId) -> bool {
    if state.players[player_id as usize].score < state.effective_target_points() {
        return false;
    }
    if player_id != state.active_player_index && !state.ruleset.command_can_win_on_other_turn {
        return false;
    }
    if state.ruleset.last_lap_finale {
        state.final_round_triggered = true;
        return false;
    }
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
    state.phase = GamePhase::GameOver {
        winner_ids: vec![player_id],
        reason: GameOverReason::TargetReached,
    };
    true
}


pub(super) fn finish_valid_step(
    state: &mut GameState,
    mv: ActiveMoveContext,
    next: ExplorerState,
    entered_coord: Option<HexCoord>,
) {
    let m_idx = mv.target_player_id as usize;
    state.players[m_idx].explorer = Some(next);
    state.rat_race_ready_coord = if state.ruleset.rat_race_junction
        && !state.turn_used_rat_race
        && mv.controller_player_id == mv.target_player_id
        && let Some(coord) = entered_coord
        && state.players.iter().any(|p| {
            p.id != mv.target_player_id
                && p.explorer.is_some_and(|ex| ex.pos.coord == coord)
        })
    {
        Some(coord)
    } else {
        None
    };

    if let Some(coord) = entered_coord
        && let Some(placed) = state.board.get(&coord)
    {
        let entered_card_id = placed.card_id;
        let scorer_id = super::move_scorer_id(state, mv);
        let s_idx = scorer_id as usize;
        let matches = shares_power_with_goal(state, &state.players[s_idx], entered_card_id);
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
        let delta = if (is_player_warded(state, scorer_id)
            || is_command_penalty_shielded(state, mv.target_player_id))
            && raw_delta < 0
        {
            0
        } else {
            raw_delta
        };
        let allow_neg = state.ruleset.allow_negative_scores;
        let turn = state.turn;
        if scorer_id == state.active_player_index {
            state.turn_raw_score_delta = state.turn_raw_score_delta.saturating_add(delta);
            if delta > 0 {
                state.turn_scored_positive = true;
                state.telemetry.self_move_gain_pts += delta as u32;
            }
        } else if delta < 0 {
            state.telemetry.command_damage_pts += (-delta) as u32;
        }
        adjust_score(&mut state.players[s_idx], delta, turn, allow_neg);
    }

    let scorer_id = super::move_scorer_id(state, mv);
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

