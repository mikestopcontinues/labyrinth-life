use crate::encoder::ACTION_DIM;
use crate::encoder::action::write_placement_action_geometry;
use crate::encoder::ctx::{HexFootprint, SoloActionEncodeCtx};
use crate::encoder::geom::{board_bfs_portal_dist_with_overlay, patron_commission_pts_at_dist};
use crate::encoder::masks::{card_can_invoke_live_charm_with_ctx, causal_persona_target_mask};
use crate::encoder::outlook::{patron_best_charm_reachable_pts, write_outlook_slice};
use crate::encoder::outlook_entry::exact_entry_points_at;
use crate::encoder::outlook_sim::{compute_5step_outlook_tracked, compute_nstep_outlook_tracked};
use lablife_rules::graph::{
    BoardOverlay2, card_outer_portal_mask, get_world_tile_type, resolve_outer_neighbor,
    rotate_portal_mask,
};
use lablife_rules::hex::{ALL_EDGES, hex_distance, neighbor_coord};
use lablife_rules::types::{CardId, Facing, HexCoord, Portal, Power};
use lablife_solo::board::{
    is_on_sightline, is_on_sightline_with_overlay, predict_next_sightline_ray_with_overlay,
    sightline_ray,
};
use lablife_solo::config::{ShadowPredatorMode, SoloArchetypeConfig};
use lablife_solo::types::{ArchetypeState, SoloAction, SoloState};

/// Encodes `SoloAction::PlayCard` features (`[2]`, `[32..48]`, `[48..96]`, `[110..112]`) and
/// returns the candidate `BoardOverlay2` for `write_overlay_outlook_tail`.
pub(super) fn encode_play_card(
    out: &mut [f32; ACTION_DIM],
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    card_id: CardId,
    coord: HexCoord,
    rotation: u8,
) -> BoardOverlay2 {
    let pos_mask = ctx.pos_mask;
    let poison_mask = ctx.poison_mask;
    let sec_mask = ctx.sec_mask;
    let nav_target = ctx.nav_target;

    out[2] = 1.0;
    out[32] = f32::from(coord.q) / 6.0;
    out[33] = f32::from(coord.r) / 6.0;
    out[34] = f32::from(rotation) / 5.0;
    let card = state.card(card_id);
    let cm = card.power_mask();
    for p in card.powers {
        out[48 + p.index()] = 1.0;
    }
    write_placement_action_geometry(out, state, ctx, card_id, coord, rotation);
    let cand_ov = BoardOverlay2::single_placed(coord, card_id, rotation);
    let wmask = rotate_portal_mask(card_outer_portal_mask(&state.cards, card_id), rotation);
    let playmat = state.config.common.board.playmat_spec();
    let lead_c = ctx.lead_exp.pos.coord;

    // `[CRITICAL-3]` PlayCard out[80..87]: exact entry points, Explorer & corridor alignment,
    // direct lead-portal escape, self-exposure / Rival-feed hazard, live CC / Sanctuary!
    let entry_pts = exact_entry_points_at(state, cm, coord, cand_ov, pos_mask, sec_mask);
    out[80] = f32::from(entry_pts) / 5.0;
    let cur_d_lead = hex_distance(coord, lead_c);
    let opens_toward_lead = ALL_EDGES.iter().any(|&e| {
        (wmask & (1u8 << e)) != 0 && hex_distance(neighbor_coord(coord, e), lead_c) < cur_d_lead
    });
    out[81] = f32::from(opens_toward_lead);
    let corridor_cont = match &state.mode {
        ArchetypeState::PatronTour(pt) => (wmask & (1u8 << (pt.patron_edge % 6))) != 0,
        ArchetypeState::UsurpersWake(uw) if uw.rival_pawn.is_some() => {
            (wmask & (1u8 << (uw.rival_edge % 6))) != 0
        }
        ArchetypeState::OtherYou(_)
        | ArchetypeState::ShadowHunt(_)
        | ArchetypeState::UsurpersWake(_) => nav_target.is_some_and(|nt| {
            let cur_dn = hex_distance(coord, nt);
            ALL_EDGES.iter().any(|&e| {
                (wmask & (1u8 << e)) != 0 && hex_distance(neighbor_coord(coord, e), nt) < cur_dn
            })
        }),
    };
    out[82] = f32::from(corridor_cont);
    let mut direct_lead_escape = 0.0f32;
    for we in ALL_EDGES {
        if (wmask & (1u8 << we)) == 0 {
            continue;
        }
        let (nc, te) = resolve_outer_neighbor(coord, we, playmat);
        if nc == lead_c
            && let Some(lp) = state.board.get(&lead_c)
            && get_world_tile_type(lp, &state.cards, te).has_outer_portal()
        {
            if ctx.lead_exp.pos.portal == Portal::Outer
                && ctx.lead_exp.facing == Facing::Out
                && ctx.lead_exp.pos.world_edge == te
            {
                direct_lead_escape = 1.0;
                break;
            }
            direct_lead_escape = direct_lead_escape.max(0.5);
        }
    }
    out[83] = direct_lead_escape;
    let playmat = state.config.common.board.playmat_spec();
    let mut exposure_haz = 0.0f32;
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::ShadowHunt {
                predator_mode: ShadowPredatorMode::TheGaze,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) if state.turn_moved && !state.is_sanctuary_active() => {
            for h in &sh.hunters {
                if !h.stunned
                    && is_on_sightline(
                        &state.board,
                        h.pos.pos.coord,
                        h.gaze_edge,
                        state.explorer.pos.coord,
                        playmat,
                    )
                    .is_none()
                    && is_on_sightline_with_overlay(
                        &state.board,
                        h.pos.pos.coord,
                        h.gaze_edge,
                        state.explorer.pos.coord,
                        cand_ov,
                        playmat,
                    )
                    .is_some()
                {
                    exposure_haz = -1.0;
                    break;
                }
            }
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                auditor_spotlight, ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) if uw.rival_pawn.is_some() => {
            if let Some(rp) = uw.rival_pawn {
                let exp_c = state.explorer.pos.coord;
                let bridges_spot_catch = *auditor_spotlight
                    && state.turn_moved
                    && !state.is_sanctuary_active()
                    && is_on_sightline(&state.board, rp.pos.coord, uw.rival_edge, exp_c, playmat)
                        .is_none()
                    && is_on_sightline_with_overlay(
                        &state.board,
                        rp.pos.coord,
                        uw.rival_edge,
                        exp_c,
                        cand_ov,
                        playmat,
                    )
                    .is_some();
                let feeds_rival_fwd = lablife_rules::graph::resolve_outer_neighbor(
                    rp.pos.coord,
                    uw.rival_edge,
                    playmat,
                )
                .0 == coord
                    && (cm & pos_mask) != 0;
                if bridges_spot_catch || feeds_rival_fwd {
                    exposure_haz = -1.0;
                }
            }
        }
        (
            SoloArchetypeConfig::PatronTour {
                diva_selfie: true, ..
            },
            ArchetypeState::PatronTour(pt),
        ) if !pt.patron_locked_this_turn
            && !pt.patron_command_moved_this_turn
            && !state.is_sanctuary_active() =>
        {
            let fwd = lablife_rules::graph::resolve_outer_neighbor(
                pt.patron.pos.coord,
                pt.patron_edge,
                playmat,
            )
            .0;
            if coord == fwd && (cm & pos_mask) != 0 {
                exposure_haz = -1.0;
            }
        }
        _ => {}
    }
    out[84] = exposure_haz;
    out[85] = f32::from(
        card.powers
            .iter()
            .any(|&p| matches!(p, Power::Charm | Power::Command) && ctx.is_power_live(state, p)),
    );
    out[86] = f32::from(
        card.powers
            .iter()
            .any(|&p| state.is_sanctuary_power(p) && ctx.is_power_live(state, p)),
    );
    // (`out[87]` is populated in `write_overlay_outlook_tail` once `next_o` / Follow-Twin `on` are computed!)

    out[88] = f32::from((cm & pos_mask) != 0);
    out[89] = f32::from((cm & poison_mask) != 0);
    out[90] = f32::from(hex_distance(coord, state.explorer.pos.coord)) / 6.0;
    out[91] = f32::from((cm & sec_mask) != 0);
    let causal_pm = causal_persona_target_mask(state);
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            out[92] = f32::from(hex_distance(coord, oy.partner.pos.coord)) / 6.0;
            out[93] = if matches!(
                state.config.archetype,
                SoloArchetypeConfig::TheOtherYou {
                    muse_on_bank: true,
                    ..
                }
            ) {
                f32::from((cm & causal_pm) != 0)
            } else {
                f32::from(
                    card.powers
                        .iter()
                        .any(|&p| (p.bit() & causal_pm) != 0 && ctx.is_power_live(state, p)),
                )
            };
        }
        ArchetypeState::ShadowHunt(sh) => {
            if let Some(h0) = sh.hunters.first() {
                out[92] = f32::from(hex_distance(coord, h0.pos.pos.coord)) / 6.0;
            }
            out[93] = if matches!(
                state.config.archetype,
                SoloArchetypeConfig::ShadowHunt {
                    stalker_stun_on_match: true,
                    ..
                }
            ) {
                f32::from((cm & causal_pm) != 0)
            } else {
                f32::from(
                    card.powers
                        .iter()
                        .any(|&p| (p.bit() & causal_pm) != 0 && ctx.is_power_live(state, p)),
                )
            };
        }
        ArchetypeState::PatronTour(pt) => {
            out[92] = f32::from(hex_distance(coord, pt.patron.pos.coord)) / 6.0;
            // `[CRITICAL-3]` Causal Taste-Commission union (not raw taste_persona!).
            out[93] = f32::from((cm & causal_pm) != 0);
            let (ray, ext) =
                sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge, playmat);
            out[94] = f32::from(ray.contains(&coord) || ext == Some(coord));
            if let SoloArchetypeConfig::PatronTour {
                scoring,
                taste_bonus_pts,
                diva_selfie,
                ..
            } = state.config.archetype
            {
                let patron_fwd = lablife_rules::graph::resolve_outer_neighbor(
                    pt.patron.pos.coord,
                    pt.patron_edge,
                    playmat,
                )
                .0;
                let eaten_by_diva = diva_selfie
                    && !pt.patron_locked_this_turn
                    && !pt.patron_command_moved_this_turn
                    && !state.is_sanctuary_active()
                    && coord == patron_fwd
                    && (cm & pos_mask) != 0;
                if !eaten_by_diva
                    && (cm & pos_mask) != 0
                    && let Some((nray, _)) = predict_next_sightline_ray_with_overlay(state, cand_ov)
                    && let Some(pos_idx) = nray.as_slice().iter().position(|&c| c == coord)
                {
                    let patron_mask = cand_ov
                        .resolve(&state.board, pt.patron.pos.coord)
                        .map_or(0u16, |(pid, _)| state.card(pid).power_mask());
                    let npts = patron_commission_pts_at_dist(
                        state,
                        pt,
                        scoring,
                        taste_bonus_pts,
                        patron_mask,
                        cm,
                        (pos_idx + 1) as u8,
                    );
                    out[95] = f32::from(npts) / 5.0;
                }
            }
            // Carbon High `[solo-v7b]` Point #2: expose portal-BFS connectivity under
            // `cand_ov` so connected rotations at `ext` cleanly beat wall-blocked ones!
            let conn =
                board_bfs_portal_dist_with_overlay(state, cand_ov, state.explorer.pos.coord, coord)
                    .map_or(0.0, |d| 1.0 / (1.0 + f32::from(d)));
            out[110] = conn;
            out[111] = out[80] * conn;
        }
        ArchetypeState::UsurpersWake(uw) => {
            if let Some(rp) = uw.rival_pawn {
                out[92] = f32::from(hex_distance(coord, rp.pos.coord)) / 6.0;
                let (ray, ext) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge, playmat);
                out[94] = f32::from(ray.contains(&coord) || ext == Some(coord));
                if let Some((nray, next_ext)) =
                    predict_next_sightline_ray_with_overlay(state, cand_ov)
                {
                    out[95] = f32::from(nray.contains(&coord) || next_ext == Some(coord));
                }
            }
            // `[CRITICAL-3]` Causal Obsessed-Contract union (not raw usurper_persona!).
            out[93] = f32::from((cm & causal_pm) != 0);
        }
    }
    cand_ov
}

/// Zero-alloc hoisted `BoardOverlay2` 5-step move-outlook features in `[96..112]` + nav/flipped
/// deltas (`[73]`, `[78..80]`, `[87]`, `[110..112]`). Uses `HexFootprint` to skip untouched
/// candidate overlays bit-for-bit identically!
pub(super) fn write_overlay_outlook_tail(
    out: &mut [f32; ACTION_DIM],
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    action: SoloAction,
    ov: BoardOverlay2,
) {
    let anchors = &ctx.anchors;
    let nav_target = ctx.nav_target;
    let lead = ctx.lead;
    let lead_pos_mask = ctx.lead_pos_mask;
    let lead_poison_mask = ctx.lead_poison_mask;

    let (base_o, base_fp) = ctx.base_o.unwrap_or_else(|| {
        let mut fp = HexFootprint::new();
        let o = compute_5step_outlook_tracked(
            state,
            lead,
            ctx.lead_exp,
            BoardOverlay2::None,
            lead_pos_mask,
            lead_poison_mask,
            anchors,
            nav_target,
            Some(&mut fp),
        );
        (o, fp)
    });
    let next_o = if base_fp.touches_overlay(ov) {
        compute_5step_outlook_tracked(
            state,
            lead,
            ctx.lead_exp,
            ov,
            lead_pos_mask,
            lead_poison_mask,
            anchors,
            nav_target,
            None,
        )
    } else {
        base_o
    };
    write_outlook_slice(&mut out[96..104], next_o);
    out[73] = f32::from(base_o.min_nav_dist - next_o.min_nav_dist) / 4.0;
    out[104] = (f32::from(next_o.score_hits) - f32::from(base_o.score_hits)) / 3.0;
    out[105] = (f32::from(base_o.poison_hits) - f32::from(next_o.poison_hits)) / 2.0;
    out[106] = (f32::from(next_o.max_safe_steps) - f32::from(base_o.max_safe_steps)) / 5.0;
    out[107] = f32::from(next_o.leaves_start) - f32::from(base_o.leaves_start);
    out[108] = f32::from(base_o.hits_dead_end) - f32::from(next_o.hits_dead_end);
    out[109] = f32::from(base_o.hits_void) - f32::from(next_o.hits_void);

    // Carbon High Blindspot #1 + `[HIGH-4]`: exact wall/rotation-aware `CHARM + Sightline`
    // points using `next_o.enters(cur)`!
    if matches!(state.mode, ArchetypeState::PatronTour(_))
        && let SoloAction::PlayCard { card_id, .. } = action
        && card_can_invoke_live_charm_with_ctx(state, ctx, card_id)
    {
        out[87] = f32::from(patron_best_charm_reachable_pts(
            state,
            ov,
            ctx.pos_mask,
            &next_o,
        )) / 5.0;
    }

    // Flipped-facing 5-step synergy deltas (Curiosity / Charm self-flip lookahead!).
    let (base_flip, base_flip_fp) = ctx.base_flip.unwrap_or_else(|| {
        let mut fp = HexFootprint::new();
        let o = compute_5step_outlook_tracked(
            state,
            lead,
            ctx.lead_flip,
            BoardOverlay2::None,
            lead_pos_mask,
            lead_poison_mask,
            anchors,
            nav_target,
            Some(&mut fp),
        );
        (o, fp)
    });
    let next_flip = if base_flip_fp.touches_overlay(ov) {
        compute_5step_outlook_tracked(
            state,
            lead,
            ctx.lead_flip,
            ov,
            lead_pos_mask,
            lead_poison_mask,
            anchors,
            nav_target,
            None,
        )
    } else {
        base_flip
    };
    out[78] = (f32::from(next_flip.score_hits) - f32::from(base_flip.score_hits)) / 3.0;
    out[79] = f32::from(next_flip.leaves_start) - f32::from(base_flip.leaves_start);

    if let Some(oy_ctx) = ctx.other_oy {
        let on = if oy_ctx.fp.touches_overlay(ov) {
            compute_nstep_outlook_tracked(
                state,
                oy_ctx.actor,
                oy_ctx.exp,
                oy_ctx.steps,
                ov,
                oy_ctx.mask,
                0,
                anchors,
                oy_ctx.target,
                None,
            )
        } else {
            oy_ctx.ob
        };
        // Carbon High `[HIGH-5]` + `[solo-v7b]` Point #5: expose Follow-Twin hazard avoidance
        // (`DeadEnd`/`Void` clock-burn under Zero-Death, or `LoseLife` collision under Lives)!
        out[87] = if matches!(
            state.config.archetype,
            SoloArchetypeConfig::TheOtherYou {
                zero_death_burn_cards,
                ..
            } if zero_death_burn_cards > 0
        ) {
            f32::midpoint(
                f32::from(oy_ctx.ob.hits_dead_end) - f32::from(on.hits_dead_end),
                f32::from(oy_ctx.ob.hits_void) - f32::from(on.hits_void),
            )
        } else {
            (f32::from(oy_ctx.ob.poison_hits) - f32::from(on.poison_hits)) / 2.0
        };
        out[110] = (f32::from(on.score_hits) - f32::from(oy_ctx.ob.score_hits)) / 3.0;
        out[111] = f32::from(on.leaves_start) - f32::from(oy_ctx.ob.leaves_start);
    }
}
