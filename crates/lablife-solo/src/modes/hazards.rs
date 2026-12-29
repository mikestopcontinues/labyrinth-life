use super::dispatch::{active_goal_power_mask, on_mode_hazard_hit, on_mode_restless_violation};
use crate::board::{discard_hex_with_stack, occupied_or_pinned_coords};
use crate::types::{SoloActor, SoloState};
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

    on_mode_hazard_hit(state)
}

/// Engine Law #2: ending a normal move on exact `start_coord` without hitting a hazard triggers penalty.
pub fn on_restless_violation(state: &mut SoloState) {
    if !state.config.common.restless_labyrinth || state.is_sanctuary_active() {
        return;
    }
    on_mode_restless_violation(state);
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
