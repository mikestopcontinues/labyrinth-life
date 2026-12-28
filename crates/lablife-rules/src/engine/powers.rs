use super::actions::{
    can_chain_into_power, can_use_avatar_ability, get_legal_power_actions, power_is_live,
};
use super::board_powers::{
    apply_brawn, apply_creativity, apply_deviance, apply_know_how, apply_logic,
};
use super::is_player_sabotage_protected;
use super::placement::{has_any_placement_for_hand, is_maze_sealed_deadlock};
use super::sanctuary::apply_sanctuary_action;
use super::scoring::{
    check_victory_after_score, end_in_draw, score_entered_card, start_move_for_active_steps,
};
use super::turn_flow::{
    can_invoke_armageddon, draw_card_for_active_or_exhaust, ensure_draw_pile_for_luck,
    finish_or_trim_hand, reshuffle_discard_if_needed,
};
use crate::graph::get_stealth_shortcuts;
use crate::types::{
    ActiveMoveContext, AfterMove, AvatarAbility, DeckExhaustionMode, EngineError, ExhaustionResume,
    ExplorerState, GameAction, GameOverReason, GamePhase, GameState, HexCoord, LuckChainState,
    LuckMode, MarketMode, PendingPowerContext, Power, PowerSourceKey, STEPS_PER_MOVE,
    SideHustleMode, StealthScoring, TurnOrderMode,
};

pub(super) fn apply_avatar_ability(state: &mut GameState) -> Result<(), EngineError> {
    if !can_use_avatar_ability(state) {
        return Err(EngineError::InvalidAction("avatar ability unavailable"));
    }
    let a_idx = state.active_player_index as usize;
    let ability = state.players[a_idx].avatar_ability;
    state.players[a_idx].avatar_charges -= 1;
    state.turn_used_avatar = true;
    state.telemetry.avatar_abilities_used += 1;

    match ability {
        AvatarAbility::QuickStep => {
            if let GamePhase::Move(ref mut mv) = state.phase {
                mv.steps_remaining = mv.steps_remaining.saturating_add(2);
            } else {
                state.bonus_move_steps = state.bonus_move_steps.saturating_add(2);
            }
        }
        AvatarAbility::FreeReorient => {
            if let Some(ex) = state.players[a_idx].explorer {
                state.players[a_idx].explorer = Some(ExplorerState {
                    pos: ex.pos,
                    facing: ex.facing.flip(),
                });
            }
        }
        AvatarAbility::CycleHand => {
            let mut drew = false;
            for _ in 0..2 {
                if reshuffle_discard_if_needed(state) {
                    return Ok(());
                }
                if state.draw_pile.is_empty() {
                    break;
                }
                let drawn = state.draw_pile.remove(0);
                state.players[a_idx].hand.push(drawn);
                drew = true;
            }
            if drew {
                state.pending_hand_trim = true;
            }
        }
        AvatarAbility::Ward => {
            let n = state.players.len() as u32;
            state.players[a_idx].ward_until_turn = state.turn + n;
        }
    }
    Ok(())
}

pub(super) fn can_luck_discard_and_draw(state: &GameState, active_has_hand: bool) -> bool {
    if !state.draw_pile.is_empty() {
        return true;
    }
    if state.sudden_death {
        return false;
    }
    match state.ruleset.deck_exhaustion_mode {
        DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::ReshuffleThenSuddenDeath => {
            !state.discard_pile.is_empty() || active_has_hand
        }
        DeckExhaustionMode::ArmageddonOnly => can_invoke_armageddon(state) || active_has_hand,
        DeckExhaustionMode::NoReshuffleDraw
        | DeckExhaustionMode::SuddenDeathOnly
        | DeckExhaustionMode::SuddenDeathOrArmageddon => false,
    }
}

pub(super) fn can_greed_play(state: &GameState, pending: &PendingPowerContext) -> bool {
    let within = state
        .ruleset
        .greed_chain_limit
        .is_none_or(|lim| pending.greed_depth < lim);
    if !within {
        return false;
    }
    let active = &state.players[state.active_player_index as usize];
    !active.hand.is_empty()
        || !state.draw_pile.is_empty()
        || (!state.sudden_death
            && state.ruleset.market_mode != MarketMode::BlindDeck
            && !state.market_cards.is_empty())
        || (!state.sudden_death
            && matches!(
                state.ruleset.deck_exhaustion_mode,
                DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::ReshuffleThenSuddenDeath
            )
            && !state.discard_pile.is_empty())
        || (state.ruleset.deck_exhaustion_mode == DeckExhaustionMode::ArmageddonOnly
            && can_invoke_armageddon(state))
        || (state.ruleset.deck_exhaustion_mode == DeckExhaustionMode::SuddenDeathOrArmageddon
            && !state.sudden_death)
}

pub(super) fn enter_greed_play(state: &mut GameState, greed_depth: u8) {
    let active_idx = state.active_player_index as usize;
    if !state.players[active_idx].hand.is_empty() {
        let hand = state.players[active_idx].hand.clone();
        if has_any_placement_for_hand(state, &hand) || state.ruleset.greed_reinvention {
            state.phase = GamePhase::PlayCard {
                is_greed_bonus: true,
                greed_depth,
            };
            return;
        }
        if is_maze_sealed_deadlock(state) {
            end_in_draw(state, GameOverReason::DeadlockTie);
            return;
        }
    }
    state.pending_hand_trim = true;
    if state.turn_moved {
        finish_or_trim_hand(state, ExhaustionResume::EndTurn);
    } else {
        finish_or_trim_hand(state, ExhaustionResume::AfterPlayMove);
    }
}

pub(super) fn finish_after_power_no_draw(state: &mut GameState) {
    let needs_post_play_move = state.paused_move.is_some()
        || (!state.turn_moved && state.ruleset.turn_order_mode != TurnOrderMode::MoveThenPlay);
    if needs_post_play_move {
        finish_or_trim_hand(state, ExhaustionResume::AfterPlayMove);
    } else {
        finish_or_trim_hand(state, ExhaustionResume::EndTurn);
    }
}

pub(super) fn finish_after_power(state: &mut GameState, is_greed_bonus: bool) {
    let needs_post_play_move = state.paused_move.is_some()
        || (!state.turn_moved && state.ruleset.turn_order_mode != TurnOrderMode::MoveThenPlay);
    if is_greed_bonus {
        if needs_post_play_move {
            finish_or_trim_hand(state, ExhaustionResume::AfterPlayMove);
        } else {
            finish_or_trim_hand(state, ExhaustionResume::EndTurn);
        }
    } else if needs_post_play_move {
        super::market::enter_draft_market_or_draw(state, ExhaustionResume::AfterPlayMove);
    } else {
        super::market::enter_draft_market_or_draw(state, ExhaustionResume::EndTurn);
    }
}

pub(super) fn apply_power_action(
    state: &mut GameState,
    pending: &PendingPowerContext,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    if matches!(action, GameAction::PowerFizzle) {
        let legal = get_legal_power_actions(state, pending, 1);
        let only_fizzle = legal.len() == 1 && matches!(legal[0], GameAction::PowerFizzle);
        if !only_fizzle {
            return Err(EngineError::InvalidAction("power cannot fizzle"));
        }
        state.telemetry.power_fizzles[pending.power.index()] += 1;
        finish_after_power(state, is_greed_bonus);
        return Ok(());
    }

    if state.ruleset.is_power_disabled(pending.power) {
        return Err(EngineError::IllegalTarget("power disabled"));
    }

    let fizzles_before = state.telemetry.power_fizzles[pending.power.index()];
    let resolved = apply_power_action_inner(state, pending, is_greed_bonus, action)?;

    if resolved && state.telemetry.power_fizzles[pending.power.index()] == fizzles_before {
        state.telemetry.total_powers += 1;
        state.telemetry.power_usage[pending.power.index()] += 1;
        if pending.power.is_sabotage() {
            state.telemetry.sabotage_powers += 1;
        }
    }
    Ok(())
}

fn apply_power_action_inner(
    state: &mut GameState,
    pending: &PendingPowerContext,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<bool, EngineError> {
    let a_idx = state.active_player_index as usize;

    match pending.power {
        Power::Curiosity => {
            let GameAction::PowerCuriosity { facing } = action else {
                return Err(EngineError::InvalidAction("expected PowerCuriosity"));
            };
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget("no explorer"));
            };
            if state.ruleset.reorient_must_flip && facing == ex.facing {
                return Err(EngineError::IllegalTarget("must flip facing"));
            }
            state.players[a_idx].explorer = Some(ExplorerState {
                pos: ex.pos,
                facing,
            });
            finish_after_power(state, is_greed_bonus);
            Ok(true)
        }
        Power::Charm => {
            let GameAction::PowerCharm {
                target_player_id,
                facing,
            } = action
            else {
                return Err(EngineError::InvalidAction("expected PowerCharm"));
            };
            let t_idx = target_player_id as usize;
            if t_idx >= state.players.len()
                || super::twin::is_teammate(state, target_player_id, state.active_player_index)
                || is_player_sabotage_protected(state, target_player_id)
            {
                return Err(EngineError::IllegalTarget("invalid charm target"));
            }
            super::twin::record_target_sabotage_telemetry(state, target_player_id);
            let Some(ex) = state.players[t_idx].explorer else {
                return Err(EngineError::IllegalTarget("target has no explorer"));
            };
            if state.ruleset.reorient_must_flip && facing == ex.facing {
                return Err(EngineError::IllegalTarget("charm must flip facing"));
            }
            state.players[t_idx].explorer = Some(ExplorerState {
                pos: ex.pos,
                facing,
            });
            let cd = state.ruleset.sabotage_cooldown_turns as u32;
            if cd > 0 {
                let n = state.players.len() as u32;
                state.players[t_idx].sabotage_immune_until_turn = state.turn + cd * n;
            }
            finish_after_power(state, is_greed_bonus);
            Ok(true)
        }
        Power::Gusto => {
            if !matches!(action, GameAction::PowerGusto) {
                return Err(EngineError::InvalidAction("expected PowerGusto"));
            }
            if state.players[a_idx].explorer.is_none() {
                return Err(EngineError::IllegalTarget("no explorer"));
            }
            start_move_for_active_steps(
                state,
                STEPS_PER_MOVE,
                AfterMove::FinishPower { is_greed_bonus },
            );
            Ok(true)
        }
        Power::Command => {
            let GameAction::PowerCommand { target_player_id } = action else {
                return Err(EngineError::InvalidAction("expected PowerCommand"));
            };
            let t_idx = target_player_id as usize;
            if t_idx >= state.players.len()
                || super::twin::is_teammate(state, target_player_id, state.active_player_index)
                || state.players[t_idx].explorer.is_none()
                || is_player_sabotage_protected(state, target_player_id)
            {
                return Err(EngineError::IllegalTarget("invalid command target"));
            }
            super::twin::record_target_sabotage_telemetry(state, target_player_id);
            let cd = state.ruleset.sabotage_cooldown_turns as u32;
            if cd > 0 {
                let n = state.players.len() as u32;
                state.players[t_idx].sabotage_immune_until_turn = state.turn + cd * n;
            }
            state.phase = GamePhase::Move(ActiveMoveContext {
                target_player_id,
                controller_player_id: state.active_player_index,
                steps_remaining: state.ruleset.command_steps,
                after_move: AfterMove::FinishPower { is_greed_bonus },
            });
            Ok(true)
        }
        Power::Stealth => {
            let GameAction::PowerStealth { dest, facing } = action else {
                return Err(EngineError::InvalidAction("expected PowerStealth"));
            };
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget("no explorer"));
            };
            let shortcuts = get_stealth_shortcuts(
                &state.board,
                &state.cards,
                ex.pos,
                state.ruleset.stealth_allow_revisit_card,
            );
            let Some(sc) = shortcuts.into_iter().find(|s| s.dest == dest) else {
                return Err(EngineError::IllegalTarget("unreachable stealth dest"));
            };
            let scored_coords: Vec<HexCoord> = match state.ruleset.stealth_scoring {
                StealthScoring::AllEntered => sc.entered_coords,
                StealthScoring::DestinationOnly => {
                    if sc.dest.coord == ex.pos.coord {
                        Vec::new()
                    } else {
                        vec![sc.dest.coord]
                    }
                }
            };
            state.players[a_idx].explorer = Some(ExplorerState { pos: dest, facing });
            let active = state.active_player_index;
            for coord in scored_coords {
                score_entered_card(state, active, active, coord);
            }
            if !check_victory_after_score(state, active) {
                finish_after_power(state, is_greed_bonus);
            }
            Ok(true)
        }
        Power::Logic => apply_logic(state, is_greed_bonus, action).map(|()| true),
        Power::Brawn => apply_brawn(state, is_greed_bonus, action).map(|()| true),
        Power::Deviance => apply_deviance(state, a_idx, is_greed_bonus, action).map(|()| true),
        Power::Creativity => apply_creativity(state, a_idx, is_greed_bonus, action).map(|()| true),
        Power::KnowHow => apply_know_how(state, a_idx, is_greed_bonus, action).map(|()| true),
        Power::Luck => match state.ruleset.luck_mode {
            LuckMode::Sanctuary => {
                apply_sanctuary_action(state, a_idx, is_greed_bonus, action).map(|()| true)
            }
            LuckMode::DiscardAndDraw => {
                if !matches!(action, GameAction::PowerLuck) {
                    return Err(EngineError::InvalidAction("expected PowerLuck"));
                }
                if !can_luck_discard_and_draw(state, !state.players[a_idx].hand.is_empty()) {
                    return Err(EngineError::IllegalTarget(
                        "luck discard-and-draw cannot draw any cards",
                    ));
                }
                let discarded = std::mem::take(&mut state.players[a_idx].hand);
                state.discard_pile.extend(discarded);
                let draw_n = state.ruleset.luck_draw_count.max(1);
                draw_card_for_active_or_exhaust(
                    state,
                    ExhaustionResume::LuckDraw {
                        remaining: draw_n,
                        is_greed_bonus,
                    },
                );
                Ok(true)
            }
            LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 => {
                if !matches!(action, GameAction::PowerLuck) {
                    return Err(EngineError::InvalidAction("expected PowerLuck"));
                }
                if ensure_draw_pile_for_luck(state) {
                    return Ok(false);
                }
                let draw_cnt = if state.ruleset.luck_mode == LuckMode::Draw2Keep3 {
                    2
                } else {
                    3
                };
                let n_draw = draw_cnt.min(state.draw_pile.len());
                if n_draw == 0 {
                    return Err(EngineError::IllegalTarget("no cards to draw for luck"));
                }
                let drawn: Vec<_> = state.draw_pile.drain(0..n_draw).collect();
                state.players[a_idx].hand.extend(drawn);
                state.pending_hand_trim = true;
                // Keep-3 trims hand back to 3 via GamePhase::TrimHand (no duplicate end-of-turn draw!).
                finish_after_power_no_draw(state);
                Ok(true)
            }
            LuckMode::TopDeckPower => {
                if !matches!(action, GameAction::PowerLuck) {
                    return Err(EngineError::InvalidAction("expected PowerLuck"));
                }
                if reshuffle_discard_if_needed(state) {
                    return Ok(false);
                }
                if state.draw_pile.is_empty() {
                    return Err(EngineError::IllegalTarget(
                        "no cards in draw pile for top-deck luck",
                    ));
                }
                let top_id = state.draw_pile.remove(0);
                // Immediately place flipped card in discard pile to maintain strict 120-card conservation!
                state.discard_pile.push(top_id);
                let src = PowerSourceKey::Luck(top_id);
                let next_mask = pending.chain_powers_mask | Power::Luck.bit();
                let pseudo_parent = PendingPowerContext {
                    power: Power::Luck,
                    source_key: pending.source_key,
                    chain_sources: pending.chain_sources.clone(),
                    chain_powers_mask: next_mask,
                    greed_depth: pending.greed_depth,
                };
                let flipped_powers = state.card(top_id).powers;
                let has_live_power = flipped_powers.iter().any(|&p| {
                    can_chain_into_power(&state.ruleset, &pseudo_parent, src, p)
                        && power_is_live(state, &pseudo_parent.chain_child(src, p))
                });
                if !has_live_power {
                    state.telemetry.power_fizzles[Power::Luck.index()] += 1;
                    finish_after_power(state, is_greed_bonus);
                    return Ok(true);
                }
                state.phase = GamePhase::ChoosePower {
                    played_card_id: top_id,
                    is_greed_bonus,
                    greed_depth: pending.greed_depth,
                    luck_chain: Some(Box::new(LuckChainState {
                        chain_sources: pseudo_parent.chain_sources,
                        chain_powers_mask: next_mask,
                    })),
                };
                Ok(true)
            }
        },
        Power::Philosophy => {
            // Philosophy stays strictly hand-to-Goal.
            let GameAction::PowerPhilosophy { new_goal_card_id } = action else {
                return Err(EngineError::InvalidAction("expected PowerPhilosophy"));
            };
            let Some(hpos) = state.players[a_idx]
                .hand
                .iter()
                .position(|&c| c == new_goal_card_id)
            else {
                return Err(EngineError::IllegalTarget("invalid philosophy goal"));
            };
            if let Some(old_goal) = state.players[a_idx].goal_card_id {
                state.discard_pile.push(old_goal);
            }
            state.players[a_idx].hand.remove(hpos);
            let goal_powers = state.card(new_goal_card_id).powers;
            state.telemetry.hand_cards_played[goal_powers[0].index()] += 1;
            state.telemetry.hand_cards_played[goal_powers[1].index()] += 1;
            state.players[a_idx].goal_card_id = Some(new_goal_card_id);
            draw_card_for_active_or_exhaust(
                state,
                ExhaustionResume::PhilosophyDraw { is_greed_bonus },
            );
            Ok(true)
        }
        Power::Faith => {
            let GameAction::PowerFaith { power } = action else {
                return Err(EngineError::InvalidAction("expected PowerFaith"));
            };
            let choices = super::faith::legal_faith_choices(state, pending);
            let Some((src, _, is_fallback)) = choices.into_iter().find(|&(_, p, _)| p == power)
            else {
                return Err(EngineError::IllegalTarget("illegal or dead faith target"));
            };
            let child = pending.chain_child(src, power);
            if power == Power::Luck && ensure_draw_pile_for_luck(state) {
                return Ok(false);
            }
            if is_fallback {
                state.telemetry.faith_table_fallbacks += 1;
            }
            state.phase = GamePhase::ResolvePower {
                pending: child,
                is_greed_bonus,
            };
            Ok(true)
        }
        Power::Wit => {
            let GameAction::PowerWit { power } = action else {
                return Err(EngineError::InvalidAction("expected PowerWit"));
            };
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget("no explorer"));
            };
            let Some(placed) = state.board.get(&ex.pos.coord) else {
                return Err(EngineError::IllegalTarget("missing explorer card"));
            };
            let src = PowerSourceKey::Wit(ex.pos.coord);
            if !state.card(placed.card_id).has_power(power)
                || !can_chain_into_power(&state.ruleset, pending, src, power)
            {
                return Err(EngineError::IllegalTarget("illegal wit chain"));
            }
            let child = pending.chain_child(src, power);
            if !power_is_live(state, &child) {
                return Err(EngineError::IllegalTarget("wit target power is dead"));
            }
            if power == Power::Luck && ensure_draw_pile_for_luck(state) {
                return Ok(false);
            }
            state.phase = GamePhase::ResolvePower {
                pending: child,
                is_greed_bonus,
            };
            Ok(true)
        }
        Power::Greed => {
            if !matches!(action, GameAction::PowerGreed) {
                return Err(EngineError::InvalidAction("expected PowerGreed"));
            }
            if !can_greed_play(state, pending) {
                return Err(EngineError::IllegalTarget("greed unavailable"));
            }
            let next_depth = pending.greed_depth.saturating_add(1);
            // Clear any non-GreedOnly stashed side hustle so Greed bonus chains never bypass `greed_chain_limit`!
            if state.ruleset.side_hustle_mode != SideHustleMode::GreedOnly {
                state.side_hustle_followup = None;
            }
            // Wave-A Mid-Stride: defer Greed bonus play cleanly until the active stride finishes!
            if state.paused_move.is_some() {
                state.deferred_greed_depth = Some(next_depth);
                finish_after_power(state, is_greed_bonus);
                return Ok(true);
            }
            if is_greed_bonus {
                super::market::enter_draft_market_or_draw(
                    state,
                    ExhaustionResume::GreedBonus {
                        greed_depth: next_depth,
                    },
                );
                return Ok(true);
            }
            if reshuffle_discard_if_needed(state) {
                return Ok(false);
            }
            if state.draw_pile.is_empty() {
                super::market::enter_draft_market_or_draw(
                    state,
                    ExhaustionResume::GreedFirstDraw {
                        greed_depth: next_depth,
                    },
                );
            } else {
                let first_draw = state.draw_pile.remove(0);
                state.players[a_idx].hand.push(first_draw);
                super::market::enter_draft_market_or_draw(
                    state,
                    ExhaustionResume::GreedBonus {
                        greed_depth: next_depth,
                    },
                );
            }
            Ok(true)
        }
        Power::Lust => {
            let GameAction::PowerLust {
                hand_card_id,
                power,
            } = action
            else {
                return Err(EngineError::InvalidAction("expected PowerLust"));
            };
            if !state.players[a_idx].hand.contains(&hand_card_id) {
                return Err(EngineError::IllegalTarget("lust hand card missing"));
            }
            let src = PowerSourceKey::Lust(hand_card_id);
            if !state.card(hand_card_id).has_power(power)
                || !can_chain_into_power(&state.ruleset, pending, src, power)
            {
                return Err(EngineError::IllegalTarget("illegal lust chain"));
            }
            let child = pending.chain_child(src, power);
            if !power_is_live(state, &child) {
                return Err(EngineError::IllegalTarget("lust target power is dead"));
            }
            if power == Power::Luck && ensure_draw_pile_for_luck(state) {
                return Ok(false);
            }
            state.telemetry.hand_cards_played[power.index()] += 1;
            state.phase = GamePhase::ResolvePower {
                pending: child,
                is_greed_bonus,
            };
            Ok(true)
        }
    }
}
