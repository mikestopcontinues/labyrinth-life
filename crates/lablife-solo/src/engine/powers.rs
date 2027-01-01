use super::apply::record_power_activation;
use super::legal_actions::is_power_live;
use super::turn_flow::advance_after_power;
use super::validate::validate_power_action_fast;
use super::{get_actor_explorer, get_actor_explorer_mut, reset_actor_idle};
use crate::board::{discard_hex_with_stack, flush_pending_wake_collapses, queue_wake_collapse};
use crate::cards::draw_top;
use crate::config::{CharmCommandTreatment, SoloLuckMode};
use crate::error::SoloError;
use crate::modes::{
    apply_philosophy_swap, check_other_you_reunion, command_pawn_params, lead_actor, on_charm_dir,
    on_hex_entered, on_sanctuary_activated,
};
use crate::types::{
    AfterSoloMove, ArchetypeState, MoveKind, SoloAction, SoloActor, SoloPhase, SoloState,
};
use lablife_rules::graph::is_valid_tile_pos;
use lablife_rules::types::{CardId, ExplorerState, PlacedCard, Power};

pub(super) fn apply_power_resolution(
    state: &mut SoloState,
    expected_power: Power,
    action: SoloAction,
    source_card_id: CardId,
    is_greed_bonus: bool,
    greed_depth: u8,
) -> Result<(), SoloError> {
    validate_power_action_fast(state, expected_power, action)?;
    match action {
        SoloAction::PowerCuriosity { facing } => {
            let lead = lead_actor(state);
            get_actor_explorer_mut(state, lead).facing = facing;
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCharmPawn { target, facing } => {
            let exp = get_actor_explorer_mut(state, target);
            exp.facing = facing;
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCharmHunterDir { hunter_idx, edge } => {
            on_charm_dir(state, hunter_idx, edge);
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCharmRivalBounce => {
            if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                uw.rival_dir_right = !uw.rival_dir_right;
                let w = uw.slots.len();
                if w > 1 {
                    if uw.rival_dir_right {
                        if (uw.rival_slot as usize) + 1 >= w {
                            uw.rival_dir_right = false;
                            uw.rival_slot = uw.rival_slot.saturating_sub(1);
                        } else {
                            uw.rival_slot += 1;
                        }
                    } else if uw.rival_slot == 0 {
                        uw.rival_dir_right = true;
                        uw.rival_slot += 1;
                    } else {
                        uw.rival_slot -= 1;
                    }
                }
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerGusto => {
            state.phase = SoloPhase::Move {
                actor: lead_actor(state),
                steps_remaining: 5,
                kind: MoveKind::Gusto,
                after: AfterSoloMove::FinishPower {
                    is_greed_bonus,
                    greed_depth,
                },
                start_coord: get_actor_explorer(state, lead_actor(state)).pos.coord,
                hit_hazard_this_move: false,
                entered_other_hex_this_move: false,
            };
        }
        SoloAction::PowerCommandPawn { target } => {
            let (steps, ignore_hazards) = command_pawn_params(state, target);
            state.phase = SoloPhase::Move {
                actor: target,
                steps_remaining: steps,
                kind: MoveKind::Command { ignore_hazards },
                after: AfterSoloMove::FinishPower {
                    is_greed_bonus,
                    greed_depth,
                },
                start_coord: get_actor_explorer(state, target).pos.coord,
                hit_hazard_this_move: false,
                entered_other_hex_this_move: false,
            };
        }
        SoloAction::PowerCommandSprint => {
            let is_cursed = state.config.common.charm_command == CharmCommandTreatment::CursedSelf;
            state.phase = SoloPhase::Move {
                actor: SoloActor::Primary,
                steps_remaining: 3,
                kind: if is_cursed {
                    MoveKind::CursedMarch
                } else {
                    MoveKind::Command {
                        ignore_hazards: true,
                    }
                },
                after: AfterSoloMove::FinishPower {
                    is_greed_bonus,
                    greed_depth,
                },
                start_coord: state.explorer.pos.coord,
                hit_hazard_this_move: false,
                entered_other_hex_this_move: false,
            };
        }
        SoloAction::PowerCommandRivalPlace { slot, swap_others } => {
            if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                let w = uw.slots.len();
                let target = (slot as usize).min(w - 1);
                uw.rival_slot = target as u8;
                if swap_others && w >= 3 {
                    let others: Vec<usize> = (0..w).filter(|&i| i != target).collect();
                    uw.slots.swap(others[0], others[1]);
                    uw.protected_this_turn.swap(others[0], others[1]);
                    uw.pending_refill.swap(others[0], others[1]);
                }
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerStealth { dest, facing } => {
            let lead = lead_actor(state);
            if is_valid_tile_pos(&state.board, &state.cards, dest) {
                let prev_coord = get_actor_explorer(state, lead).pos.coord;
                *get_actor_explorer_mut(state, lead) = ExplorerState { pos: dest, facing };
                if prev_coord != dest.coord {
                    reset_actor_idle(state, lead);
                }
                // Queue exited triggered hex on Stealth teleport and flush any now-vacated hexes!
                let exited_trig = match lead {
                    SoloActor::Primary => state.primary_triggered_hex.take(),
                    SoloActor::Partner => {
                        if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                            oy.partner_triggered_hex.take()
                        } else {
                            None
                        }
                    }
                    SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => None,
                };
                if let Some(tc) = exited_trig
                    && tc != dest.coord
                {
                    queue_wake_collapse(state, tc);
                }
                if prev_coord != dest.coord {
                    flush_pending_wake_collapses(state);
                }
                check_other_you_reunion(state);
                if prev_coord != dest.coord && on_hex_entered(state, lead, dest.coord) {
                    match lead {
                        SoloActor::Primary => state.primary_triggered_hex = Some(dest.coord),
                        SoloActor::Partner => {
                            if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                                oy.partner_triggered_hex = Some(dest.coord);
                            }
                        }
                        SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {}
                    }
                }
            }
            if !matches!(state.phase, SoloPhase::GameOver { .. }) {
                advance_after_power(state, is_greed_bonus);
            }
        }
        SoloAction::PowerLogic { coord, rotation } => {
            if let Some(p) = state.board.get_mut(&coord) {
                p.rotation = rotation % 6;
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerBrawn { from, to, rotation } => {
            if let Some(mut card) = state.board.remove(&from) {
                card.coord = to;
                card.rotation = rotation % 6;
                if let Some(old) = state.board.insert(to, card) {
                    state.discard_pile.push(old.card_id);
                    for &uid in old.under_stack_slice() {
                        state.discard_pile.push(uid);
                    }
                }
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerDeviance {
            coord_a,
            coord_b,
            rotation_a,
            rotation_b,
        } => {
            if let (Some(mut pa), Some(mut pb)) =
                (state.board.remove(&coord_a), state.board.remove(&coord_b))
            {
                pa.coord = coord_b;
                pa.rotation = rotation_a % 6;
                pb.coord = coord_a;
                pb.rotation = rotation_b % 6;
                state.board.insert(coord_b, pa);
                state.board.insert(coord_a, pb);
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCreativity {
            hand_card_id,
            target,
            rotation,
        } => {
            if let Some(pos) = state.hand.iter().position(|&c| c == hand_card_id) {
                state.hand.remove(pos);
                if let Some(old) = state
                    .board
                    .insert(target, PlacedCard::new(hand_card_id, target, rotation % 6))
                {
                    state.hand.push(old.card_id);
                    for &uid in old.under_stack_slice() {
                        state.discard_pile.push(uid);
                    }
                }
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerKnowHow { coord } => {
            discard_hex_with_stack(state, coord);
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerSanctuary => {
            state.sanctuary_active_turn = Some(state.turn);
            state.sanctuary_last_turn = Some(state.turn);
            on_sanctuary_activated(state);
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerLuck => {
            match state.config.common.luck_mode {
                SoloLuckMode::Draw2Keep3ReturnBottom => {
                    let mut drawn = 0u8;
                    for _ in 0..2 {
                        if let Some(c) = draw_top(state) {
                            state.hand.push(c);
                            drawn += 1;
                        }
                    }
                    // Skip trim if hand <= 3 (fixes M3!).
                    if drawn > 0 && state.hand.len() > 3 {
                        state.phase = SoloPhase::ChooseLuckDiscard {
                            discard_remaining: (state.hand.len() - 3) as u8,
                            is_greed_bonus,
                            greed_depth,
                        };
                    } else {
                        advance_after_power(state, is_greed_bonus);
                    }
                }
                SoloLuckMode::TopDeckPower => {
                    if let Some(c) = draw_top(state) {
                        state.discard_pile.push(c);
                        for p in state.card(c).powers {
                            if is_power_live(state, p) {
                                state.telemetry.power_offered[p.index()] += 1;
                            }
                        }
                        state.phase = SoloPhase::ChoosePower {
                            played_card_id: c,
                            is_greed_bonus,
                            greed_depth,
                        };
                    } else {
                        advance_after_power(state, is_greed_bonus);
                    }
                }
                SoloLuckMode::DiscardAndDraw => {
                    let old = std::mem::take(&mut state.hand);
                    state.discard_pile.extend(old);
                    for _ in 0..3 {
                        if let Some(c) = draw_top(state) {
                            state.hand.push(c);
                        }
                    }
                    advance_after_power(state, is_greed_bonus);
                }
            }
        }
        SoloAction::PowerPhilosophy { hand_card_id, slot } => {
            apply_philosophy_swap(state, hand_card_id, slot);
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerFaith { power } => {
            record_power_activation(state, power, Some(Power::Faith));
            state.phase = SoloPhase::ResolvePower {
                power,
                source_card_id,
                is_greed_bonus,
                greed_depth,
            };
        }
        SoloAction::PowerWit { power } => {
            record_power_activation(state, power, Some(Power::Wit));
            state.phase = SoloPhase::ResolvePower {
                power,
                source_card_id,
                is_greed_bonus,
                greed_depth,
            };
        }
        SoloAction::PowerLust {
            hand_card_id,
            power,
        } => {
            record_power_activation(state, power, Some(Power::Lust));
            state.phase = SoloPhase::ResolvePower {
                power,
                source_card_id: hand_card_id,
                is_greed_bonus,
                greed_depth,
            };
        }
        SoloAction::PowerGreed => {
            // Engine Law #3: greed_chain_limit = Some(1) and DO NOT reset turn_chain_powers_mask!
            if let Some(c) = draw_top(state) {
                state.hand.push(c);
            }
            if state.hand.is_empty() {
                advance_after_power(state, is_greed_bonus);
            } else {
                state.phase = SoloPhase::PlayCard {
                    is_greed_bonus: true,
                    greed_depth: greed_depth.saturating_add(1),
                };
            }
        }
        SoloAction::ChooseLead { .. }
        | SoloAction::ChooseTurnOrder { .. }
        | SoloAction::PlayCard { .. }
        | SoloAction::PassSealedPlacement
        | SoloAction::ChoosePower { .. }
        | SoloAction::DeclinePower
        | SoloAction::PowerFizzle
        | SoloAction::StepMove { .. }
        | SoloAction::ChooseSwapGoal { .. }
        | SoloAction::DiscardLuckCard { .. } => {
            return Err(SoloError::UnexpectedResolvePowerAction { action });
        }
    }
    Ok(())
}
