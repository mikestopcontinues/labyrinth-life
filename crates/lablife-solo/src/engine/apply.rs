use super::legal_actions::is_power_live;
use super::movement::resolve_step_move;
use super::powers::apply_power_resolution;
use super::turn_flow::{advance_after_power, begin_primary_move_phase, resume_after_move};
use super::validate::validate_single_action;
use crate::cards::{draw_top, push_bottom_known};
use crate::config::{OtherYouSynergy, SoloArchetypeConfig, SoloLuckMode, SoloTurnOrderMode};
use crate::error::SoloError;
use crate::modes::{has_swappable_goal, replace_active_goal};
use crate::types::{
    AfterSoloMove, ArchetypeState, SoloAction, SoloDefeatReason, SoloOutcome, SoloPhase, SoloState,
};
use lablife_rules::hex::hex_distance;
use lablife_rules::types::{PlacedCard, Power};

/// Validates and applies a single `SoloAction` purely, returning a new `SoloState`.
pub fn apply_action(prev: &SoloState, action: SoloAction) -> Result<SoloState, SoloError> {
    validate_single_action(prev, action)?;
    let mut state = prev.clone();
    apply_action_mut(&mut state, action)?;
    Ok(state)
}

/// Applies a single legal `SoloAction` in place (zero-clone hot path for MCTS/rollouts/eval!).
pub fn apply_action_mut(state: &mut SoloState, action: SoloAction) -> Result<(), SoloError> {
    if matches!(state.phase, SoloPhase::GameOver { .. }) {
        return Err(SoloError::GameOver);
    }
    state.telemetry.actions_applied += 1;

    match action {
        SoloAction::ChooseLead { primary } => {
            if !matches!(state.phase, SoloPhase::ChooseLead) {
                return Err(SoloError::InvalidPhase("not in ChooseLead"));
            }
            if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                oy.lead_is_a = primary;
            }
            state.phase = match state.config.common.turn_order {
                SoloTurnOrderMode::PlayThenMove => SoloPhase::PlayCard {
                    is_greed_bonus: false,
                    greed_depth: 0,
                },
                SoloTurnOrderMode::MoveThenPlay => {
                    begin_primary_move_phase(state, AfterSoloMove::PlayCard)
                }
                SoloTurnOrderMode::ChoicePerTurn => SoloPhase::ChooseTurnOrder,
            };
        }
        SoloAction::ChooseTurnOrder { play_first } => {
            if !matches!(state.phase, SoloPhase::ChooseTurnOrder) {
                return Err(SoloError::InvalidPhase("not in ChooseTurnOrder"));
            }
            if play_first {
                state.phase = SoloPhase::PlayCard {
                    is_greed_bonus: false,
                    greed_depth: 0,
                };
            } else {
                state.phase = begin_primary_move_phase(state, AfterSoloMove::PlayCard);
            }
        }
        SoloAction::PlayCard {
            card_id,
            coord,
            rotation,
        } => {
            let SoloPhase::PlayCard {
                is_greed_bonus,
                greed_depth,
            } = state.phase
            else {
                return Err(SoloError::InvalidPhase("not in PlayCard"));
            };
            let idx = state
                .hand
                .iter()
                .position(|&c| c == card_id)
                .ok_or(SoloError::CardNotInHand)?;
            state.hand.remove(idx);
            let old = state
                .board
                .insert(coord, PlacedCard::new(card_id, coord, rotation));
            if let Some(prev_placed) = old {
                // ReplaceToDiscard cleanly conserves any replaced card + under_stack.
                state.discard_pile.push(prev_placed.card_id);
                for &uid in prev_placed.under_stack_slice() {
                    state.discard_pile.push(uid);
                }
            }
            state.telemetry.peak_board_cards = state
                .telemetry
                .peak_board_cards
                .max(state.board.len() as u16);
            state.turn_played_card = true;
            state.last_placed_coord = Some(coord);

            // Record offered live powers for telemetry.
            for p in state.card(card_id).powers {
                if is_power_live(state, p) {
                    state.telemetry.power_offered[p.index()] += 1;
                }
            }
            state.phase = SoloPhase::ChoosePower {
                played_card_id: card_id,
                is_greed_bonus,
                greed_depth,
            };
        }
        SoloAction::PassSealedPlacement => {
            if !matches!(state.phase, SoloPhase::PlayCard { .. }) {
                return Err(SoloError::InvalidPhase("not in PlayCard"));
            }
            state.phase = SoloPhase::GameOver {
                outcome: SoloOutcome::Defeat(SoloDefeatReason::MazeSealed),
            };
        }
        SoloAction::ChoosePower { power } => {
            let SoloPhase::ChoosePower {
                played_card_id,
                is_greed_bonus,
                greed_depth,
            } = state.phase
            else {
                return Err(SoloError::InvalidPhase("not in ChoosePower"));
            };
            if !state.card(played_card_id).powers.contains(&power) {
                return Err(SoloError::IllegalAction {
                    action: SoloAction::ChoosePower { power },
                });
            }
            if !is_power_live(state, power) {
                return Err(SoloError::PowerNotLive);
            }
            record_power_activation(state, power, None);
            state.phase = SoloPhase::ResolvePower {
                power,
                source_card_id: played_card_id,
                is_greed_bonus,
                greed_depth,
            };
        }
        SoloAction::DeclinePower => match state.phase {
            SoloPhase::ChoosePower { is_greed_bonus, .. } => {
                state.telemetry.powers_declined += 1;
                advance_after_power(state, is_greed_bonus);
            }
            SoloPhase::ChooseLuckDiscard { is_greed_bonus, .. } => {
                advance_after_power(state, is_greed_bonus);
            }
            SoloPhase::ChooseLead
            | SoloPhase::ChooseTurnOrder
            | SoloPhase::PlayCard { .. }
            | SoloPhase::ResolvePower { .. }
            | SoloPhase::Move { .. }
            | SoloPhase::ChooseSwapGoal { .. }
            | SoloPhase::GameOver { .. } => {
                return Err(SoloError::InvalidPhase(
                    "not in ChoosePower/ChooseLuckDiscard",
                ));
            }
        },
        SoloAction::PowerFizzle => {
            let SoloPhase::ResolvePower { is_greed_bonus, .. } = state.phase else {
                return Err(SoloError::InvalidPhase("not in ResolvePower"));
            };
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::StepMove { branch } => {
            resolve_step_move(state, branch)?;
        }
        SoloAction::ChooseSwapGoal { swap, card_id } => {
            let SoloPhase::ChooseSwapGoal { actor, after } = state.phase else {
                return Err(SoloError::InvalidPhase("not in ChooseSwapGoal"));
            };
            if swap && has_swappable_goal(state, actor) {
                if let Some(cid) = card_id
                    && let Some(pos) = state.crossroads_cards.iter().position(|&c| c == cid)
                {
                    let picked = state.crossroads_cards.remove(pos);
                    replace_active_goal(state, actor, picked);
                    if let Some(repl) = draw_top(state) {
                        state.crossroads_cards.push(repl);
                    }
                } else if let Some(drawn) = draw_top(state) {
                    replace_active_goal(state, actor, drawn);
                }
            }
            resume_after_move(state, after);
        }
        SoloAction::DiscardLuckCard { card_id } => {
            let SoloPhase::ChooseLuckDiscard {
                discard_remaining: rem,
                is_greed_bonus,
                greed_depth,
            } = state.phase
            else {
                return Err(SoloError::InvalidPhase("not in ChooseLuckDiscard"));
            };
            let pos = state
                .hand
                .iter()
                .position(|&c| c == card_id)
                .ok_or(SoloError::CardNotInHand)?;
            state.hand.remove(pos);
            if matches!(
                state.config.common.luck_mode,
                SoloLuckMode::Draw2Keep3ReturnBottom
            ) {
                push_bottom_known(state, card_id);
            } else {
                state.discard_pile.push(card_id);
            }
            if rem <= 1 || state.hand.len() <= 3 {
                advance_after_power(state, is_greed_bonus);
            } else {
                state.phase = SoloPhase::ChooseLuckDiscard {
                    discard_remaining: rem - 1,
                    is_greed_bonus,
                    greed_depth,
                };
            }
        }
        // ---- Power Resolutions ----
        power_act @ (SoloAction::PowerCuriosity { .. }
        | SoloAction::PowerCharmPawn { .. }
        | SoloAction::PowerCharmHunterDir { .. }
        | SoloAction::PowerCharmRivalBounce
        | SoloAction::PowerGusto
        | SoloAction::PowerCommandPawn { .. }
        | SoloAction::PowerCommandSprint
        | SoloAction::PowerCommandRivalPlace { .. }
        | SoloAction::PowerStealth { .. }
        | SoloAction::PowerLogic { .. }
        | SoloAction::PowerBrawn { .. }
        | SoloAction::PowerDeviance { .. }
        | SoloAction::PowerCreativity { .. }
        | SoloAction::PowerKnowHow { .. }
        | SoloAction::PowerSanctuary
        | SoloAction::PowerLuck
        | SoloAction::PowerPhilosophy { .. }
        | SoloAction::PowerFaith { .. }
        | SoloAction::PowerWit { .. }
        | SoloAction::PowerGreed
        | SoloAction::PowerLust { .. }) => {
            let SoloPhase::ResolvePower {
                power: expected_power,
                is_greed_bonus,
                greed_depth,
                source_card_id,
            } = state.phase
            else {
                return Err(SoloError::InvalidPhase("not in ResolvePower"));
            };
            apply_power_resolution(
                state,
                expected_power,
                power_act,
                source_card_id,
                is_greed_bonus,
                greed_depth,
            )?;
        }
    }

    Ok(())
}

/// Centralized side-effect/telemetry tracker for BOTH direct `ChoosePower` and indirect
/// `Faith`/`Wit`/`Lust` chains so loudness (`ShadowHunt`), Sanctuary/Greed/Luck counts, and
/// `two_power_chain_counts` are never bypassed!
pub(super) fn record_power_activation(
    state: &mut SoloState,
    power: Power,
    indirect_source: Option<Power>,
) {
    if let Some(src) = indirect_source {
        state
            .telemetry
            .two_power_chain_counts
            .push((src.index() as u8, power.index() as u8));
    } else {
        state.telemetry.power_picked[power.index()] += 1;
    }
    if state.is_sanctuary_power(power) {
        state.telemetry.sanctuary_uses += 1;
    }
    if power == Power::Greed {
        state.telemetry.greed_uses += 1;
    }
    if power == Power::Luck {
        state.telemetry.luck_uses += 1;
    }
    let is_gaze_dare = matches!(
        state.config.archetype,
        SoloArchetypeConfig::ShadowHunt {
            gaze_dare: true,
            ..
        }
    );
    if !is_gaze_dare
        && power == Power::Command
        && let ArchetypeState::ShadowHunt(sh) = &mut state.mode
        && (sh.dared_this_turn || !sh.pending_dares.is_empty())
    {
        // Lossless MoveThenPlay Dare+Command prevention: drop all deferred dares/bounties/banks!
        // Falls back to scalar clawback only when `dared_this_turn` was set directly without `pending_dares`.
        if sh.pending_dares.is_empty() {
            let claw = 1 + i16::from(sh.dared_bounty_this_turn);
            sh.points = (sh.points - claw).max(0);
        } else {
            sh.pending_dares.clear();
        }
        sh.dared_this_turn = false;
        sh.dared_bounty_this_turn = false;
    }
    if matches!(power, Power::Charm | Power::Command)
        && let ArchetypeState::OtherYou(oy) = &mut state.mode
    {
        oy.used_cc_this_turn = true;
    }
    // Wave-3 `mentor_persona` OR Wave-4 O2 `CrossTwinResonance`: activating a Power matching the
    // Mentor card (or the OTHER Twin's active Goal card!) while in Harmonic Orbit (`dist 2..=3`)
    // grants +1 bonus Goal hit (capped at once per turn!).
    let cfg_clone = state.config.clone();
    if let (
        SoloArchetypeConfig::TheOtherYou {
            mentor_persona,
            synergy,
            goal_entries_to_bank,
            goal_quota_each,
            ..
        },
        ArchetypeState::OtherYou(oy),
    ) = (&cfg_clone.archetype, &mut state.mode)
        && !oy.mentor_triggered_this_turn
        && (2..=3).contains(&hex_distance(
            state.explorer.pos.coord,
            oy.partner.pos.coord,
        ))
    {
        let trigger_card = if *mentor_persona {
            oy.mentor_persona
        } else if *synergy == OtherYouSynergy::CrossTwinResonance {
            if oy.lead_is_a { oy.goal_b } else { oy.goal_a }
        } else {
            None
        };
        if let Some(tc) = trigger_card
            && (state.cards[(tc as usize) - 1].power_mask() & power.bit()) != 0
        {
            let quota = *goal_quota_each as usize;
            let can_a = !oy.spent_a
                && oy.banked_a.len() < quota
                && !oy.pending_bank_a
                && oy.goal_a.is_some();
            let can_b = !oy.spent_b
                && oy.banked_b.len() < quota
                && !oy.pending_bank_b
                && oy.goal_b.is_some();
            // For CrossTwinResonance, ONLY the matched other Twin is eligible (never fall back
            // to the unmatched Twin when the matched Twin is spent / at quota!).
            let is_cross_twin = !*mentor_persona && *synergy == OtherYouSynergy::CrossTwinResonance;
            let (grant_a, grant_b) = if is_cross_twin {
                if oy.lead_is_a {
                    (false, can_b)
                } else {
                    (can_a, false)
                }
            } else if oy.lead_is_a {
                (can_a, !can_a && can_b)
            } else {
                (!can_b && can_a, can_b)
            };
            if grant_a {
                oy.hits_a = oy.hits_a.saturating_add(1).min(*goal_entries_to_bank);
                if oy.hits_a >= *goal_entries_to_bank {
                    oy.pending_bank_a = true;
                }
                oy.hit_a_this_turn = true;
                oy.mentor_triggered_this_turn = true;
                oy.mentor_triggers += 1;
                state.turn_score_gained += 1;
                state.telemetry.made_progress_this_turn = true;
            } else if grant_b {
                oy.hits_b = oy.hits_b.saturating_add(1).min(*goal_entries_to_bank);
                if oy.hits_b >= *goal_entries_to_bank {
                    oy.pending_bank_b = true;
                }
                oy.hit_b_this_turn = true;
                oy.mentor_triggered_this_turn = true;
                oy.mentor_triggers += 1;
                state.turn_score_gained += 1;
                state.telemetry.made_progress_this_turn = true;
            }
        }
    }
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::ShadowHunt {
                stalker_signature: true,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            if let Some(sp) = sh.stalker_persona
                && (state.cards[(sp as usize) - 1].power_mask() & power.bit()) != 0
            {
                state.turn_loud = true;
            }
        }
        _ => {
            if matches!(power, Power::Gusto | Power::Greed | Power::Stealth) {
                state.turn_loud = true;
            }
        }
    }
    state.turn_chain_powers_mask |= power.bit();
}
