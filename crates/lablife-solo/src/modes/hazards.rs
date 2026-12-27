#![allow(unused_imports)]
use super::{heist_watchman, on_maze_rival, patron_tour};
use super::queries::{
    active_goal_actor, active_goal_power_mask, check_other_you_reunion, has_swappable_goal,
    lead_actor, non_lead_actor, objective_anchors, record_scored_coord, record_scored_telemetry,
    replace_active_goal,
};
use crate::board::{
    best_connected_explorer_on, choose_hunter_branch, discard_hex_with_stack,
    explorer_sightline_edge, find_connecting_rotation, find_gate_setup_rotation,
    find_hunter_relocation, find_hunter_relocation_min_dist, first_valid_explorer_on,
    gate_has_usable_through_route, is_on_sightline, occupied_or_pinned_coords,
    ouroboros_gate_coords, ouroboros_r3_arm_coords, place_setup_card, sightline_ray,
    solo_step_explorer, verify_ouroboros_circuit,
};
use crate::cards::{draw_top, mark_top_known, shares_any_power};
use crate::config::{
    ArithmeticContractLaw, ArithmeticPhilosophyMode, ArithmeticSubMode, ArithmeticVerbSet,
    CasingBonus, ClockCoupling, ExtractionZone, FerryValidation, HeistSubMode, HunterMotion,
    HunterRelocation, NextDestRule, OtherYouSynergy, OuroborosReward, OverpayPenalty,
    RivalBoardMode, RivalMotion, ShadowPredatorMode, SoloArchetypeConfig, StalkerBountyMode,
    StrikeSeverity, TwinCollisionRule, UsurperCoupRule, UsurperObsession,
};
use crate::types::{
    AfterSoloMove, ArchetypeState, DevilsArithmeticState, FerrymanState, HunterPawn,
    MarketTarget, NoHonorState, OtherYouState, OuroborosState, ShadowHuntState, SoloAction,
    SoloActor, SoloDefeatReason, SoloOutcome, SoloPhase, SoloState, UsurpersWakeState,
};
use lablife_rules::graph::StepOutcome;
use lablife_rules::hex::{hex_distance, neighbor_coord, ALL_EDGES};
use lablife_rules::types::{BoardMap, CardDef, CardId, ExplorerState, Facing, HexCoord, Power};

use super::entry::perform_heist_cashout;


/// Applies hazard penalty (Dead End or Void). Returns `true` if movement/turn terminates immediately
/// (`GameOver` or Void Escape).
pub fn on_hazard_hit(state: &mut SoloState, actor: SoloActor, is_void: bool) -> bool {
    // Commanded non-Explorer pawns (Hunter / Rival / Patron) hitting wall/void NEVER penalize Explorer!
    if matches!(
        actor,
        SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron
    ) {
        return false;
    }
    if is_void {
        state.telemetry.voids += 1;
    } else {
        state.telemetry.dead_ends += 1;
    }

    // Check NoHonor Void Leap cash-out first!
    if is_void
        && let (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode,
                bank_target,
                extraction_zone,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) = (state.config.archetype.clone(), &state.mode)
    {
        if sub_mode == HeistSubMode::WatchmanSpotlight {
            if !nh.haul.is_empty() {
                let _ = heist_watchman::cashout_heist_watchman(state, true);
                return true;
            }
        } else if extraction_zone == ExtractionZone::VoidLeap {
            let can_cash = match sub_mode {
                HeistSubMode::HaulExtraction => !nh.haul.is_empty(),
                HeistSubMode::AbyssalWager => nh.delve >= 4,
                HeistSubMode::WatchmanSpotlight => false,
            };
            if can_cash {
                perform_heist_cashout(state, sub_mode, bank_target);
                return true;
            }
        }
    }

    if state.is_sanctuary_active() {
        return false;
    }

    let _ = actor;
    let oy_zero_death = matches!(
        state.config.archetype,
        SoloArchetypeConfig::TheOtherYou {
            zero_death_burn_cards,
            ..
        } if zero_death_burn_cards > 0
    );
    match &mut state.mode {
        ArchetypeState::OtherYou(oy) => {
            if oy_zero_death {
                // Wave-4 O4: zero Shared Lives loss — burn 1 deck card on DeadEnd/Void!
                if let Some(c) = draw_top(state) {
                    state.discard_pile.push(c);
                } else {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                    };
                    return true;
                }
            } else {
                oy.lives = oy.lives.saturating_sub(1);
                if oy.lives == 0 {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                    };
                    return true;
                }
            }
        }
        ArchetypeState::ShadowHunt(sh) => {
            sh.points = (sh.points - 1).max(0);
        }
        ArchetypeState::DevilsArithmetic(da) => {
            da.lives = da.lives.saturating_sub(1);
            if da.lives == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                };
                return true;
            }
        }
        ArchetypeState::NoHonor(nh) => {
            if nh.watchman.is_some() {
                if let Some(c) = draw_top(state) {
                    state.discard_pile.push(c);
                } else {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                    };
                    return true;
                }
            } else {
                nh.cased_this_turn = false;
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
            uw.hazard_debt += 1;
            if matches!(
                state.config.archetype,
                SoloArchetypeConfig::UsurpersWake {
                    win_race_target: Some(_),
                    ..
                }
            ) {
                uw.score_points = (uw.score_points - 1).max(0);
            }
        }
        ArchetypeState::PatronTour(_) => {
            // Zero-threat Cozy intact labyrinth: Dead End / Void ends movement & flips Explorer only.
        }
        ArchetypeState::Ferryman(f) => {
            f.travel_allowance = f.travel_allowance.saturating_sub(1);
            if f.travel_allowance == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfAllowance),
                };
                return true;
            }
        }
        ArchetypeState::Ouroboros(ob) => {
            ob.lives = ob.lives.saturating_sub(1);
            if ob.lives == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                };
                return true;
            }
        }
    }
    false
}

/// Engine Law #2: ending a normal move on exact `start_coord` without hitting a hazard triggers penalty.
pub fn on_restless_violation(state: &mut SoloState) {
    if !state.config.common.restless_labyrinth || state.is_sanctuary_active() {
        return;
    }
    let oy_burn = if let SoloArchetypeConfig::TheOtherYou {
        zero_death_burn_cards,
        ..
    } = state.config.archetype
    {
        zero_death_burn_cards
    } else {
        0
    };
    match &mut state.mode {
        ArchetypeState::OtherYou(oy) => {
            if oy_burn > 0 {
                for _ in 0..oy_burn {
                    if let Some(c) = draw_top(state) {
                        state.discard_pile.push(c);
                    } else {
                        state.phase = SoloPhase::GameOver {
                            outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                        };
                        break;
                    }
                }
            } else {
                oy.lives = oy.lives.saturating_sub(1);
                if oy.lives == 0 {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                    };
                }
            }
        }
        ArchetypeState::ShadowHunt(sh) => {
            sh.points = (sh.points - 1).max(0);
        }
        ArchetypeState::DevilsArithmetic(da) => {
            da.lives = da.lives.saturating_sub(1);
            if da.lives == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                };
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
            uw.hazard_debt += 1;
            let burn_cards = if let SoloArchetypeConfig::UsurpersWake {
                win_race_target: Some(_),
                restless_burn_cards,
                ..
            } = state.config.archetype
            {
                restless_burn_cards.max(1)
            } else {
                0
            };
            for _ in 0..burn_cards {
                if let Some(c) = draw_top(state) {
                    state.discard_pile.push(c);
                } else {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                    };
                    break;
                }
            }
        }
        ArchetypeState::PatronTour(_) => {
            patron_tour::on_restless_patron_tour(state);
        }
        ArchetypeState::Ferryman(f) => {
            f.travel_allowance = f.travel_allowance.saturating_sub(1);
            if f.travel_allowance == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfAllowance),
                };
            }
        }
        ArchetypeState::Ouroboros(ob) => {
            ob.lives = ob.lives.saturating_sub(1);
            if ob.lives == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                };
            }
        }
        ArchetypeState::NoHonor(nh) => {
            if nh.watchman.is_some() {
                if let Some(c) = draw_top(state) {
                    state.discard_pile.push(c);
                } else {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                    };
                }
            } else {
                nh.cased_this_turn = false;
            }
        }
    }
}

/// Automatically checks Ouroboros closed circuit after board/explorer changes (fixes C2.3!).
pub fn on_post_board_change(state: &mut SoloState) {
    let SoloArchetypeConfig::OuroborosHex {
        max_circuit_cards,
        allow_single_non_gate_revisit,
        ..
    } = state.config.archetype
    else {
        return;
    };
    let ArchetypeState::Ouroboros(ob) = &state.mode else {
        return;
    };
    if ob.circuit_complete {
        return;
    }
    let gates = ob.gate_coords;
    if let Some(len) = verify_ouroboros_circuit(
        &state.board,
        &state.cards,
        state.config.common.board.playmat_spec(),
        gates,
        state.explorer,
        max_circuit_cards,
        allow_single_non_gate_revisit,
    ) {
        if let ArchetypeState::Ouroboros(ob2) = &mut state.mode {
            ob2.circuit_complete = true;
            ob2.circuit_length_cards = len;
        }
        state.telemetry.made_progress_this_turn = true;
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        };
    }
}

/// End-of-turn erosion rule (`RemoveGoalMatching` / `RemoveAnyUninhabited`).
pub fn apply_end_of_turn_erosion(state: &mut SoloState) {
    let erosion = state.config.common.erosion;
    if matches!(
        erosion,
        crate::config::ErosionRule::None | crate::config::ErosionRule::WakeCollapse
    ) {
        return;
    }
    if state.is_sanctuary_active() || state.turn_score_gained <= 0 {
        return;
    }
    let protected = occupied_or_pinned_coords(state);
    let goal_mask = active_goal_power_mask(state);
    let candidate = state
        .board
        .values()
        .filter(|p| !protected.contains(&p.coord))
        .filter(|p| match erosion {
            crate::config::ErosionRule::RemoveGoalMatching => {
                (state.card(p.card_id).power_mask() & goal_mask) != 0
            }
            crate::config::ErosionRule::RemoveAnyUninhabited => true,
            crate::config::ErosionRule::None | crate::config::ErosionRule::WakeCollapse => false,
        })
        .min_by_key(|p| {
            (
                hex_distance(p.coord, state.explorer.pos.coord),
                p.coord.q,
                p.coord.r,
            )
        })
        .map(|p| p.coord);
    if let Some(c) = candidate {
        discard_hex_with_stack(state, c);
    }
}
