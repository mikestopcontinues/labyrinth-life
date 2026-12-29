use crate::encoder::STATE_DIM;
use crate::encoder::geom::{
    board_bfs_portal_dist, patron_commission_pts_at_dist, patron_ray_best_pts_and_bfs,
};
use crate::encoder::masks::{card_can_invoke_live_charm, causal_persona_target_mask};
use crate::encoder::outlook::{
    LookaheadOutlook, patron_best_charm_reachable_pts, write_outlook_slice,
};
use crate::encoder::outlook_sim::compute_5step_outlook_tracked;
use lablife_rules::graph::BoardOverlay2;
use lablife_rules::hex::{ALL_EDGES, hex_distance};
use lablife_rules::types::{HexCoord, Power};
use lablife_solo::board::{
    explorer_sightline_edge, is_on_sightline, predict_next_sightline_ray_with_overlay,
    sightline_ray,
};
use lablife_solo::config::SoloArchetypeConfig;
use lablife_solo::engine::is_power_live;
use lablife_solo::types::{ArchetypeState, SoloActor, SoloPhase, SoloState};

/// Populates archetype-specific observable state scalars in `out[160..176]`.
pub(super) fn write_state_mode_scalars(state: &SoloState, out: &mut [f32; STATE_DIM]) {
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            out[160] = f32::from(oy.partner.pos.coord.q) / 6.0;
            out[161] = f32::from(oy.partner.pos.coord.r) / 6.0;
            out[162] = f32::from(oy.hits_a) / 4.0;
            out[163] = f32::from(oy.hits_b) / 4.0;
            out[164] = oy.banked_a.len() as f32 / 6.0;
            out[165] = oy.banked_b.len() as f32 / 6.0;
            out[166] = f32::from(oy.lives) / 5.0;
            out[167] = f32::from(oy.lead_is_a);
            out[168] = f32::from(oy.pending_bank_a);
            out[169] = f32::from(oy.pending_bank_b);
            let twin_dist = hex_distance(state.explorer.pos.coord, oy.partner.pos.coord);
            out[170] = f32::from(twin_dist) / 6.0;
            out[171] = oy.partner.facing as u8 as f32;
            out[172] = f32::from(oy.partner.pos.world_edge) / 5.0;
            out[173] = oy.partner.pos.portal as u8 as f32 / 2.0;
            out[174] = f32::from(oy.partner_triggered_hex.is_some());
            out[175] = f32::from((2..=3).contains(&twin_dist));
        }
        ArchetypeState::ShadowHunt(sh) => {
            out[160] = f32::from(sh.points) / 20.0;
            out[161] = f32::from(sh.torches) / 4.0;
            out[162] = f32::from(sh.goal_hits.iter().copied().max().unwrap_or(0)) / 4.0;
            out[163] = f32::from(sh.wall_phase_parity);
            out[164] = f32::from(
                sh.hunters
                    .first()
                    .is_some_and(|h| h.command_moved_this_turn),
            );
            out[165] = f32::from(sh.hunters.get(1).is_some_and(|h| h.command_moved_this_turn));
            for (i, h) in sh.hunters.iter().take(2).enumerate() {
                let b = 166 + i * 5;
                out[b] = f32::from(h.pos.pos.coord.q) / 6.0;
                out[b + 1] = f32::from(h.pos.pos.coord.r) / 6.0;
                out[b + 2] =
                    f32::from(hex_distance(h.pos.pos.coord, state.explorer.pos.coord)) / 6.0;
                out[b + 3] = f32::from(h.idle_turns.min(3)) / 3.0;
                out[b + 4] = h.mislead_edge.map_or(-0.2, |e| f32::from(e) / 5.0);
            }
            if sh.hunters.len() == 1 && sh.goals.len() >= 2 {
                out[171] = f32::from(sh.banked_this_turn);
                out[172] = sh.goals.iter().filter(|g| g.is_some()).count() as f32 / 3.0;
                out[173] = f32::from(sh.goal_hits.get(1).copied().unwrap_or(0)) / 4.0;
                out[174] = f32::from(sh.goal_hits.get(2).copied().unwrap_or(0)) / 4.0;
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
            out[160] = uw.player_claimed.len() as f32 / 15.0;
            out[161] = uw.rival_claimed.len() as f32 / 15.0;
            out[162] = f32::from(uw.hazard_debt) / 8.0;
            out[164] = f32::from(uw.claims_this_turn) / 3.0;
            out[165] = f32::from(uw.rival_embargoed_this_turn);
            out[166] = f32::from(uw.rival_frozen_this_turn);
            for i in 0..uw.slots.len().min(4) {
                out[168 + i] = f32::from(uw.slots[i].is_some());
            }
            out[172] = f32::from(uw.rival_stunned);
            out[173] = f32::from(uw.rival_stunned_pending);
            out[174] = f32::from(uw.denied_rival_this_turn);
            if let Some(rp) = uw.rival_pawn {
                out[163] = f32::from(uw.rival_edge) / 5.0;
                out[167] = f32::from(uw.score_points) / 15.0;
                out[175] = f32::from(hex_distance(rp.pos.coord, state.explorer.pos.coord)) / 6.0;
            } else {
                out[163] = f32::from(uw.rival_dir_right);
                out[167] = f32::from(uw.rival_slot) / 3.0;
                out[175] = f32::from(uw.lead_streak) / 3.0;
            }
        }
        ArchetypeState::PatronTour(pt) => {
            let playmat = state.config.common.board.playmat_spec();
            let (ray, _) =
                sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge, playmat);
            let in_sight = is_on_sightline(
                &state.board,
                pt.patron.pos.coord,
                pt.patron_edge,
                state.explorer.pos.coord,
                playmat,
            )
            .is_some();
            out[160] = f32::from(pt.patron.pos.coord.q) / 6.0;
            out[161] = f32::from(pt.patron.pos.coord.r) / 6.0;
            out[162] = f32::from(pt.patron_edge) / 5.0;
            out[163] = f32::from(pt.points) / 16.0;
            out[164] = pt.commissions.iter().filter(|c| c.is_some()).count() as f32 / 3.0;
            out[165] = f32::from(pt.banked_this_turn);
            out[166] = f32::from(pt.patron_locked_this_turn);
            out[167] = f32::from(pt.patron_command_moved_this_turn);
            out[168] = f32::from(hex_distance(pt.patron.pos.coord, state.explorer.pos.coord)) / 6.0;
            out[169] = f32::from(in_sight);
            out[170] = ray.len() as f32 / 6.0;
            out[171] = f32::from(pt.taste_persona.is_some());
            out[172] = pt.banked_commissions.len() as f32 / 10.0;
            out[173] = pt.restless_burns as f32 / 4.0;
        }
    }
}

/// Audit Loop 7 `[CRITICAL-1]`: writes per-archetype spatial scalars strictly into verified
/// permanently-zero `poison_mask` slots `out[144..152]` without ever touching `out[192..208]`.
pub(super) fn write_state_spatial_scalars(state: &SoloState, out: &mut [f32; STATE_DIM]) {
    let playmat = state.config.common.board.playmat_spec();
    match (&state.config.archetype, &state.mode) {
        (_, ArchetypeState::UsurpersWake(uw)) if uw.rival_pawn.is_some() => {
            if let Some(rp) = uw.rival_pawn {
                let (ray, _) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge, playmat);
                let in_spot = is_on_sightline(
                    &state.board,
                    rp.pos.coord,
                    uw.rival_edge,
                    state.explorer.pos.coord,
                    playmat,
                )
                .is_some();
                let fwd = lablife_rules::graph::resolve_outer_neighbor(
                    rp.pos.coord,
                    uw.rival_edge,
                    playmat,
                )
                .0;
                let open_mask = uw
                    .slots
                    .iter()
                    .flatten()
                    .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
                out[144] = f32::from(rp.pos.coord.q) / 6.0;
                out[145] = f32::from(rp.pos.coord.r) / 6.0;
                out[146] = f32::from(in_spot);
                out[147] = ray.len() as f32 / 6.0;
                out[148] =
                    f32::from(!state.board.contains_key(&fwd) || fwd == state.explorer.pos.coord);
                out[149] = f32::from(
                    state
                        .board
                        .get(&fwd)
                        .is_some_and(|p| (state.card(p.card_id).power_mask() & open_mask) != 0),
                );
                out[150] = f32::from(uw.rival_edge_locked_this_turn);
                out[151] = f32::from(uw.rival_command_moved_this_turn);
            }
        }
        (_, ArchetypeState::PatronTour(pt)) => {
            if let Some((nray, _)) =
                predict_next_sightline_ray_with_overlay(state, BoardOverlay2::None)
            {
                out[144] = nray.len() as f32 / 6.0;
            }
            let taste_m = causal_persona_target_mask(state);
            let taste_slots = pt
                .commissions
                .iter()
                .flatten()
                .filter(|&&cid| (state.card(cid).power_mask() & taste_m) != 0)
                .count();
            out[145] = taste_slots as f32 / 3.0;
            out[146] = (pt.diva_selfies as f32 / 4.0).clamp(0.0, 1.0);
            let exp_beam = is_on_sightline(
                &state.board,
                state.explorer.pos.coord,
                explorer_sightline_edge(state.explorer),
                pt.patron.pos.coord,
                playmat,
            )
            .is_some();
            out[147] = f32::from(exp_beam);
        }
        (_, ArchetypeState::ShadowHunt(sh)) => {
            let in_gaze = sh.hunters.iter().any(|h| {
                !h.stunned
                    && is_on_sightline(
                        &state.board,
                        h.pos.pos.coord,
                        h.gaze_edge,
                        state.explorer.pos.coord,
                        playmat,
                    )
                    .is_some()
            });
            out[144] = f32::from(in_gaze);
            out[145] = f32::from(sh.dared_this_turn);
            if matches!(
                state.config.archetype,
                SoloArchetypeConfig::ShadowHunt {
                    stalker_stun_on_match: true,
                    ..
                }
            ) && let Some(sp) = sh.stalker_persona
            {
                let sp_m = state.card(sp).power_mask();
                let matching = sh
                    .goals
                    .iter()
                    .flatten()
                    .filter(|&&gid| (state.card(gid).power_mask() & sp_m) != 0)
                    .count();
                out[146] = matching as f32 / 3.0;
            }
        }
        _ => {}
    }
}

/// Carbon High `[CRITICAL-B2]` + `[solo-v7b]` Point #1: exposes un-clamped `PatronTour` Panorama
/// score (`0..=5`), live `CHARM + Sightline` points, Diva Selfie forward threat, and depth-1
/// `STATE_DIM[151..156]` Sightline points + portal-BFS.
pub(super) fn write_state_patron_sightline_extras(
    state: &SoloState,
    pos_mask: u16,
    fwd: &LookaheadOutlook,
    rev: &LookaheadOutlook,
    out: &mut [f32; STATE_DIM],
) {
    let (
        SoloArchetypeConfig::PatronTour {
            scoring,
            taste_bonus_pts,
            diva_selfie,
            ..
        },
        ArchetypeState::PatronTour(pt),
    ) = (&state.config.archetype, &state.mode)
    else {
        return;
    };

    out[148] = f32::from(fwd.score_hits.max(rev.score_hits).min(5)) / 5.0;
    let charm_ready = match state.phase {
        SoloPhase::ChoosePower { played_card_id, .. } => {
            card_can_invoke_live_charm(state, played_card_id)
        }
        SoloPhase::ResolvePower { power, .. } => {
            is_power_live(state, Power::Charm)
                && matches!(
                    power,
                    Power::Charm | Power::Faith | Power::Wit | Power::Lust
                )
        }
        SoloPhase::ChooseLead
        | SoloPhase::ChooseTurnOrder
        | SoloPhase::PlayCard { .. }
        | SoloPhase::Move { .. }
        | SoloPhase::ChooseSwapGoal { .. }
        | SoloPhase::ChooseLuckDiscard { .. }
        | SoloPhase::GameOver { .. } => false,
    };
    if charm_ready {
        out[149] = f32::from(patron_best_charm_reachable_pts(
            state,
            BoardOverlay2::None,
            pos_mask,
            fwd,
        )) / 5.0;
    }
    let playmat = state.config.common.board.playmat_spec();
    let fwd_c =
        lablife_rules::graph::resolve_outer_neighbor(pt.patron.pos.coord, pt.patron_edge, playmat)
            .0;
    let diva_threat = *diva_selfie
        && !pt.patron_locked_this_turn
        && !pt.patron_command_moved_this_turn
        && !state.is_sanctuary_active()
        && fwd_c != state.explorer.pos.coord
        && state
            .board
            .get(&fwd_c)
            .is_some_and(|p| (state.card(p.card_id).power_mask() & pos_mask) != 0);
    out[150] = f32::from(diva_threat);

    let pc = pt.patron.pos.coord;
    let exp_c = state.explorer.pos.coord;
    let (curr_ray, _) = sightline_ray(&state.board, pc, pt.patron_edge, playmat);
    let (curr_pts, curr_bfs) = patron_ray_best_pts_and_bfs(
        state,
        pt,
        *scoring,
        *taste_bonus_pts,
        pos_mask,
        curr_ray.as_slice(),
        None,
    );
    out[151] = f32::from(curr_pts) / 5.0;
    out[152] = curr_bfs.map_or(0.0, |d| 1.0 / (1.0 + f32::from(d)));

    if let Some((next_ray, _)) = predict_next_sightline_ray_with_overlay(state, BoardOverlay2::None)
    {
        let skip = diva_threat.then_some(fwd_c);
        let (next_pts, next_bfs) = patron_ray_best_pts_and_bfs(
            state,
            pt,
            *scoring,
            *taste_bonus_pts,
            pos_mask,
            next_ray.as_slice(),
            skip,
        );
        out[153] = f32::from(next_pts) / 5.0;
        out[154] = next_bfs.map_or(0.0, |d| 1.0 / (1.0 + f32::from(d)));
    }

    if is_power_live(state, Power::Charm) {
        let mut best_charm_pts = 0u8;
        let patron_mask = state
            .board
            .get(&pc)
            .map_or(0u16, |p| state.card(p.card_id).power_mask());
        for e in ALL_EDGES {
            let (eray, _) = sightline_ray(&state.board, pc, e, playmat);
            for (ri, &c) in eray.as_slice().iter().enumerate() {
                let Some(p) = state.board.get(&c) else {
                    continue;
                };
                let cm = state.card(p.card_id).power_mask();
                if (cm & pos_mask) == 0 {
                    continue;
                }
                let pts = patron_commission_pts_at_dist(
                    state,
                    pt,
                    *scoring,
                    *taste_bonus_pts,
                    patron_mask,
                    cm,
                    (ri + 1) as u8,
                );
                if pts > best_charm_pts
                    && board_bfs_portal_dist(state, exp_c, c).is_some_and(|d| d <= 5)
                {
                    best_charm_pts = pts;
                }
            }
        }
        out[155] = f32::from(best_charm_pts) / 5.0;
    }
}

/// Populates archetype-specific lookahead, urgency, and BFS features in `out[364..380]` (plus
/// `OtherYou` synergy/mentor flags).
pub(super) fn write_state_mode_tail(
    state: &SoloState,
    active_actor: SoloActor,
    pos_mask: u16,
    sec_mask: u16,
    anchors: &[HexCoord],
    out: &mut [f32; STATE_DIM],
) {
    match (&state.config.archetype, &state.mode) {
        (_, ArchetypeState::OtherYou(oy)) => {
            let (other_actor, other_exp, other_mask, other_nav) =
                if matches!(active_actor, SoloActor::Partner) {
                    (
                        SoloActor::Primary,
                        state.explorer,
                        pos_mask,
                        Some(oy.partner.pos.coord),
                    )
                } else {
                    (
                        SoloActor::Partner,
                        oy.partner,
                        sec_mask,
                        Some(state.explorer.pos.coord),
                    )
                };
            let p_out = compute_5step_outlook_tracked(
                state,
                other_actor,
                other_exp,
                BoardOverlay2::None,
                other_mask,
                0,
                anchors,
                other_nav,
                None,
            );
            write_outlook_slice(&mut out[364..372], p_out);
            let mut p_flip = other_exp;
            p_flip.facing = p_flip.facing.flip();
            let p_rev = compute_5step_outlook_tracked(
                state,
                other_actor,
                p_flip,
                BoardOverlay2::None,
                other_mask,
                0,
                anchors,
                other_nav,
                None,
            );
            write_outlook_slice(&mut out[372..380], p_rev);
            // Wave-2 / Wave-3 OtherYou flags (Wave-2 mentor/spent emit 0.0 for solo-v5 parity!):
            out[355] = f32::from(oy.swapped_goals_this_turn);
            out[371] = f32::from(oy.hit_a_this_turn);
            out[379] = f32::from(oy.hit_b_this_turn);
            if let Some(mp) = oy.mentor_persona {
                for p in state.card(mp).powers {
                    out[144 + p.index()] = 1.0;
                }
            }
            let playmat = state.config.common.board.playmat_spec();
            let bonus_triggered =
                oy.mentor_triggered_this_turn || oy.eye_contact_triggered_this_turn;
            if oy.spent_a || oy.spent_b || bonus_triggered {
                out[363] = f32::from(oy.spent_a) * 0.5
                    + f32::from(oy.spent_b) * 0.25
                    + f32::from(bonus_triggered) * 0.125;
            }
            // Audit Loop 7 `[CRITICAL-1]`: write `OtherYou` synergy flags into permanently-zero
            // `poison_hits` slots `out[350, 358, 366]` without clobbering `sec_mask` (`[192..208]`)!
            let a_sees_b = is_on_sightline(
                &state.board,
                state.explorer.pos.coord,
                explorer_sightline_edge(state.explorer),
                oy.partner.pos.coord,
                playmat,
            )
            .is_some();
            let b_sees_a = is_on_sightline(
                &state.board,
                oy.partner.pos.coord,
                explorer_sightline_edge(oy.partner),
                state.explorer.pos.coord,
                playmat,
            )
            .is_some();
            out[350] = f32::from(bonus_triggered);
            out[358] = f32::from(a_sees_b || b_sees_a);
            out[366] = f32::from(a_sees_b && b_sees_a);
        }
        (_, ArchetypeState::UsurpersWake(uw)) => {
            // [364..380]: per-power market slot urgency (on-maze weights Obsessed at 1.0;
            // off-board weights rival_slot at 1.0 for bit-identical Wave-2 parity!).
            let pers_mask = uw
                .usurper_persona
                .map_or(0u16, |p| state.card(p).power_mask());
            for (i, slot) in uw.slots.iter().enumerate() {
                if let Some(cid) = slot {
                    let w = if uw.rival_pawn.is_some() {
                        if uw.protected_this_turn[i] {
                            0.15
                        } else if pers_mask != 0 && (state.card(*cid).power_mask() & pers_mask) != 0
                        {
                            1.0
                        } else {
                            0.5
                        }
                    } else if i == uw.rival_slot as usize {
                        1.0
                    } else if uw.protected_this_turn[i] {
                        0.15
                    } else {
                        0.5
                    };
                    for p in state.card(*cid).powers {
                        out[364 + p.index()] += w;
                    }
                }
            }
        }
        (_, ArchetypeState::ShadowHunt(sh)) => {
            if let Some(h0) = sh.hunters.first() {
                let h_out = compute_5step_outlook_tracked(
                    state,
                    SoloActor::Hunter(0),
                    h0.pos,
                    BoardOverlay2::None,
                    0,
                    0,
                    &[state.explorer.pos.coord],
                    Some(state.explorer.pos.coord),
                    None,
                );
                write_outlook_slice(&mut out[364..372], h_out);
                out[372] = 1.0 / (1.0 + f32::from(h_out.min_nav_dist));
                out[373] = board_bfs_portal_dist(state, h0.pos.pos.coord, state.explorer.pos.coord)
                    .map_or(0.0, |d| 1.0 / (1.0 + f32::from(d)));
                // Wave-2 `TheGaze` & `StayPutStun1` observable Hunter state!
                out[374] = f32::from(h0.gaze_edge) / 5.0;
                out[375] = f32::from(h0.stunned);
                out[376] = f32::from(h0.gaze_locked_this_turn);
                out[377] = f32::from(
                    is_on_sightline(
                        &state.board,
                        h0.pos.pos.coord,
                        h0.gaze_edge,
                        state.explorer.pos.coord,
                        state.config.common.board.playmat_spec(),
                    )
                    .is_some(),
                );
            }
            if let Some(h1) = sh.hunters.get(1) {
                out[378] = f32::from(h1.gaze_edge) / 5.0;
                out[379] = f32::from(h1.stunned);
            }
        }
        (
            SoloArchetypeConfig::PatronTour {
                taste_bonus_pts, ..
            },
            ArchetypeState::PatronTour(pt),
        ) => {
            // [364..380]: per-power Commission urgency weighted by Sightline & Taste Persona!
            let (ray, _) = sightline_ray(
                &state.board,
                pt.patron.pos.coord,
                pt.patron_edge,
                state.config.common.board.playmat_spec(),
            );
            let mut ray_mask = 0u16;
            for &c in ray.as_slice() {
                if let Some(p) = state.board.get(&c) {
                    ray_mask |= state.card(p.card_id).power_mask();
                }
            }
            let taste_mask = pt
                .taste_persona
                .map_or(0u16, |tp| state.card(tp).power_mask());
            for cid in pt.commissions.iter().flatten() {
                let c_mask = state.card(*cid).power_mask();
                let is_taste = (c_mask & taste_mask) != 0;
                let w = if is_taste {
                    0.5 + 0.3 * f32::from(*taste_bonus_pts)
                } else {
                    0.5
                } + if (c_mask & ray_mask) != 0 { 0.2 } else { 0.0 };
                for p in state.card(*cid).powers {
                    out[364 + p.index()] += w;
                }
            }
        }
        _ => {}
    }
}
