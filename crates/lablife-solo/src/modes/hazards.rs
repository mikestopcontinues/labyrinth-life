use super::patron_tour;
use super::queries::active_goal_power_mask;
use crate::board::{discard_hex_with_stack, occupied_or_pinned_coords};
use crate::cards::draw_top;
use crate::config::SoloArchetypeConfig;
use crate::types::{
    ArchetypeState, SoloActor, SoloDefeatReason, SoloOutcome, SoloPhase, SoloState,
};
use lablife_rules::hex::hex_distance;

/// Applies hazard penalty (Dead End or Void). Returns `true` if movement/turn terminates immediately
/// (`GameOver`).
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
