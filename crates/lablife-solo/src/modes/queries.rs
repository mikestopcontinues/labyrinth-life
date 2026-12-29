use super::dispatch::{has_swappable_goal, lead_actor, non_lead_actor};
use crate::types::{ArchetypeState, SoloActor, SoloState};
use lablife_rules::hex::hex_distance;
use lablife_rules::types::HexCoord;

/// Returns the actor owning a live replaceable Goal for `PowerPhilosophy` (Audit Loop 2 M4:
/// in `OtherYou`, falls back to the non-lead Twin when the lead Twin already finished its quota).
pub fn active_goal_actor(state: &SoloState) -> Option<SoloActor> {
    let lead = lead_actor(state);
    if has_swappable_goal(state, lead) {
        return Some(lead);
    }
    let other = non_lead_actor(state);
    if other != lead && has_swappable_goal(state, other) {
        return Some(other);
    }
    None
}

/// Clears `spent_a`/`spent_b` whenever Twins in `TheOtherYou` meet (`dist <= 1`), preventing
/// end-of-quota Reunion deadlock (Carbon High Wave-3 Review Trap B).
pub fn check_other_you_reunion(state: &mut SoloState) {
    if let ArchetypeState::OtherYou(oy) = &mut state.mode
        && hex_distance(state.explorer.pos.coord, oy.partner.pos.coord) <= 1
    {
        oy.spent_a = false;
        oy.spent_b = false;
    }
}

pub fn record_scored_coord(state: &mut SoloState, coord: HexCoord) {
    record_scored_telemetry(&mut state.telemetry, coord);
}

pub(super) fn record_scored_telemetry(
    telemetry: &mut crate::types::SoloTelemetry,
    coord: HexCoord,
) {
    telemetry.scoring_entries += 1;
    if !telemetry.unique_scored_coords.contains(&coord) {
        telemetry.unique_scored_coords.push(coord);
    }
    telemetry.made_progress_this_turn = true;
}
