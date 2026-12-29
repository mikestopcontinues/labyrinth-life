use crate::board::sightline_ray;
use crate::config::SoloArchetypeConfig;
use crate::types::{ArchetypeState, SoloActor, SoloState};
use lablife_rules::hex::hex_distance;
use lablife_rules::types::{CardId, HexCoord};

pub fn active_goal_power_mask(state: &SoloState) -> u16 {
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            let g = if oy.lead_is_a {
                oy.goal_a.or(oy.goal_b)
            } else {
                oy.goal_b.or(oy.goal_a)
            };
            g.map_or(0, |id| state.card(id).power_mask())
        }
        ArchetypeState::ShadowHunt(sh) => sh
            .goals
            .iter()
            .flatten()
            .fold(0u16, |acc, &id| acc | state.card(id).power_mask()),
        ArchetypeState::UsurpersWake(uw) => uw
            .slots
            .iter()
            .flatten()
            .fold(0u16, |acc, &c| acc | state.card(c).power_mask()),
        ArchetypeState::PatronTour(pt) => pt
            .commissions
            .iter()
            .flatten()
            .fold(0u16, |acc, &c| acc | state.card(c).power_mask()),
    }
}

/// Objective coordinates anchoring placement / Stealth candidate truncation (fixes M4!).
pub fn objective_anchors(state: &SoloState) -> Vec<HexCoord> {
    let playmat = state.config.common.board.playmat_spec();
    let mut anchors = Vec::with_capacity(8);
    anchors.push(state.explorer.pos.coord);
    match &state.mode {
        ArchetypeState::OtherYou(oy) => anchors.push(oy.partner.pos.coord),
        ArchetypeState::ShadowHunt(sh) => {
            for h in &sh.hunters {
                anchors.push(h.pos.pos.coord);
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
            if let Some(rp) = uw.rival_pawn {
                anchors.push(rp.pos.coord);
                if matches!(
                    state.config.archetype,
                    SoloArchetypeConfig::UsurpersWake {
                        auditor_spotlight: true,
                        ..
                    }
                ) {
                    // Audit Loop 5 [MEDIUM-2]: anchor `[explorer, rival, ext]` (omitting occupied ray
                    // tiles so off-axis empty cells beside the ray don't crowd Explorer's frontier!).
                    let (_, ext) =
                        sightline_ray(&state.board, rp.pos.coord, uw.rival_edge, playmat);
                    if let Some(ec) = ext {
                        anchors.push(ec);
                    }
                }
            }
        }
        ArchetypeState::PatronTour(pt) => {
            anchors.push(pt.patron.pos.coord);
            let (_, ext) =
                sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge, playmat);
            if let Some(ec) = ext {
                anchors.push(ec);
            }
        }
    }
    anchors
}

/// Returns whether `actor` currently holds a live replaceable Goal (for Void optional swap).
pub fn has_swappable_goal(state: &SoloState, actor: SoloActor) -> bool {
    match &state.mode {
        ArchetypeState::OtherYou(oy) => match actor {
            SoloActor::Primary => oy.goal_a.is_some(),
            SoloActor::Partner => oy.goal_b.is_some(),
            SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => false,
        },
        ArchetypeState::ShadowHunt(sh) => sh.goals.iter().any(Option::is_some),
        ArchetypeState::UsurpersWake(uw) => {
            if uw.rival_pawn.is_some() {
                uw.slots.iter().any(Option::is_some)
            } else {
                uw.slots
                    .get(uw.rival_slot as usize)
                    .is_some_and(Option::is_some)
            }
        }
        // Audit Loop 5 [HIGH-4]: zero-penalty Void bumps in PatronTour must NOT grant free Commission mulligans!
        ArchetypeState::PatronTour(_) => false,
    }
}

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

pub fn replace_active_goal(state: &mut SoloState, actor: SoloActor, new_card_id: CardId) {
    match &mut state.mode {
        ArchetypeState::OtherYou(oy) => match actor {
            SoloActor::Primary if oy.goal_a.is_some() => {
                if let Some(old) = oy.goal_a.replace(new_card_id) {
                    state.discard_pile.push(old);
                }
                oy.hits_a = 0;
                oy.pending_bank_a = false;
            }
            SoloActor::Partner if oy.goal_b.is_some() => {
                if let Some(old) = oy.goal_b.replace(new_card_id) {
                    state.discard_pile.push(old);
                }
                oy.hits_b = 0;
                oy.pending_bank_b = false;
            }
            SoloActor::Primary
            | SoloActor::Partner
            | SoloActor::Hunter(_)
            | SoloActor::Rival
            | SoloActor::Patron => {
                state.discard_pile.push(new_card_id);
            }
        },
        ArchetypeState::ShadowHunt(sh) => {
            // Replace lowest-progress live open Goal slot (ties leftmost).
            let target_slot = sh
                .goals
                .iter()
                .enumerate()
                .filter(|(_, g)| g.is_some())
                .min_by_key(|&(i, _)| (sh.goal_hits.get(i).copied().unwrap_or(0), i))
                .map(|(i, _)| i);
            if let Some(s) = target_slot {
                if let Some(old) = sh.goals[s].replace(new_card_id) {
                    state.discard_pile.push(old);
                }
                sh.goal_hits[s] = 0;
            } else {
                state.discard_pile.push(new_card_id);
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
            let s = if uw.rival_pawn.is_some() {
                uw.slots.iter().position(Option::is_some)
            } else {
                let rs = uw.rival_slot as usize;
                uw.slots.get(rs).is_some_and(Option::is_some).then_some(rs)
            };
            if let Some(idx) = s {
                if let Some(old) = uw.slots[idx].replace(new_card_id) {
                    state.discard_pile.push(old);
                }
                uw.pending_refill[idx] = false;
            } else {
                state.discard_pile.push(new_card_id);
            }
        }
        ArchetypeState::PatronTour(pt) => {
            if let Some(idx) = pt.commissions.iter().position(Option::is_some) {
                if let Some(old) = pt.commissions[idx].replace(new_card_id) {
                    state.discard_pile.push(old);
                }
            } else {
                state.discard_pile.push(new_card_id);
            }
        }
    }
}

pub fn lead_actor(state: &SoloState) -> SoloActor {
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            if oy.lead_is_a {
                SoloActor::Primary
            } else {
                SoloActor::Partner
            }
        }
        ArchetypeState::ShadowHunt(_)
        | ArchetypeState::UsurpersWake(_)
        | ArchetypeState::PatronTour(_) => SoloActor::Primary,
    }
}

pub fn non_lead_actor(state: &SoloState) -> SoloActor {
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            if oy.lead_is_a {
                SoloActor::Partner
            } else {
                SoloActor::Primary
            }
        }
        ArchetypeState::ShadowHunt(_)
        | ArchetypeState::UsurpersWake(_)
        | ArchetypeState::PatronTour(_) => SoloActor::Primary,
    }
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
