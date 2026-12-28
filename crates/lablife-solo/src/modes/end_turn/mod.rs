mod other_you;
mod usurpers_offboard;

use super::hunter::run_hunter_phase;
use super::{on_maze_rival, patron_tour};
use crate::cards::draw_top;
use crate::config::{ClockCoupling, RivalBoardMode, SoloArchetypeConfig};
use crate::types::{ArchetypeState, SoloDefeatReason, SoloOutcome, SoloPhase, SoloState};

/// Runs end-of-turn archetype hooks. Returns `true` if the state transitioned into `GameOver`
/// and should NOT finish turn rollover yet.
pub fn apply_end_of_turn_archetype(state: &mut SoloState) -> bool {
    let cfg = state.config.clone();
    match (&cfg.archetype, &state.mode) {
        (SoloArchetypeConfig::TheOtherYou { .. }, ArchetypeState::OtherYou(_)) => {
            other_you::end_of_turn_other_you(state)
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                hunter_motion,
                hunger_ambush,
                strike_severity,
                strike_relocation,
                predator_mode,
                target_points,
                open_goal_count,
                ..
            },
            ArchetypeState::ShadowHunt(_),
        ) => {
            if let ArchetypeState::ShadowHunt(sh) = &state.mode
                && sh.points >= *target_points
            {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Victory,
                };
                return true;
            }
            if *open_goal_count >= 2 {
                let empty_slots: Vec<usize> = if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                    sh.goals
                        .iter()
                        .enumerate()
                        .filter(|(_, g)| g.is_none())
                        .map(|(i, _)| i)
                        .collect()
                } else {
                    Vec::new()
                };
                for idx in empty_slots {
                    let next_g = if state.crossroads_cards.is_empty() {
                        draw_top(state)
                    } else {
                        Some(state.crossroads_cards.remove(0))
                    };
                    if let ArchetypeState::ShadowHunt(sh2) = &mut state.mode {
                        sh2.goals[idx] = next_g;
                        sh2.goal_hits[idx] = 0;
                    }
                }
            }
            run_hunter_phase(
                state,
                *hunter_motion,
                *hunger_ambush,
                *strike_severity,
                *strike_relocation,
                *predator_mode,
            )
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                rival_board_mode, ..
            },
            ArchetypeState::UsurpersWake(_),
        ) => {
            if *rival_board_mode == RivalBoardMode::OffBoardMarket {
                usurpers_offboard::end_of_turn_usurpers_offboard(state)
            } else {
                on_maze_rival::end_of_turn_on_maze_rival(state)
            }
        }
        (SoloArchetypeConfig::PatronTour { .. }, ArchetypeState::PatronTour(_)) => {
            patron_tour::end_of_turn_patron_tour(state)
        }
        _ => false,
    }
}

/// Checks clock-end defeat conditions for `SeparateClock` or `DeckAsClock`.
pub fn check_clock_expiration(state: &mut SoloState) -> bool {
    match state.config.common.clock {
        ClockCoupling::SeparateClock { .. } => {
            if let Some(c) = state.clock_pile.pop() {
                state.discard_pile.push(c);
            }
            if state.clock_pile.is_empty() {
                if let (
                    SoloArchetypeConfig::UsurpersWake {
                        net_target,
                        win_race_target: None,
                        ..
                    },
                    ArchetypeState::UsurpersWake(uw),
                ) = (&state.config.archetype, &state.mode)
                {
                    let net = uw.player_claimed.len() as i16 - uw.hazard_debt;
                    let won = net > uw.rival_claimed.len() as i16 && net >= *net_target;
                    state.phase = SoloPhase::GameOver {
                        outcome: if won {
                            SoloOutcome::Victory
                        } else {
                            SoloOutcome::Defeat(SoloDefeatReason::RivalBeatTarget)
                        },
                    };
                } else {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::ClockExpired),
                    };
                }
                return true;
            }
        }
        ClockCoupling::DeckAsClock { .. } => {}
    }
    false
}
