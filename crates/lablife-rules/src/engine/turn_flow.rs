use super::placement::{has_any_placement_for_hand, is_maze_sealed_deadlock};
use super::powers::{enter_greed_play, finish_after_power, finish_after_power_no_draw};
use super::scoring::{
    check_overdrive_victory, check_victory_at_turn_start, end_in_draw, finish_hazard_step,
    record_completed_turn_telemetry, start_move_for_active,
};
use super::{get_exhaustion_decider_id, get_leader_ids, get_uninhabited_coords};
use crate::types::{
    ActiveMoveContext, AfterMove, DeckExhaustionMode, ExhaustionResume, FreshHexMode,
    GameOverReason, GamePhase, GameState, GoalSwapMode, GoalSwapSource, LuckChainState, LuckMode,
    MarketMode, PendingPowerContext, PlayerId, Power, PowerSourceKey, TurnOrderMode, VoidBehavior,
    VoidOnEmptyDeck,
};
use lablife_core::{shuffle_with_rng, CardId};

#[inline]
pub(super) fn replace_player_goal(state: &mut GameState, player_idx: usize, new_goal: CardId) {
    if let Some(old) = state.players[player_idx].goal_card_id.replace(new_goal) {
        state.discard_pile.push(old);
    }
}

pub(super) fn can_invoke_armageddon(state: &GameState) -> bool {
    !get_uninhabited_coords(state).is_empty() || !state.discard_pile.is_empty()
}

#[must_use]
pub(super) fn reshuffle_discard_if_needed(state: &mut GameState) -> bool {
    let allows = matches!(
        state.ruleset.deck_exhaustion_mode,
        DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::ReshuffleThenSuddenDeath
    );
    if state.sudden_death || !allows || !state.draw_pile.is_empty() || state.discard_pile.is_empty()
    {
        return false;
    }
    let (shuffled, next_rng) = shuffle_with_rng(&state.discard_pile, state.rng_state);
    state.rng_state = next_rng;
    state.draw_pile = shuffled;
    state.discard_pile.clear();
    state.telemetry.reshuffles += 1;
    check_overdrive_victory(state)
}

#[must_use]
pub(super) fn ensure_draw_pile_for_luck(state: &mut GameState) -> bool {
    let needed = match state.ruleset.luck_mode {
        LuckMode::DiscardAndDraw | LuckMode::Sanctuary => return false,
        LuckMode::TopDeckPower => 1,
        LuckMode::Draw2Keep3 => 2,
        LuckMode::Draw3Keep3 => 3,
    };
    if state.sudden_death || state.draw_pile.len() >= needed || state.discard_pile.is_empty() {
        return false;
    }
    let allows = matches!(
        state.ruleset.deck_exhaustion_mode,
        DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::ReshuffleThenSuddenDeath
    );
    if !allows {
        return false;
    }
    let (shuffled, next_rng) = shuffle_with_rng(&state.discard_pile, state.rng_state);
    state.rng_state = next_rng;
    state.draw_pile.extend(shuffled);
    state.discard_pile.clear();
    state.telemetry.reshuffles += 1;
    check_overdrive_victory(state)
}

/// Dispatches Sudden Death, Armageddon, or `DrawExhausted` choice when `draw_pile` is empty.
/// Returns `true` if exhaustion was triggered, or `false` if already in Sudden Death or under a
/// non-exhaustion mode (`ReshuffleDiscard` / `NoReshuffleDraw`) so the caller runs its fallback.
pub(super) fn trigger_deck_exhaustion_or_fallback(
    state: &mut GameState,
    resume: ExhaustionResume,
) -> bool {
    if state.sudden_death {
        return false;
    }
    match state.ruleset.deck_exhaustion_mode {
        DeckExhaustionMode::SuddenDeathOnly | DeckExhaustionMode::ReshuffleThenSuddenDeath => {
            invoke_sudden_death(state, resume);
            true
        }
        DeckExhaustionMode::ArmageddonOnly => {
            if can_invoke_armageddon(state) {
                invoke_armageddon(state, resume);
            } else {
                invoke_sudden_death(state, resume);
            }
            true
        }
        DeckExhaustionMode::SuddenDeathOrArmageddon => {
            let decider = get_exhaustion_decider_id(state);
            state.phase = GamePhase::DrawExhausted {
                decider_player_id: decider,
                resume,
            };
            true
        }
        DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::NoReshuffleDraw => false,
    }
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

pub(super) fn resolve_void_on_empty_deck(
    state: &mut GameState,
    player_id: PlayerId,
    mv: ActiveMoveContext,
) {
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
                perform_void_goal_swap(state, mv);
            }
        }
        ExhaustionResume::EndTurn
        | ExhaustionResume::AfterPlayMove
        | ExhaustionResume::GreedFirstDraw { .. }
        | ExhaustionResume::GreedBonus { .. }
        | ExhaustionResume::LuckDraw { .. }
        | ExhaustionResume::PhilosophyDraw { .. } => draw_card_for_active_or_exhaust(state, resume),
    }
}

#[must_use]
pub(super) fn refill_crossroads_if_available(state: &mut GameState) -> bool {
    if state.ruleset.goal_swap_mode != GoalSwapMode::Crossroads3 {
        return false;
    }
    while state.crossroads_cards.len() < 3 {
        if reshuffle_discard_if_needed(state) {
            return true;
        }
        if state.draw_pile.is_empty() {
            break;
        }
        state.crossroads_cards.push(state.draw_pile.remove(0));
    }
    false
}

pub(super) fn perform_void_goal_swap(state: &mut GameState, mv: ActiveMoveContext) {
    let m_idx = mv.target_player_id as usize;
    let effective_gs = if state.ruleset.void_behavior == VoidBehavior::OptionalSwap {
        if state.ruleset.market_mode != MarketMode::BlindDeck
            && state.ruleset.goal_swap_mode == GoalSwapMode::Crossroads3
        {
            GoalSwapMode::Draw2Pick1
        } else {
            state.ruleset.goal_swap_mode
        }
    } else {
        GoalSwapMode::BlindTop
    };

    match effective_gs {
        GoalSwapMode::Crossroads3 => {
            if refill_crossroads_if_available(state) {
                return;
            }
            if state.crossroads_cards.len() >= 2 {
                state.phase = GamePhase::SelectSwappedGoal {
                    player_id: mv.target_player_id,
                    source: GoalSwapSource::Crossroads,
                    mv,
                };
                return;
            } else if state.crossroads_cards.len() == 1 {
                let new_goal = state.crossroads_cards.remove(0);
                replace_player_goal(state, m_idx, new_goal);
                if refill_crossroads_if_available(state) {
                    return;
                }
                finish_hazard_step(state, mv, true);
                return;
            }
        }
        GoalSwapMode::Draw2Pick1 => {
            if reshuffle_discard_if_needed(state) {
                return;
            }
            if !state.draw_pile.is_empty() {
                let first = state.draw_pile.remove(0);
                if reshuffle_discard_if_needed(state) {
                    state.draw_pile.insert(0, first);
                    return;
                }
                if state.draw_pile.is_empty() {
                    replace_player_goal(state, m_idx, first);
                    finish_hazard_step(state, mv, true);
                } else {
                    let second = state.draw_pile.remove(0);
                    state.phase = GamePhase::SelectSwappedGoal {
                        player_id: mv.target_player_id,
                        source: GoalSwapSource::Drawn(vec![first, second]),
                        mv,
                    };
                }
                return;
            }
        }
        GoalSwapMode::BlindTop => {
            if reshuffle_discard_if_needed(state) {
                return;
            }
            if !state.draw_pile.is_empty() {
                let new_goal = state.draw_pile.remove(0);
                replace_player_goal(state, m_idx, new_goal);
                finish_hazard_step(state, mv, true);
                return;
            }
        }
    }

    let void_resume = ExhaustionResume::VoidGoal {
        player_id: mv.target_player_id,
        mv,
    };
    if !trigger_deck_exhaustion_or_fallback(state, void_resume) {
        resolve_void_on_empty_deck(state, mv.target_player_id, mv);
    }
}

pub(super) fn start_active_turn(state: &mut GameState) {
    state.turn_moved = false;
    state.turn_played_card = false;
    state.turn_used_avatar = false;
    state.pending_hand_trim = false;
    state.bonus_move_steps = 0;
    state.move_start_had_safe_path = false;
    state.move_start_had_safe_neg_path = false;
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
    if check_victory_at_turn_start(state) {
        return;
    }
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
    record_completed_turn_telemetry(state);
    // Wave-A Proportional Chapters ("Midlife Crisis"): drain any queued milestone pivots across
    // all seats (active player first, then opponent seats pushed over threshold via `Command`).
    if super::chapters::try_start_next_chapter_pivot(state) {
        return;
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
            winner_ids: super::twin::winning_seats_for_seat(state, winner),
            reason: GameOverReason::TargetReached,
        };
        return;
    }

    if state.ruleset.deck_exhaustion_mode == DeckExhaustionMode::ReshuffleDiscard
        && state.draw_pile.is_empty()
        && state.discard_pile.is_empty()
        && state.market_cards.is_empty()
        && state.players.iter().all(|p| p.hand.is_empty())
    {
        end_in_draw(state, GameOverReason::DrawExhausted);
        return;
    }

    if state.ruleset.deck_exhaustion_mode == DeckExhaustionMode::NoReshuffleDraw
        && state.draw_pile.is_empty()
        && state.market_cards.is_empty()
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
            let earliest = winners.into_iter().min().unwrap_or(0);
            winners = super::twin::winning_seats_for_seat(state, earliest);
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

pub(super) fn complete_post_draw_resume(state: &mut GameState, resume: ExhaustionResume) {
    // Wave-A Side Hustles: if the single configured side-hustle power stashed the card's other
    // power, offer it now (with `is_greed_bonus: true` so it never double-draws!) if it is live!
    if !matches!(
        resume,
        ExhaustionResume::GreedFirstDraw { .. } | ExhaustionResume::GreedBonus { .. }
    ) && state.deferred_greed_depth.is_none()
        && let Some((cid, other_power, first_bit)) = state.side_hustle_followup.take()
        && !state.ruleset.is_power_disabled(other_power)
    {
        let src = PowerSourceKey::Played(cid);
        let sh_greed_depth = if first_bit == Power::Greed.bit() {
            state.ruleset.greed_chain_limit.unwrap_or(1).max(1)
        } else {
            0
        };
        let child = PendingPowerContext {
            power: other_power,
            source_key: PowerSourceKey::Luck(cid),
            chain_sources: vec![src, PowerSourceKey::Luck(cid)],
            chain_powers_mask: first_bit | other_power.bit(),
            greed_depth: sh_greed_depth,
        };
        if super::actions::power_is_live(state, &child) {
            state.telemetry.side_hustle_triggers += 1;
            state.phase = GamePhase::ChoosePower {
                played_card_id: cid,
                is_greed_bonus: true,
                greed_depth: sh_greed_depth,
                luck_chain: Some(Box::new(LuckChainState {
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
        ExhaustionResume::GreedFirstDraw { greed_depth } => {
            super::market::enter_draft_market_or_draw(
                state,
                ExhaustionResume::GreedBonus { greed_depth },
            );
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
        let max_hand = state.max_hand_size();
        if state.players[active_idx].hand.len() > max_hand as usize {
            state.phase = GamePhase::TrimHand { max_hand, resume };
            return;
        }
    }
    complete_post_draw_resume(state, resume);
}

pub(super) fn draw_card_for_active_or_exhaust(state: &mut GameState, resume: ExhaustionResume) {
    if reshuffle_discard_if_needed(state) {
        return;
    }

    if state.draw_pile.is_empty() {
        if !trigger_deck_exhaustion_or_fallback(state, resume) {
            match resume {
                ExhaustionResume::EndTurn
                | ExhaustionResume::AfterPlayMove
                | ExhaustionResume::GreedFirstDraw { .. }
                | ExhaustionResume::GreedBonus { .. } => finish_or_trim_hand(state, resume),
                ExhaustionResume::PhilosophyDraw { is_greed_bonus } => {
                    finish_after_power(state, is_greed_bonus);
                }
                ExhaustionResume::LuckDraw { .. } => {
                    finish_after_power_no_draw(state);
                }
                ExhaustionResume::VoidGoal { .. } => advance_turn(state),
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
        | ExhaustionResume::GreedFirstDraw { .. }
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
