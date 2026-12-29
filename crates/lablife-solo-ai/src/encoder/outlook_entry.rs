use crate::encoder::outlook::LookaheadOutlook;
use lablife_rules::graph::BoardOverlay2;
use lablife_rules::hex::hex_distance;
use lablife_rules::types::{ExplorerState, HexCoord};
use lablife_solo::board::{explorer_sightline_edge, is_on_sightline_with_overlay};
use lablife_solo::config::{
    OtherYouSynergy, PatronScoring, SoloArchetypeConfig, TwinCollisionRule, UsurperObsession,
};
use lablife_solo::modes::lead_actor;
use lablife_solo::types::{ArchetypeState, SoloActor, SoloState};

/// Computes exact normalized entry points (`0..=5`) for placing/entering `card_mask` at `coord`
/// under `overlay` (shared by `PlayCard` `out[80]` and `quick_play_card_score_with_ctx`!).
pub(crate) fn exact_entry_points_at(
    state: &SoloState,
    card_mask: u16,
    coord: HexCoord,
    overlay: BoardOverlay2,
    pos_mask: u16,
    sec_mask: u16,
) -> u8 {
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::PatronTour {
                scoring,
                taste_bonus_pts,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) => {
            if (card_mask & pos_mask) == 0 {
                return 0;
            }
            let playmat = state.config.common.board.playmat_spec();
            let Some(dist) = is_on_sightline_with_overlay(
                &state.board,
                pt.patron.pos.coord,
                pt.patron_edge,
                coord,
                overlay,
                playmat,
            ) else {
                return 0;
            };
            let patron_mask = overlay
                .resolve(&state.board, pt.patron.pos.coord)
                .map_or(0u16, |(pid, _)| state.card(pid).power_mask());
            let taste_mask = pt
                .taste_persona
                .map_or(0u16, |tp| state.card(tp).power_mask());
            let mut best = 0u8;
            for &cid in pt.commissions.iter().flatten() {
                let cm = state.card(cid).power_mask();
                if (card_mask & cm) == 0 {
                    continue;
                }
                let is_dual = *scoring == PatronScoring::DualLens
                    && (patron_mask & cm) != 0
                    && ((card_mask | patron_mask) & cm) == cm;
                let base = match scoring {
                    PatronScoring::StrictSightline => {
                        if dist >= 2 {
                            2u8
                        } else {
                            1u8
                        }
                    }
                    PatronScoring::DualLens => {
                        if is_dual {
                            3u8
                        } else if dist >= 2 {
                            2u8
                        } else {
                            1u8
                        }
                    }
                    PatronScoring::DistanceScaled { cap } => dist.min(*cap).max(1),
                };
                let is_taste = taste_mask != 0 && (cm & taste_mask) != 0;
                best = best.max(base + if is_taste { *taste_bonus_pts } else { 0 });
            }
            best.min(5)
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                auditor_spotlight: true,
                obsession,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if (card_mask & pos_mask) == 0 {
                return 0;
            }
            let playmat = state.config.common.board.playmat_spec();
            let in_spot = uw.rival_pawn.is_some_and(|rp| {
                is_on_sightline_with_overlay(
                    &state.board,
                    rp.pos.coord,
                    uw.rival_edge,
                    coord,
                    overlay,
                    playmat,
                )
                .is_some()
            });
            if !in_spot {
                return 1;
            }
            let obs_mask = if *obsession != UsurperObsession::None
                && let Some(up) = uw.usurper_persona
            {
                let up_m = state.card(up).power_mask();
                uw.slots
                    .iter()
                    .flatten()
                    .map(|&cid| state.card(cid).power_mask())
                    .filter(|&m| (m & up_m) != 0)
                    .fold(0u16, |acc, m| acc | m)
            } else {
                0
            };
            if (card_mask & obs_mask) != 0 { 3 } else { 2 }
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                dare_bonus,
                gaze_dare,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            if (card_mask & pos_mask) == 0 {
                return 0;
            }
            let playmat = state.config.common.board.playmat_spec();
            let dare = if *gaze_dare {
                sh.hunters.iter().any(|h| {
                    !h.stunned
                        && is_on_sightline_with_overlay(
                            &state.board,
                            h.pos.pos.coord,
                            h.gaze_edge,
                            coord,
                            overlay,
                            playmat,
                        )
                        .is_some()
                })
            } else {
                *dare_bonus
                    && sh
                        .hunters
                        .iter()
                        .any(|h| hex_distance(h.pos.pos.coord, coord) == 1)
            };
            if dare { 2 } else { 1 }
        }
        (
            SoloArchetypeConfig::TheOtherYou {
                synergy:
                    OtherYouSynergy::HarmonicOrbit
                    | OtherYouSynergy::CrossTwinResonance
                    | OtherYouSynergy::TwinSightline,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            let lead = lead_actor(state);
            let other_exp = if matches!(lead, SoloActor::Partner) {
                state.explorer
            } else {
                oy.partner
            };
            let other_c = other_exp.pos.coord;
            let playmat = state.config.common.board.playmat_spec();
            let in_synergy = if matches!(
                state.config.archetype,
                SoloArchetypeConfig::TheOtherYou {
                    synergy: OtherYouSynergy::TwinSightline,
                    ..
                }
            ) {
                is_on_sightline_with_overlay(
                    &state.board,
                    other_c,
                    explorer_sightline_edge(other_exp),
                    coord,
                    overlay,
                    playmat,
                )
                .is_some()
            } else {
                (2..=3).contains(&hex_distance(coord, other_c))
            };
            let hit_a = u8::from((card_mask & pos_mask) != 0);
            let hit_b = u8::from((card_mask & sec_mask) != 0);
            if in_synergy {
                hit_a + hit_b
            } else if matches!(lead, SoloActor::Partner) {
                hit_b
            } else {
                hit_a
            }
        }
        _ => u8::from((card_mask & pos_mask) != 0),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn score_entered_coord(
    state: &SoloState,
    actor: SoloActor,
    next_exp: ExplorerState,
    overlay: BoardOverlay2,
    entered: Option<HexCoord>,
    start_coord: HexCoord,
    pos_mask: u16,
    poison_mask: u16,
    anchors: &[HexCoord],
    nav_target: Option<HexCoord>,
    out: &mut LookaheadOutlook,
) -> (u8, u8) {
    let Some(ec) = entered else {
        return (0, 0);
    };
    out.record_entered(ec);
    if ec != start_coord {
        out.leaves_start = true;
    }
    if ec == HexCoord::ORIGIN {
        out.reaches_origin = true;
    }
    if anchors.contains(&ec) && ec != start_coord {
        out.reaches_anchor = true;
    }
    if let Some(t) = nav_target {
        let mut d = hex_distance(ec, t);
        if let (
            SoloArchetypeConfig::TheOtherYou {
                collision_rule: TwinCollisionRule::LoseLife,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) = (&state.config.archetype, &state.mode)
            && !oy.spent_a
            && !oy.spent_b
        {
            // Clamp at HarmonicOrbit sweet spot (d = 2) so nav reward never pulls Twins into d = 0 collision!
            d = d.max(2);
        }
        out.min_nav_dist = out.min_nav_dist.min(d);
    }
    let Some((cid, _)) = overlay.resolve(&state.board, ec) else {
        return (0, 0);
    };
    let cm = state.card(cid).power_mask();
    let already_scored = state.has_actor_scored_coord_this_turn(actor, ec);
    let playmat = state.config.common.board.playmat_spec();
    let hit = match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::PatronTour {
                scoring,
                taste_bonus_pts,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) => {
            if actor == SoloActor::Primary
                && !pt.banked_this_turn
                && !already_scored
                && (cm & pos_mask) != 0
                && let Some(dist) = is_on_sightline_with_overlay(
                    &state.board,
                    pt.patron.pos.coord,
                    pt.patron_edge,
                    ec,
                    overlay,
                    playmat,
                )
            {
                let patron_mask = overlay
                    .resolve(&state.board, pt.patron.pos.coord)
                    .map_or(0u16, |(pid, _)| state.card(pid).power_mask());
                let taste_mask = pt
                    .taste_persona
                    .map_or(0u16, |tp| state.card(tp).power_mask());
                let mut best_pts = 0u8;
                for &comm_id in pt.commissions.iter().flatten() {
                    let c_mask = state.card(comm_id).power_mask();
                    if (cm & c_mask) == 0 {
                        continue;
                    }
                    let is_dual = *scoring == PatronScoring::DualLens
                        && (patron_mask & c_mask) != 0
                        && ((cm | patron_mask) & c_mask) == c_mask;
                    let base = match scoring {
                        PatronScoring::StrictSightline => {
                            if dist >= 2 {
                                2u8
                            } else {
                                1u8
                            }
                        }
                        PatronScoring::DualLens => {
                            if is_dual {
                                3u8
                            } else if dist >= 2 {
                                2u8
                            } else {
                                1u8
                            }
                        }
                        PatronScoring::DistanceScaled { cap } => dist.min(*cap).max(1),
                    };
                    let is_taste = taste_mask != 0 && (c_mask & taste_mask) != 0;
                    best_pts = best_pts.max(base + if is_taste { *taste_bonus_pts } else { 0 });
                }
                best_pts
            } else {
                0
            }
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                auditor_spotlight: true,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if actor == SoloActor::Primary && !already_scored && (cm & pos_mask) != 0 {
                let in_spot = uw.rival_pawn.is_some_and(|rp| {
                    is_on_sightline_with_overlay(
                        &state.board,
                        rp.pos.coord,
                        uw.rival_edge,
                        ec,
                        overlay,
                        playmat,
                    )
                    .is_some()
                });
                if in_spot { 2 } else { 1 }
            } else {
                0
            }
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                dare_bonus,
                gaze_dare,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            if actor == SoloActor::Primary && !already_scored && (cm & pos_mask) != 0 {
                let is_dare = if *gaze_dare {
                    sh.hunters.iter().any(|h| {
                        !h.stunned
                            && is_on_sightline_with_overlay(
                                &state.board,
                                h.pos.pos.coord,
                                h.gaze_edge,
                                ec,
                                overlay,
                                playmat,
                            )
                            .is_some()
                    })
                } else {
                    *dare_bonus
                        && sh
                            .hunters
                            .iter()
                            .any(|h| hex_distance(h.pos.pos.coord, ec) == 1)
                };
                if is_dare { 2 } else { 1 }
            } else {
                0
            }
        }
        (SoloArchetypeConfig::TheOtherYou { synergy, .. }, ArchetypeState::OtherYou(oy)) => {
            if matches!(actor, SoloActor::Primary | SoloActor::Partner) {
                let (other_actor, other_exp, own_spent, other_spent, other_goal) =
                    if matches!(actor, SoloActor::Partner) {
                        (
                            SoloActor::Primary,
                            state.explorer,
                            oy.spent_b,
                            oy.spent_a,
                            oy.goal_a,
                        )
                    } else {
                        (
                            SoloActor::Partner,
                            oy.partner,
                            oy.spent_a,
                            oy.spent_b,
                            oy.goal_b,
                        )
                    };
                let other_c = other_exp.pos.coord;
                let other_mask = if other_spent {
                    0
                } else {
                    other_goal.map_or(0, |id| state.card(id).power_mask())
                };
                let (in_synergy, eye_contact) = match synergy {
                    OtherYouSynergy::HarmonicOrbit | OtherYouSynergy::CrossTwinResonance => {
                        ((2..=3).contains(&hex_distance(ec, other_c)), false)
                    }
                    OtherYouSynergy::TwinSightline => {
                        let a_sees_b = is_on_sightline_with_overlay(
                            &state.board,
                            ec,
                            explorer_sightline_edge(next_exp),
                            other_c,
                            overlay,
                            playmat,
                        )
                        .is_some();
                        let b_sees_a = is_on_sightline_with_overlay(
                            &state.board,
                            other_c,
                            explorer_sightline_edge(other_exp),
                            ec,
                            overlay,
                            playmat,
                        )
                        .is_some();
                        (a_sees_b || b_sees_a, a_sees_b && b_sees_a)
                    }
                    OtherYouSynergy::None
                    | OtherYouSynergy::InHarmony
                    | OtherYouSynergy::BandEcho => (false, false),
                };
                let own_hit = !own_spent && !already_scored && (cm & pos_mask) != 0;
                let sib_hit = in_synergy
                    && !other_spent
                    && !state.has_actor_scored_coord_this_turn(other_actor, ec)
                    && (cm & other_mask) != 0;
                let base_hits = u8::from(own_hit) + u8::from(sib_hit);
                if base_hits > 0 && eye_contact && !oy.eye_contact_triggered_this_turn {
                    base_hits.saturating_add(1)
                } else {
                    base_hits
                }
            } else {
                0
            }
        }
        _ => u8::from((cm & pos_mask) != 0 && !already_scored),
    };
    let mut pois = u8::from((cm & poison_mask) != 0);
    // Mid-move lethal collision check (`solo-v7` fix): both ShadowHunt Hunter contact (even when
    // stunned!) and OtherYou LoseLife Twin contact trigger immediately on hex entry (Steps 1..5)!
    if !state.is_sanctuary_active() {
        match (&state.config.archetype, &state.mode) {
            (SoloArchetypeConfig::ShadowHunt { .. }, ArchetypeState::ShadowHunt(sh))
                if actor == SoloActor::Primary
                    && sh.hunters.iter().any(|h| h.pos.pos.coord == ec) =>
            {
                pois = pois.saturating_add(1);
            }
            (
                SoloArchetypeConfig::TheOtherYou {
                    collision_rule: TwinCollisionRule::LoseLife,
                    ..
                },
                ArchetypeState::OtherYou(oy),
            ) if matches!(actor, SoloActor::Primary | SoloActor::Partner) => {
                let other_c = if matches!(actor, SoloActor::Partner) {
                    state.explorer.pos.coord
                } else {
                    oy.partner.pos.coord
                };
                if ec == other_c {
                    pois = pois.saturating_add(1);
                }
            }
            _ => {}
        }
    }
    (hit, pois)
}
