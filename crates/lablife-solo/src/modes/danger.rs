use crate::board::{is_on_sightline, step_sightline_hex};
use crate::config::{HunterMotion, ShadowPredatorMode, SoloArchetypeConfig};
use crate::types::{ArchetypeState, SoloActor, SoloPhase, SoloState};
use lablife_rules::hex::{ALL_EDGES, hex_distance};
use lablife_rules::types::HexCoord;

/// Predicts every placed board coordinate where ending the current turn in *Shadow Hunt*
/// will trigger a Hunter strike (costing a Torch) under stepping `HunterMotion` modes
/// (`AlwaysOneHexToward`, `ClockworkPursue`, `WallPhaseHalfPerTurn`, `LoudTriggeredOneHex`,
/// `ScoreTriggeredOneHex`) and co-location capture, matching `hunter::run_hunter_phase`
/// on the current board snapshot without mutating `state`.
///
/// Returns an empty list on non-ShadowHunt modes, after `GameOver`, or while Know-How /
/// Sanctuary shield is active this turn. (Legacy `PathFollow` corridor motion checks
/// co-location only.)
#[must_use]
pub fn shadow_hunt_end_of_turn_danger_coords(state: &SoloState) -> Vec<HexCoord> {
    if matches!(state.phase, SoloPhase::GameOver { .. }) || state.is_sanctuary_active() {
        return Vec::new();
    }
    let (
        SoloArchetypeConfig::ShadowHunt {
            hunter_motion,
            predator_mode,
            ..
        },
        ArchetypeState::ShadowHunt(sh),
    ) = (&state.config.archetype, &state.mode)
    else {
        return Vec::new();
    };

    let playmat = state.config.common.board.playmat_spec();
    let is_loud_step = match hunter_motion {
        HunterMotion::WallPhaseHalfPerTurn => !sh.wall_phase_parity,
        HunterMotion::LoudTriggeredOneHex => state.turn_loud || state.turn_score_gained >= 1,
        HunterMotion::AlwaysOneHexToward | HunterMotion::ClockworkPursue => true,
        HunterMotion::ScoreTriggeredOneHex => state.turn_score_gained >= 1,
        HunterMotion::PathFollow { .. } => false,
    };

    let mut danger = Vec::new();
    for &cand_coord in state.board.keys() {
        if is_shadow_hunt_coord_lethal(
            state,
            sh,
            *hunter_motion,
            *predator_mode,
            is_loud_step,
            playmat,
            cand_coord,
        ) {
            danger.push(cand_coord);
        }
    }
    danger.sort_by_key(|c| (c.q, c.r));
    danger
}

fn is_shadow_hunt_coord_lethal(
    state: &SoloState,
    sh: &crate::types::ShadowHuntState,
    motion: HunterMotion,
    predator_mode: ShadowPredatorMode,
    is_loud_step: bool,
    playmat: Option<lablife_rules::types::PlaymatSpec>,
    cand_coord: HexCoord,
) -> bool {
    // Stepping onto or ending on any Hunter's current hex immediately strikes (even if stunned).
    if sh.hunters.iter().any(|h| h.pos.pos.coord == cand_coord) {
        return true;
    }
    if matches!(motion, HunterMotion::PathFollow { .. }) {
        return false;
    }

    let mut hunter_coords: Vec<HexCoord> = sh.hunters.iter().map(|h| h.pos.pos.coord).collect();
    let scored_here = state.has_actor_scored_coord_this_turn(SoloActor::Primary, cand_coord);

    for (hi, h) in sh.hunters.iter().enumerate() {
        if h.command_moved_this_turn || h.stunned {
            continue;
        }
        let h_coord = hunter_coords[hi];
        let mut h_gaze = h.gaze_edge;
        let is_other_hunter = |c: &HexCoord| {
            hunter_coords
                .iter()
                .enumerate()
                .any(|(oi, oc)| oi != hi && oc == c)
        };

        if is_loud_step {
            let forced_adj = h.mislead_edge.and_then(|edge| {
                let (nc, cont_e) = step_sightline_hex(h_coord, edge, playmat);
                (state.board.contains_key(&nc) && !is_other_hunter(&nc)).then_some((cont_e, nc))
            });
            let clockwork_fwd = (motion == HunterMotion::ClockworkPursue)
                .then(|| {
                    let (nc, cont_e) = step_sightline_hex(h_coord, h_gaze, playmat);
                    (state.board.contains_key(&nc) && !is_other_hunter(&nc)).then_some((cont_e, nc))
                })
                .flatten();
            let best_adj = forced_adj.or(clockwork_fwd).or_else(|| {
                ALL_EDGES
                    .iter()
                    .map(|&e| {
                        let (c, cont_e) = step_sightline_hex(h_coord, e, playmat);
                        (e, cont_e, c)
                    })
                    .filter(|(_, _, c)| state.board.contains_key(c) && !is_other_hunter(c))
                    .min_by_key(|&(e, _, c)| (hex_distance(c, cand_coord), (e + 6 - h_gaze) % 6))
                    .map(|(_, cont_e, c)| (cont_e, c))
            });
            if let Some((step_edge, nc)) = best_adj {
                if !h.gaze_locked_this_turn {
                    h_gaze = step_edge;
                }
                if nc == cand_coord {
                    return true;
                }
                hunter_coords[hi] = nc;
            }
        }

        let cur_h_coord = hunter_coords[hi];
        match predator_mode {
            ShadowPredatorMode::Classic => {}
            ShadowPredatorMode::BloodScent | ShadowPredatorMode::BloodScentGoalProwl => {
                if is_loud_step && scored_here && hex_distance(cur_h_coord, cand_coord) == 1 {
                    return true;
                }
            }
            ShadowPredatorMode::TheGaze => {
                if is_on_sightline(&state.board, cur_h_coord, h_gaze, cand_coord, playmat).is_some()
                {
                    return true;
                }
            }
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use super::shadow_hunt_end_of_turn_danger_coords;
    use crate::board::{first_valid_explorer_on, trace_sightline_coords};
    use crate::config::{
        ClockCoupling, HunterMotion, HunterRelocation, ShadowPredatorMode, SoloArchetypeConfig,
        SoloConfig, StalkerBountyMode, StrikeSeverity,
    };
    use crate::engine::create_solo_game;
    use crate::modes::hunter::run_hunter_phase;
    use crate::types::ArchetypeState;
    use lablife_core::DeckGenerationConfig;
    use lablife_rules::types::default_canonical_deck;

    fn make_gaze_shadow_hunt_config() -> SoloConfig {
        let mut sh = SoloConfig::shadow_hunt_baseline();
        sh.common.clock = ClockCoupling::DeckAsClock { deck_size: 26 };
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            hunger_ambush,
            strike_severity,
            torches,
            target_points,
            goal_entries_to_bank,
            strike_relocation,
            predator_mode,
            open_goal_count,
            stalker_bounty,
            gaze_dare,
            ..
        } = &mut sh.archetype
        {
            *hunter_count = 1;
            *hunter_motion = HunterMotion::AlwaysOneHexToward;
            *hunger_ambush = false;
            *strike_severity = StrikeSeverity::OneTorchOnly;
            *torches = 3;
            *target_points = 9;
            *goal_entries_to_bank = 1;
            *strike_relocation = HunterRelocation::StayPutStun1;
            *predator_mode = ShadowPredatorMode::TheGaze;
            *open_goal_count = 3;
            *stalker_bounty = StalkerBountyMode::None;
            *gaze_dare = true;
        }
        sh
    }

    fn assert_matches_hunter_phase_oracle(state: &crate::types::SoloState) {
        let predicted = shadow_hunt_end_of_turn_danger_coords(state);
        let SoloArchetypeConfig::ShadowHunt {
            hunter_motion,
            hunger_ambush,
            strike_severity,
            strike_relocation,
            predator_mode,
            ..
        } = state.config.archetype
        else {
            panic!("expected ShadowHunt");
        };
        let hunter_coords: Vec<_> = match &state.mode {
            ArchetypeState::ShadowHunt(sh) => sh.hunters.iter().map(|h| h.pos.pos.coord).collect(),
            ArchetypeState::OtherYou(_)
            | ArchetypeState::UsurpersWake(_)
            | ArchetypeState::PatronTour(_) => Vec::new(),
        };

        for &coord in state.board.keys() {
            let expected_lethal = if state.is_sanctuary_active() {
                false
            } else if hunter_coords.contains(&coord) {
                true
            } else {
                let mut cloned = state.clone();
                let exp = first_valid_explorer_on(&cloned.board, &cloned.cards, coord)
                    .expect("valid explorer pos");
                cloned.explorer = exp;
                let before = cloned.telemetry.hunter_strikes;
                let _ = run_hunter_phase(
                    &mut cloned,
                    hunter_motion,
                    hunger_ambush,
                    strike_severity,
                    strike_relocation,
                    predator_mode,
                );
                cloned.telemetry.hunter_strikes > before
            };
            assert_eq!(
                predicted.contains(&coord),
                expected_lethal,
                "danger prediction mismatch at ({}, {})",
                coord.q,
                coord.r
            );
        }
    }

    #[test]
    fn danger_coords_match_run_hunter_phase_oracle_across_all_modifiers() {
        let (deck, _) =
            default_canonical_deck("danger-oracle-seed", DeckGenerationConfig::default())
                .expect("canonical deck");
        let cfg = make_gaze_shadow_hunt_config();
        let base = create_solo_game("danger-oracle-seed", cfg, deck).expect("solo game");

        // 1. Default setup (7-card flower, Hunter at neighbor(0) facing edge 3).
        assert_matches_hunter_phase_oracle(&base);
        let base_danger = shadow_hunt_end_of_turn_danger_coords(&base);
        assert!(
            !base_danger.is_empty(),
            "unstunned Hunter must threaten at least adjacent/gaze hexes"
        );
        // Sightline from Hunter should illuminate contiguous placed cards across the flower.
        if let ArchetypeState::ShadowHunt(sh) = &base.mode {
            let ray = trace_sightline_coords(
                &base.board,
                sh.hunters[0].pos.pos.coord,
                sh.hunters[0].gaze_edge,
                None,
            );
            assert_eq!(
                ray.len(),
                2,
                "on 7-card flower from edge 0 facing edge 3, ray crosses center and opposite outer card"
            );
        }

        // 2. Charm gaze-locked state.
        let mut charmed = base.clone();
        if let ArchetypeState::ShadowHunt(sh) = &mut charmed.mode {
            sh.hunters[0].gaze_edge = 1;
            sh.hunters[0].gaze_locked_this_turn = true;
        }
        assert_matches_hunter_phase_oracle(&charmed);

        // 3. Stunned Hunter: only Hunter's own hex is lethal on contact.
        let mut stunned = base.clone();
        if let ArchetypeState::ShadowHunt(sh) = &mut stunned.mode {
            sh.hunters[0].stunned = true;
        }
        assert_matches_hunter_phase_oracle(&stunned);
        assert_eq!(shadow_hunt_end_of_turn_danger_coords(&stunned).len(), 1);

        // 4. Command-moved Hunter: only Hunter's own hex is lethal.
        let mut commanded = base.clone();
        if let ArchetypeState::ShadowHunt(sh) = &mut commanded.mode {
            sh.hunters[0].command_moved_this_turn = true;
        }
        assert_matches_hunter_phase_oracle(&commanded);
        assert_eq!(shadow_hunt_end_of_turn_danger_coords(&commanded).len(), 1);

        // 5. Know-How / Sanctuary shield active: zero lethal hexes.
        let mut shielded = base.clone();
        shielded.sanctuary_active_turn = Some(shielded.turn);
        assert_matches_hunter_phase_oracle(&shielded);
        assert_eq!(shadow_hunt_end_of_turn_danger_coords(&shielded), Vec::new());

        // 6. BloodScent, ClockworkPursue, WallPhaseHalfPerTurn, mislead_edge, 2 hunters, and Playmat rim wrap.
        let mut blood = base.clone();
        if let SoloArchetypeConfig::ShadowHunt { predator_mode, .. } =
            &mut std::sync::Arc::make_mut(&mut blood.config).archetype
        {
            *predator_mode = ShadowPredatorMode::BloodScent;
        }
        blood.turn_scored_coords.push((
            crate::types::SoloActor::Primary,
            lablife_rules::types::HexCoord::ORIGIN,
        ));
        assert_matches_hunter_phase_oracle(&blood);

        let mut clockwork = base.clone();
        if let SoloArchetypeConfig::ShadowHunt { hunter_motion, .. } =
            &mut std::sync::Arc::make_mut(&mut clockwork.config).archetype
        {
            *hunter_motion = HunterMotion::ClockworkPursue;
        }
        if let ArchetypeState::ShadowHunt(sh) = &mut clockwork.mode {
            sh.hunters[0].mislead_edge = Some(2);
        }
        assert_matches_hunter_phase_oracle(&clockwork);

        let mut wall_half = base.clone();
        if let SoloArchetypeConfig::ShadowHunt { hunter_motion, .. } =
            &mut std::sync::Arc::make_mut(&mut wall_half.config).archetype
        {
            *hunter_motion = HunterMotion::WallPhaseHalfPerTurn;
        }
        assert_matches_hunter_phase_oracle(&wall_half);
        if let ArchetypeState::ShadowHunt(sh) = &mut wall_half.mode {
            sh.wall_phase_parity = true;
        }
        assert_matches_hunter_phase_oracle(&wall_half);

        // Two-hunter + PlaymatR3Pm18 rim wrap oracle verification (with hunters placed on R=3 rim).
        let (deck2, _) =
            default_canonical_deck("danger-oracle-2h", DeckGenerationConfig::default())
                .expect("canonical deck");
        let mut cfg2 = make_gaze_shadow_hunt_config();
        cfg2.common.board = crate::config::BoardGeometry::PlaymatR3Pm18;
        if let SoloArchetypeConfig::ShadowHunt { hunter_count, .. } = &mut cfg2.archetype {
            *hunter_count = 2;
        }
        let mut two_hunter =
            create_solo_game("danger-oracle-2h", cfg2, deck2).expect("2h solo game");
        assert_matches_hunter_phase_oracle(&two_hunter);
        // Extend to radius-3 rim so rim U-turn loops are genuinely exercised.
        let rim_a = lablife_rules::types::HexCoord { q: 0, r: -2 };
        let rim_b = lablife_rules::types::HexCoord { q: 0, r: -3 };
        let rim_c = lablife_rules::types::HexCoord { q: 1, r: -3 };
        for coord in [rim_a, rim_b, rim_c] {
            if let Some(cid) = two_hunter.draw_pile.pop() {
                crate::board::place_setup_card(&mut two_hunter.board, cid, coord, 0);
            }
        }
        let rim_pos = first_valid_explorer_on(&two_hunter.board, &two_hunter.cards, rim_b)
            .expect("valid rim hunter pos");
        if let ArchetypeState::ShadowHunt(sh) = &mut two_hunter.mode {
            sh.hunters[0].pos = rim_pos;
            sh.hunters[0].gaze_edge = 0; // Outward across rim U-turn loop!
        }
        assert_matches_hunter_phase_oracle(&two_hunter);
    }
}
