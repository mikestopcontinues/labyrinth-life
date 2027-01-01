use super::actions::{can_chain_into_power, get_legal_power_actions, power_is_live};
use super::board_powers::{
    apply_brawn, apply_creativity, apply_deviance, apply_know_how, apply_logic,
};
use super::placement::{has_any_placement_for_hand, is_maze_sealed_deadlock};
use super::sanctuary::apply_sanctuary_action;
use super::scoring::{
    check_victory_after_score, end_in_draw, score_entered_card, start_move_for_active_steps,
};
use super::turn_flow::{
    draw_card_for_active, ensure_draw_pile_for_luck, finish_or_trim_hand, replace_player_goal,
    reshuffle_discard_if_needed,
};
use super::{is_player_sabotage_protected, public_viewer_mask, record_target_sabotage_telemetry};
use crate::graph::get_stealth_destinations;
use crate::types::{
    ActiveMoveContext, AfterMove, CharmMode, DefenseSlot, EngineError, ExplorerState, GameAction,
    GameOverReason, GamePhase, GameState, GoalPickResume, GoalSwapResume, LuckMode,
    PendingPowerContext, PhilosophyMode, Power, PowerSourceKey, STEPS_PER_MOVE, SideHustleMode,
    TurnResume,
};

const REPLACE_HAND_DRAW_COUNT: u8 = 3;

pub(super) fn can_luck_replace_hand(state: &GameState, active_has_hand: bool) -> bool {
    !state.draw_pile.is_empty() || !state.discard_pile.is_empty() || active_has_hand
}

pub(super) fn can_greed_play(state: &GameState) -> bool {
    let active = &state.players[state.active_player_index as usize];
    !active.hand.is_empty() || !state.draw_pile.is_empty() || !state.discard_pile.is_empty()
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
    let resume = if state.turn_moved {
        TurnResume::EndTurn
    } else {
        TurnResume::AfterPlayMove
    };
    finish_or_trim_hand(state, resume);
}

pub(super) fn finish_after_power_no_draw(state: &mut GameState) {
    let resume = if state.turn_moved {
        TurnResume::EndTurn
    } else {
        TurnResume::AfterPlayMove
    };
    finish_or_trim_hand(state, resume);
}

pub(super) fn finish_after_power(state: &mut GameState, is_greed_bonus: bool) {
    let resume = if state.turn_moved {
        TurnResume::EndTurn
    } else {
        TurnResume::AfterPlayMove
    };
    if is_greed_bonus {
        finish_or_trim_hand(state, resume);
    } else {
        draw_card_for_active(state, resume);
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
        if !(legal.len() == 1 && matches!(legal[0], GameAction::PowerFizzle)) {
            return Err(EngineError::InvalidAction("power cannot fizzle"));
        }
        state.telemetry.power_fizzles[pending.power.index()] += 1;
        if !is_greed_bonus {
            state.side_hustle_followup = None;
        }
        finish_after_power(state, is_greed_bonus);
        return Ok(());
    }

    let fizzles_before = state.telemetry.power_fizzles[pending.power.index()];
    apply_power_action_inner(state, pending, is_greed_bonus, action)?;

    if state.telemetry.power_fizzles[pending.power.index()] == fizzles_before {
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
) -> Result<(), EngineError> {
    let a_idx = state.active_player_index as usize;

    match pending.power {
        Power::Curiosity => {
            let GameAction::PowerCuriosity { facing } = action else {
                return Err(EngineError::InvalidAction("expected PowerCuriosity"));
            };
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget("no explorer"));
            };
            if facing == ex.facing {
                return Err(EngineError::IllegalTarget("must flip facing"));
            }
            state.players[a_idx].explorer = Some(ExplorerState {
                pos: ex.pos,
                facing,
            });
            finish_after_power(state, is_greed_bonus);
            Ok(())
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
                || target_player_id == state.active_player_index
                || is_player_sabotage_protected(state, target_player_id)
            {
                return Err(EngineError::IllegalTarget("invalid charm target"));
            }
            record_target_sabotage_telemetry(state, target_player_id);
            match state.ruleset.charm {
                CharmMode::FlipOnly => {
                    let Some(ex) = state.players[t_idx].explorer else {
                        return Err(EngineError::IllegalTarget("target has no explorer"));
                    };
                    let Some(new_facing) = facing else {
                        return Err(EngineError::InvalidAction("charm flip requires facing"));
                    };
                    if new_facing == ex.facing {
                        return Err(EngineError::IllegalTarget("charm must flip facing"));
                    }
                    state.players[t_idx].explorer = Some(ExplorerState {
                        pos: ex.pos,
                        facing: new_facing,
                    });
                    finish_after_power(state, is_greed_bonus);
                }
                CharmMode::FlipAndPeek => {
                    let Some(ex) = state.players[t_idx].explorer else {
                        return Err(EngineError::IllegalTarget("target has no explorer"));
                    };
                    let Some(new_facing) = facing else {
                        return Err(EngineError::InvalidAction("charm flip requires facing"));
                    };
                    if new_facing == ex.facing {
                        return Err(EngineError::IllegalTarget("charm must flip facing"));
                    }
                    state.players[t_idx].explorer = Some(ExplorerState {
                        pos: ex.pos,
                        facing: new_facing,
                    });
                    if !state.players[t_idx].hand.is_empty() {
                        state.players[t_idx].reveal_hand_to(state.active_player_index);
                        state.telemetry.charm_peeks += 1;
                    }
                    finish_after_power(state, is_greed_bonus);
                }
                CharmMode::PeekAndSwap => {
                    if facing.is_some() {
                        return Err(EngineError::InvalidAction(
                            "charm peek-and-swap replaces explorer flip",
                        ));
                    }
                    if state.players[t_idx].hand.is_empty() {
                        return Err(EngineError::IllegalTarget("target has no cards to peek"));
                    }
                    state.players[t_idx].reveal_hand_to(state.active_player_index);
                    state.telemetry.charm_peeks += 1;
                    state.phase = GamePhase::CharmSwap {
                        target_player_id,
                        is_greed_bonus,
                    };
                }
            }
            Ok(())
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
            Ok(())
        }
        Power::Command => {
            let GameAction::PowerCommand { target_player_id } = action else {
                return Err(EngineError::InvalidAction("expected PowerCommand"));
            };
            let t_idx = target_player_id as usize;
            if t_idx >= state.players.len()
                || target_player_id == state.active_player_index
                || state.players[t_idx].explorer.is_none()
                || is_player_sabotage_protected(state, target_player_id)
            {
                return Err(EngineError::IllegalTarget("invalid command target"));
            }
            record_target_sabotage_telemetry(state, target_player_id);
            state.phase = GamePhase::Move(ActiveMoveContext {
                target_player_id,
                controller_player_id: state.active_player_index,
                steps_remaining: state.ruleset.command_steps(),
                after_move: AfterMove::FinishPower { is_greed_bonus },
            });
            Ok(())
        }
        Power::Stealth => {
            let GameAction::PowerStealth { dest, facing } = action else {
                return Err(EngineError::InvalidAction("expected PowerStealth"));
            };
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget("no explorer"));
            };
            let dests = get_stealth_destinations(
                &state.board,
                &state.cards,
                ex.pos,
                state.ruleset.stealth,
                state.effective_playmat_spec(),
            );
            let Some(sc) = dests.into_iter().find(|s| s.dest == dest) else {
                return Err(EngineError::IllegalTarget("unreachable stealth dest"));
            };
            state.players[a_idx].explorer = Some(ExplorerState { pos: dest, facing });
            let active = state.active_player_index;
            for coord in sc.entered_coords {
                score_entered_card(state, active, coord);
            }
            if !check_victory_after_score(state, active) {
                finish_after_power(state, is_greed_bonus);
            }
            Ok(())
        }
        Power::Logic => apply_logic(state, is_greed_bonus, action),
        Power::Brawn => apply_brawn(state, is_greed_bonus, action),
        Power::Deviance => apply_deviance(state, is_greed_bonus, action),
        Power::Creativity => apply_creativity(state, a_idx, is_greed_bonus, action),
        Power::KnowHow => apply_know_how(state, a_idx, is_greed_bonus, action),
        Power::Luck => match state.ruleset.defense {
            DefenseSlot::Luck { .. } => {
                apply_sanctuary_action(state, a_idx, is_greed_bonus, action)
            }
            DefenseSlot::None { luck, .. }
            | DefenseSlot::KnowHow { luck, .. }
            | DefenseSlot::Philosophy { luck, .. } => {
                if !matches!(action, GameAction::PowerLuck) {
                    return Err(EngineError::InvalidAction("expected PowerLuck"));
                }
                match luck {
                    LuckMode::ReplaceHand => {
                        if !can_luck_replace_hand(state, !state.players[a_idx].hand.is_empty()) {
                            return Err(EngineError::IllegalTarget(
                                "luck replace-hand cannot draw any cards",
                            ));
                        }
                        let discarded = state.players[a_idx].clear_hand();
                        state.discard_pile.extend(discarded);
                        draw_card_for_active(
                            state,
                            TurnResume::LuckDraw {
                                remaining: REPLACE_HAND_DRAW_COUNT,
                                is_greed_bonus,
                            },
                        );
                        Ok(())
                    }
                    LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 => {
                        ensure_draw_pile_for_luck(state);
                        let draw_cnt = if luck == LuckMode::Draw2Keep3 { 2 } else { 3 };
                        let n_draw = draw_cnt.min(state.draw_pile.len());
                        if n_draw == 0 {
                            return Err(EngineError::IllegalTarget("no cards to draw for luck"));
                        }
                        for _ in 0..n_draw {
                            let drawn = state.draw_pile.remove(0);
                            state.players[a_idx].push_hand_card(drawn, 0);
                        }
                        state.pending_hand_trim = true;
                        finish_after_power_no_draw(state);
                        Ok(())
                    }
                }
            }
        },
        Power::Philosophy => match state.ruleset.defense {
            DefenseSlot::Philosophy { .. } => {
                apply_sanctuary_action(state, a_idx, is_greed_bonus, action)
            }
            DefenseSlot::None { philosophy, .. }
            | DefenseSlot::KnowHow { philosophy, .. }
            | DefenseSlot::Luck { philosophy, .. } => {
                if !matches!(action, GameAction::PowerPhilosophy) {
                    return Err(EngineError::InvalidAction("expected PowerPhilosophy"));
                }
                apply_philosophy_mode(state, a_idx, philosophy, is_greed_bonus)
            }
        },
        Power::Faith => {
            let GameAction::PowerFaith { power } = action else {
                return Err(EngineError::InvalidAction("expected PowerFaith"));
            };
            let Some(goal_id) = state.players[a_idx].goal_card_id else {
                return Err(EngineError::IllegalTarget("no goal card for faith"));
            };
            let src = PowerSourceKey::Faith(goal_id);
            if !state.card(goal_id).has_power(power) || !can_chain_into_power(pending, power) {
                return Err(EngineError::IllegalTarget("illegal faith chain"));
            }
            let child = pending.chain_child(src, power);
            if !power_is_live(state, &child) {
                return Err(EngineError::IllegalTarget("faith target power is dead"));
            }
            if power == Power::Luck {
                ensure_draw_pile_for_luck(state);
            }
            state.phase = GamePhase::ResolvePower {
                pending: child,
                is_greed_bonus,
            };
            Ok(())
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
            if !state.card(placed.card_id).has_power(power) || !can_chain_into_power(pending, power)
            {
                return Err(EngineError::IllegalTarget("illegal wit chain"));
            }
            let child = pending.chain_child(src, power);
            if !power_is_live(state, &child) {
                return Err(EngineError::IllegalTarget("wit target power is dead"));
            }
            if power == Power::Luck {
                ensure_draw_pile_for_luck(state);
            }
            state.phase = GamePhase::ResolvePower {
                pending: child,
                is_greed_bonus,
            };
            Ok(())
        }
        Power::Greed => {
            if !matches!(action, GameAction::PowerGreed) {
                return Err(EngineError::InvalidAction("expected PowerGreed"));
            }
            if !can_greed_play(state) {
                return Err(EngineError::IllegalTarget("greed unavailable"));
            }
            let next_depth = pending.greed_depth.saturating_add(1);
            if state.ruleset.side_hustle != SideHustleMode::GreedOnly {
                state.side_hustle_followup = None;
            }
            if is_greed_bonus {
                draw_card_for_active(
                    state,
                    TurnResume::GreedBonus {
                        greed_depth: next_depth,
                    },
                );
                return Ok(());
            }
            reshuffle_discard_if_needed(state);
            if state.draw_pile.is_empty() {
                draw_card_for_active(
                    state,
                    TurnResume::GreedFirstDraw {
                        greed_depth: next_depth,
                    },
                );
            } else {
                let first_draw = state.draw_pile.remove(0);
                state.players[a_idx].push_hand_card(first_draw, 0);
                draw_card_for_active(
                    state,
                    TurnResume::GreedBonus {
                        greed_depth: next_depth,
                    },
                );
            }
            Ok(())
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
            if !state.card(hand_card_id).has_power(power) || !can_chain_into_power(pending, power) {
                return Err(EngineError::IllegalTarget("illegal lust chain"));
            }
            let child = pending.chain_child(src, power);
            if !power_is_live(state, &child) {
                return Err(EngineError::IllegalTarget("lust target power is dead"));
            }
            if power == Power::Luck {
                ensure_draw_pile_for_luck(state);
            }
            state.telemetry.hand_cards_played[power.index()] += 1;
            state.phase = GamePhase::ResolvePower {
                pending: child,
                is_greed_bonus,
            };
            Ok(())
        }
    }
}

fn apply_philosophy_mode(
    state: &mut GameState,
    a_idx: usize,
    mode: PhilosophyMode,
    is_greed_bonus: bool,
) -> Result<(), EngineError> {
    let active_id = state.active_player_index;
    match mode {
        PhilosophyMode::DiscardBlindTop => {
            reshuffle_discard_if_needed(state);
            let Some(new_goal) = (!state.draw_pile.is_empty()).then(|| state.draw_pile.remove(0))
            else {
                return Err(EngineError::IllegalTarget(
                    "no cards to draw for philosophy",
                ));
            };
            replace_player_goal(state, a_idx, new_goal);
            finish_after_power(state, is_greed_bonus);
        }
        PhilosophyMode::DiscardDraw2Pick1 => {
            reshuffle_discard_if_needed(state);
            if state.draw_pile.is_empty() {
                return Err(EngineError::IllegalTarget(
                    "no cards to draw for philosophy",
                ));
            }
            let first = state.draw_pile.remove(0);
            reshuffle_discard_if_needed(state);
            if state.draw_pile.is_empty() {
                replace_player_goal(state, a_idx, first);
                finish_after_power(state, is_greed_bonus);
            } else {
                let second = state.draw_pile.remove(0);
                state.phase = GamePhase::SelectSwappedGoal {
                    player_id: active_id,
                    candidates: vec![first, second],
                    resume: GoalSwapResume::Philosophy { is_greed_bonus },
                };
            }
        }
        PhilosophyMode::DiscardDraw1Hand => {
            if let Some(old) = state.players[a_idx].goal_card_id.take() {
                state.discard_pile.push(old);
            }
            reshuffle_discard_if_needed(state);
            if state.draw_pile.is_empty() {
                return Err(EngineError::IllegalTarget(
                    "no cards to draw for philosophy",
                ));
            }
            let drawn = state.draw_pile.remove(0);
            state.players[a_idx].push_hand_card(drawn, 0);
            state.phase = GamePhase::PickGoalFromHand {
                player_id: active_id,
                disallow_card_id: None,
                resume: GoalPickResume::Philosophy { is_greed_bonus },
            };
        }
        PhilosophyMode::KeepGoalHand => {
            if state.players[a_idx].hand.is_empty() {
                return Err(EngineError::IllegalTarget(
                    "need another hand card for keep-goal-hand philosophy",
                ));
            }
            let old_goal = state.players[a_idx].goal_card_id.take();
            if let Some(old) = old_goal {
                let public_mask = public_viewer_mask(state.players.len());
                state.players[a_idx].push_hand_card(old, public_mask);
            }
            state.phase = GamePhase::PickGoalFromHand {
                player_id: active_id,
                disallow_card_id: old_goal,
                resume: GoalPickResume::Philosophy { is_greed_bonus },
            };
        }
    }
    Ok(())
}
