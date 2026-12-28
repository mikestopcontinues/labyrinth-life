mod other_you;
mod usurpers_offboard;

use super::hunter::run_hunter_phase;
use super::{on_maze_rival, patron_tour};
use crate::cards::draw_top;
use crate::config::{ClockCoupling, RivalBoardMode, SoloArchetypeConfig, StalkerBountyMode};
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
                goal_entries_to_bank,
                open_goal_count,
                stalker_bounty,
                stalker_stun_on_match,
                ..
            },
            ArchetypeState::ShadowHunt(_),
        ) => {
            flush_pending_shadow_dares(
                state,
                *target_points,
                *goal_entries_to_bank,
                *open_goal_count,
                *stalker_bounty,
                *stalker_stun_on_match,
            );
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

/// Resolves any deferred `MoveThenPlay` Dare bonuses at end-of-turn (guaranteed `!used_command`
/// because invoking `Power::Command` clears `pending_dares`).
fn flush_pending_shadow_dares(
    state: &mut SoloState,
    target_points: i16,
    goal_entries_to_bank: u8,
    open_goal_count: u8,
    stalker_bounty: StalkerBountyMode,
    stalker_stun_on_match: bool,
) {
    let (pending, mut bounty_paid_goals) = if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
        if sh.pending_dares.is_empty() {
            return;
        }
        (
            std::mem::take(&mut sh.pending_dares),
            sh.dare_bounty_paid_goals.clone(),
        )
    } else {
        return;
    };
    for p in pending {
        let mut refill_slot: Option<usize> = None;
        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
            let bank_blocked = open_goal_count >= 2 && sh.banked_this_turn;
            let idx = p.slot_idx as usize;
            if p.already_banked {
                sh.dares_scored += 1;
                let mut gain = 1i16;
                if stalker_bounty == StalkerBountyMode::DareOnly
                    && p.bounty_eligible
                    && !bounty_paid_goals.contains(&p.goal_id)
                {
                    bounty_paid_goals.push(p.goal_id);
                    sh.bounties_scored += 1;
                    gain += 1;
                }
                sh.points += gain;
                state.turn_score_gained += gain;
            } else if sh.goals.get(idx) == Some(&Some(p.goal_id)) {
                if bank_blocked && sh.goal_hits[idx] >= goal_entries_to_bank.saturating_sub(1) {
                    continue;
                }
                sh.goal_hits[idx] = sh.goal_hits[idx].saturating_add(1);
                sh.dares_scored += 1;
                let will_bank = !bank_blocked && sh.goal_hits[idx] >= goal_entries_to_bank;
                let bounty_bonus = if will_bank && p.bounty_eligible {
                    match stalker_bounty {
                        StalkerBountyMode::None => 0,
                        StalkerBountyMode::AnyBank => 1,
                        StalkerBountyMode::DareOnly => {
                            i16::from(!bounty_paid_goals.contains(&p.goal_id))
                        }
                    }
                } else {
                    0
                };
                let gain = 1 + bounty_bonus;
                sh.points += gain;
                state.turn_score_gained += gain;
                if bounty_bonus > 0 {
                    sh.bounties_scored += 1;
                    if stalker_bounty == StalkerBountyMode::DareOnly {
                        bounty_paid_goals.push(p.goal_id);
                    }
                    if stalker_bounty == StalkerBountyMode::AnyBank {
                        state.turn_loud = true;
                    }
                }
                if will_bank {
                    if let Some(old_g) = sh.goals[idx].take() {
                        if stalker_stun_on_match && p.bounty_eligible {
                            for h in &mut sh.hunters {
                                h.stunned = true;
                            }
                            sh.bounties_scored += 1;
                        }
                        sh.banked_goals.push(old_g);
                    }
                    sh.goal_hits[idx] = 0;
                    sh.banked_this_turn = true;
                    if open_goal_count == 1 && sh.points < target_points {
                        refill_slot = Some(idx);
                    }
                }
            } else {
                sh.dares_scored += 1;
                let mut gain = 1i16;
                if sh.banked_goals.contains(&p.goal_id)
                    && stalker_bounty == StalkerBountyMode::DareOnly
                    && p.bounty_eligible
                    && !bounty_paid_goals.contains(&p.goal_id)
                {
                    bounty_paid_goals.push(p.goal_id);
                    sh.bounties_scored += 1;
                    gain += 1;
                }
                sh.points += gain;
                state.turn_score_gained += gain;
            }
        }
        if let Some(idx) = refill_slot {
            let next_g = if state.crossroads_cards.is_empty() {
                draw_top(state)
            } else {
                Some(state.crossroads_cards.remove(0))
            };
            if let ArchetypeState::ShadowHunt(sh2) = &mut state.mode {
                sh2.goals[idx] = next_g;
            }
        }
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
