#![allow(unused_imports)]
use super::{heist_watchman, on_maze_rival, patron_tour};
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
        ArchetypeState::DevilsArithmetic(da) => da
            .contracts
            .iter()
            .fold(0u16, |acc, &c| acc | state.card(c).power_mask()),
        ArchetypeState::NoHonor(nh) => {
            if nh.vault_slots.is_empty() {
                nh.goal.map_or(0, |id| state.card(id).power_mask())
            } else {
                nh.vault_slots
                    .iter()
                    .flatten()
                    .fold(0u16, |acc, &id| acc | state.card(id).power_mask())
            }
        }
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
        ArchetypeState::Ferryman(f) => f.goal.map_or(0, |id| state.card(id).power_mask()),
        ArchetypeState::Ouroboros(ob) => ob.goal.map_or(0, |id| state.card(id).power_mask()),
    }
}

/// Objective coordinates anchoring placement / Stealth candidate truncation (fixes M4!).
pub fn objective_anchors(state: &SoloState) -> Vec<HexCoord> {
    let mut anchors = Vec::with_capacity(8);
    anchors.push(state.explorer.pos.coord);
    match &state.mode {
        ArchetypeState::OtherYou(oy) => anchors.push(oy.partner.pos.coord),
        ArchetypeState::ShadowHunt(sh) => {
            for h in &sh.hunters {
                anchors.push(h.pos.pos.coord);
            }
        }
        ArchetypeState::NoHonor(nh) => {
            anchors.push(HexCoord::ORIGIN);
            if let Some(w) = nh.watchman {
                anchors.push(w.pos.coord);
            }
        }
        ArchetypeState::Ferryman(f) => {
            anchors.push(if f.carrying {
                f.dest_coord
            } else {
                f.passenger_coord
            });
            anchors.push(f.dest_coord);
        }
        ArchetypeState::Ouroboros(ob) => anchors.extend_from_slice(&ob.gate_coords),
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
                    let (_, ext) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge);
                    if let Some(ec) = ext {
                        anchors.push(ec);
                    }
                }
            }
        }
        ArchetypeState::PatronTour(pt) => {
            anchors.push(pt.patron.pos.coord);
            let (_, ext) = if matches!(
                state.config.archetype,
                SoloArchetypeConfig::PatronTour {
                    scoring: crate::config::PatronScoring::ReverseLantern,
                    ..
                }
            ) {
                sightline_ray(
                    &state.board,
                    state.explorer.pos.coord,
                    explorer_sightline_edge(state.explorer),
                )
            } else {
                sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge)
            };
            if let Some(ec) = ext {
                anchors.push(ec);
            }
        }
        ArchetypeState::DevilsArithmetic(_) => {}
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
        ArchetypeState::NoHonor(nh) => nh.watchman.is_none() && nh.goal.is_some(),
        ArchetypeState::Ferryman(f) => f.goal.is_some(),
        ArchetypeState::Ouroboros(ob) => ob.goal.is_some(),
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
        ArchetypeState::DevilsArithmetic(_) | ArchetypeState::PatronTour(_) => false,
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
        ArchetypeState::NoHonor(nh) => {
            if let Some(old) = nh.goal.replace(new_card_id) {
                state.discard_pile.push(old);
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
        ArchetypeState::Ferryman(f) => {
            if let Some(old) = f.goal.replace(new_card_id) {
                state.discard_pile.push(old);
            }
            f.validation_mask = 0;
        }
        ArchetypeState::Ouroboros(ob) => {
            if let Some(old) = ob.goal.replace(new_card_id) {
                state.discard_pile.push(old);
            }
        }
        ArchetypeState::DevilsArithmetic(_) => {
            state.discard_pile.push(new_card_id);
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
        | ArchetypeState::DevilsArithmetic(_)
        | ArchetypeState::NoHonor(_)
        | ArchetypeState::UsurpersWake(_)
        | ArchetypeState::Ferryman(_)
        | ArchetypeState::Ouroboros(_)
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
        | ArchetypeState::DevilsArithmetic(_)
        | ArchetypeState::NoHonor(_)
        | ArchetypeState::UsurpersWake(_)
        | ArchetypeState::Ferryman(_)
        | ArchetypeState::Ouroboros(_)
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

pub(super) fn record_scored_telemetry(telemetry: &mut crate::types::SoloTelemetry, coord: HexCoord) {
    telemetry.scoring_entries += 1;
    if !telemetry.unique_scored_coords.contains(&coord) {
        telemetry.unique_scored_coords.push(coord);
    }
    telemetry.made_progress_this_turn = true;
}

