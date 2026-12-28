use crate::encoder::ctx::HexFootprint;
use crate::encoder::masks::{observable_target_masks, primary_nav_target};
use crate::encoder::outlook::{
    coord_is_end_of_move_safe, evaluate_pawn_sightline_at, LookaheadOutlook,
};
use crate::encoder::outlook_entry::score_entered_coord;
use lablife_rules::graph::{
    resolve_outer_neighbor, step_explorer_with_overlay2, BoardOverlay2, StepOutcome,
};
use lablife_rules::hex::{hex_distance, ALL_EDGES};
use lablife_rules::types::{ExplorerState, Facing, HexCoord, Portal};
use lablife_solo::board::{
    explorer_sightline_edge, is_on_sightline, is_on_sightline_with_overlay, sightline_ray,
};
use lablife_solo::config::{OtherYouSynergy, SoloArchetypeConfig, TwinCollisionRule};
use lablife_solo::engine::get_actor_explorer;
use lablife_solo::modes::objective_anchors;
use lablife_solo::types::{ArchetypeState, SoloActor, SoloPhase, SoloState};

/// Zero-alloc bounded `max_depth`-step path lookahead using `step_explorer_with_overlay2` with
/// optional coordinate footprint tracking so untouched overlays skip DFS bit-identically!
#[allow(clippy::too_many_arguments)]
pub(super) fn compute_nstep_outlook_tracked(
    state: &SoloState,
    actor: SoloActor,
    start: ExplorerState,
    max_depth: u8,
    overlay: BoardOverlay2,
    pos_mask: u16,
    poison_mask: u16,
    anchors: &[HexCoord],
    nav_target: Option<HexCoord>,
    mut footprint: Option<&mut HexFootprint>,
) -> LookaheadOutlook {
    let playmat = state.config.common.board.playmat_spec();
    // Record Sightline ray + first empty extension in footprint so ray-bridging placements
    // ALWAYS re-run overlaid Sightline evaluation (exact bit-for-bit parity!).
    if let Some(fp) = footprint.as_deref_mut() {
        let record_ray_fp = |fp: &mut HexFootprint, origin: HexCoord, edge: u8| {
            let (ray, ext) = sightline_ray(&state.board, origin, edge, playmat);
            if ray.len() >= 8 {
                fp.overflow = true;
            }
            for &c in ray.as_slice() {
                fp.record(c);
            }
            if let Some(ec) = ext {
                fp.record(ec);
            }
        };
        match (&state.config.archetype, &state.mode) {
            (_, ArchetypeState::PatronTour(pt)) => {
                record_ray_fp(fp, pt.patron.pos.coord, pt.patron_edge);
            }
            (
                SoloArchetypeConfig::UsurpersWake {
                    auditor_spotlight: true,
                    ..
                },
                ArchetypeState::UsurpersWake(uw),
            ) => {
                if let Some(rp) = uw.rival_pawn {
                    record_ray_fp(fp, rp.pos.coord, uw.rival_edge);
                }
            }
            (
                SoloArchetypeConfig::ShadowHunt {
                    gaze_dare: true, ..
                },
                ArchetypeState::ShadowHunt(sh),
            ) => {
                for h in &sh.hunters {
                    if !h.stunned {
                        record_ray_fp(fp, h.pos.pos.coord, h.gaze_edge);
                    }
                }
            }
            (
                SoloArchetypeConfig::TheOtherYou {
                    synergy: OtherYouSynergy::TwinSightline,
                    ..
                },
                ArchetypeState::OtherYou(oy),
            ) => {
                let other_c = if matches!(actor, SoloActor::Partner) {
                    state.explorer.pos.coord
                } else {
                    oy.partner.pos.coord
                };
                fp.record(other_c);
                for e in ALL_EDGES {
                    record_ray_fp(fp, other_c, e);
                }
            }
            _ => {}
        }
    }
    let exp_c = state.explorer.pos.coord;
    let is_commanded_npc = matches!(
        actor,
        SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron
    );
    let mut out = LookaheadOutlook {
        min_nav_dist: nav_target.map_or(0, |t| hex_distance(start.pos.coord, t)),
        min_pawn_ray_exp_dist: 6,
        max_dist_from_explorer: hex_distance(start.pos.coord, exp_c),
        ..LookaheadOutlook::default()
    };
    let record_terminal = |term_exp: ExplorerState, out: &mut LookaheadOutlook| {
        let coord = term_exp.pos.coord;
        if is_commanded_npc {
            out.max_dist_from_explorer =
                out.max_dist_from_explorer.max(hex_distance(coord, exp_c));
            if coord == exp_c {
                out.hits_explorer = true;
            }
            match (&state.mode, actor) {
                (ArchetypeState::PatronTour(pt), SoloActor::Patron) => {
                    let (pts, rlen, md, _) =
                        evaluate_pawn_sightline_at(state, actor, coord, pt.patron_edge, pos_mask);
                    out.best_pawn_sight_pts = out.best_pawn_sight_pts.max(pts);
                    out.best_pawn_ray_len = out.best_pawn_ray_len.max(rlen);
                    out.min_pawn_ray_exp_dist = out.min_pawn_ray_exp_dist.min(md);
                }
                (ArchetypeState::UsurpersWake(uw), SoloActor::Rival) => {
                    let (hits, rlen, md, stall) =
                        evaluate_pawn_sightline_at(state, actor, coord, uw.rival_edge, pos_mask);
                    out.best_pawn_sight_pts = out.best_pawn_sight_pts.max(hits);
                    out.best_pawn_ray_len = out.best_pawn_ray_len.max(rlen);
                    out.min_pawn_ray_exp_dist = out.min_pawn_ray_exp_dist.min(md);
                    if is_on_sightline(&state.board, coord, uw.rival_edge, exp_c, playmat).is_none()
                    {
                        out.can_end_safe = true;
                    }
                    if stall {
                        out.can_stall_rival_fwd = true;
                    }
                }
                _ => {}
            }
        } else {
            if coord_is_end_of_move_safe(state, actor, coord) {
                out.can_end_safe = true;
            }
            if let (
                SoloArchetypeConfig::TheOtherYou { synergy, .. },
                ArchetypeState::OtherYou(oy),
            ) = (&state.config.archetype, &state.mode)
            {
                let other_exp = if matches!(actor, SoloActor::Partner) {
                    state.explorer
                } else {
                    oy.partner
                };
                let other_c = other_exp.pos.coord;
                let in_syn = match synergy {
                    OtherYouSynergy::HarmonicOrbit
                    | OtherYouSynergy::CrossTwinResonance
                    | OtherYouSynergy::BandEcho => (2..=3).contains(&hex_distance(coord, other_c)),
                    OtherYouSynergy::TwinSightline => {
                        let playmat = state.config.common.board.playmat_spec();
                        is_on_sightline_with_overlay(
                            &state.board,
                            coord,
                            explorer_sightline_edge(term_exp),
                            other_c,
                            overlay,
                            playmat,
                        )
                        .is_some()
                            || is_on_sightline_with_overlay(
                                &state.board,
                                other_c,
                                explorer_sightline_edge(other_exp),
                                coord,
                                overlay,
                                playmat,
                            )
                            .is_some()
                    }
                    OtherYouSynergy::None | OtherYouSynergy::InHarmony => false,
                };
                if in_syn {
                    out.lands_harmonic_orbit = true;
                }
            }
        }
    };

    let mut stack = [(start, 0u8, 0u8, 0u8); 24];
    stack[0] = (start, 0, 0, 0);
    let mut sp = 1usize;
    let mut expanded = 0u8;

    while sp > 0 && expanded < 28 {
        sp -= 1;
        expanded += 1;
        let (exp, depth, hits, pois) = stack[sp];
        out.max_safe_steps = out.max_safe_steps.max(depth);
        out.score_hits = out.score_hits.max(hits);
        out.poison_hits = out.poison_hits.max(pois);
        if depth >= max_depth {
            record_terminal(exp, &mut out);
            continue;
        }
        if let Some(fp) = footprint.as_deref_mut() {
            fp.record(exp.pos.coord);
            if exp.pos.portal == Portal::Outer && exp.facing == Facing::Out {
                let (nc, _) = resolve_outer_neighbor(exp.pos.coord, exp.pos.world_edge, playmat);
                fp.record(nc);
            }
        }
        match step_explorer_with_overlay2(&state.board, &state.cards, exp, playmat, overlay, None) {
            StepOutcome::DeadEnd => {
                out.hits_dead_end = true;
                let mut flipped_exp = exp;
                flipped_exp.facing = flipped_exp.facing.flip();
                record_terminal(flipped_exp, &mut out);
            }
            StepOutcome::Void => {
                out.hits_void = true;
                let mut flipped_exp = exp;
                flipped_exp.facing = flipped_exp.facing.flip();
                record_terminal(flipped_exp, &mut out);
            }
            StepOutcome::Move {
                next,
                entered_coord,
            } => {
                if is_commanded_npc && entered_coord == Some(exp_c) {
                    out.hits_explorer = true;
                }
                let (nh, np) = score_entered_coord(
                    state,
                    actor,
                    next,
                    overlay,
                    entered_coord,
                    start.pos.coord,
                    pos_mask,
                    poison_mask,
                    anchors,
                    nav_target,
                    &mut out,
                );
                if sp < stack.len() {
                    stack[sp] = (
                        next,
                        depth + 1,
                        hits.saturating_add(nh),
                        pois.saturating_add(np),
                    );
                    sp += 1;
                }
            }
            StepOutcome::Choice { options } => {
                for opt in options {
                    if is_commanded_npc && opt.entered_coord == Some(exp_c) {
                        out.hits_explorer = true;
                    }
                    let (nh, np) = score_entered_coord(
                        state,
                        actor,
                        opt.next,
                        overlay,
                        opt.entered_coord,
                        start.pos.coord,
                        pos_mask,
                        poison_mask,
                        anchors,
                        nav_target,
                        &mut out,
                    );
                    if sp < stack.len() {
                        stack[sp] = (
                            opt.next,
                            depth + 1,
                            hits.saturating_add(nh),
                            pois.saturating_add(np),
                        );
                        sp += 1;
                    }
                }
            }
        }
    }
    out
}

/// Zero-alloc bounded 5-step path lookahead wrapper (used by state & overlay encoders).
#[allow(clippy::too_many_arguments)]
pub(super) fn compute_5step_outlook_tracked(
    state: &SoloState,
    actor: SoloActor,
    start: ExplorerState,
    overlay: BoardOverlay2,
    pos_mask: u16,
    poison_mask: u16,
    anchors: &[HexCoord],
    nav_target: Option<HexCoord>,
    footprint: Option<&mut HexFootprint>,
) -> LookaheadOutlook {
    compute_nstep_outlook_tracked(
        state,
        actor,
        start,
        5,
        overlay,
        pos_mask,
        poison_mask,
        anchors,
        nav_target,
        footprint,
    )
}

/// Fast zero-clone fork-branch scorer shared by `greedy_action_score` and `fast_rollout` (`[HIGH-5]`),
/// replacing 100%-tied `s0 == s1` 1-step fork evaluation!
pub(crate) fn quick_step_branch_score(state: &SoloState, branch: Option<Portal>) -> f32 {
    let SoloPhase::Move {
        actor,
        steps_remaining,
        start_coord,
        entered_other_hex_this_move,
        ..
    } = state.phase
    else {
        return 0.0;
    };
    let step_exp = get_actor_explorer(state, actor);
    let playmat = state.config.common.board.playmat_spec();
    let next_exp = match step_explorer_with_overlay2(
        &state.board,
        &state.cards,
        step_exp,
        playmat,
        BoardOverlay2::None,
        None,
    ) {
        StepOutcome::Choice { options } => {
            if branch == Some(options[1].branch) {
                options[1].next
            } else {
                options[0].next
            }
        }
        StepOutcome::Move { next, .. } => next,
        StepOutcome::DeadEnd => return -0.35,
        StepOutcome::Void => return -0.25,
    };
    let (pos_mask, poison_mask, sec_mask) = observable_target_masks(state);
    let (actor_pos, actor_poison) = match actor {
        SoloActor::Primary => (pos_mask, poison_mask),
        SoloActor::Partner => (sec_mask, 0),
        SoloActor::Patron | SoloActor::Rival => (pos_mask, 0),
        SoloActor::Hunter(_) => (0, 0),
    };
    let anchors = objective_anchors(state);
    let nav_target = if let ArchetypeState::OtherYou(oy) = &state.mode {
        match actor {
            SoloActor::Primary => Some(oy.partner.pos.coord),
            SoloActor::Partner => Some(state.explorer.pos.coord),
            SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => primary_nav_target(state),
        }
    } else {
        primary_nav_target(state)
    };
    let rem = steps_remaining.saturating_sub(1);
    let o = compute_nstep_outlook_tracked(
        state,
        actor,
        next_exp,
        rem,
        BoardOverlay2::None,
        actor_pos,
        actor_poison,
        &anchors,
        nav_target,
        None,
    );
    match actor {
        SoloActor::Hunter(_) => {
            let mut s = f32::from(o.max_dist_from_explorer) * 0.14;
            if o.hits_explorer {
                s -= 0.45;
            }
            if !o.hits_dead_end && !o.hits_void {
                s += 0.04;
            }
            s
        }
        SoloActor::Patron => {
            let mut s = f32::from(o.best_pawn_sight_pts) * 0.14
                + f32::from(o.best_pawn_ray_len) * 0.03
                - f32::from(o.min_pawn_ray_exp_dist) * 0.025;
            if o.hits_explorer {
                s -= 0.12;
            }
            s
        }
        SoloActor::Rival => {
            let mut s = 0.0f32;
            if !state.turn_moved {
                s += f32::from(o.best_pawn_sight_pts) * 0.10;
            }
            if o.can_end_safe {
                s += 0.16;
            }
            if o.can_stall_rival_fwd {
                s += 0.10;
            }
            if o.hits_explorer {
                s -= 0.25;
            }
            s
        }
        SoloActor::Primary | SoloActor::Partner => {
            let mut s = f32::from(o.score_hits) * 0.28 - f32::from(o.poison_hits) * 0.35;
            let exited = entered_other_hex_this_move
                || o.leaves_start
                || next_exp.pos.coord != start_coord;
            if exited {
                let idle = if matches!(actor, SoloActor::Partner) {
                    state.partner_idle_turns
                } else {
                    state.primary_idle_turns
                };
                s += if state.config.common.restless_labyrinth && idle >= 1 {
                    0.32
                } else {
                    0.12
                };
            } else if state.config.common.restless_labyrinth {
                s -= 0.22;
            }
            if o.can_end_safe {
                s += 0.18;
            } else {
                s -= 0.24;
            }
            if o.lands_harmonic_orbit {
                s += 0.10;
            }
            if o.best_pawn_sight_pts > 0 {
                s += 0.22 * f32::from(o.best_pawn_sight_pts);
            }
            if o.hits_dead_end {
                s -= 0.06;
            }
            if o.hits_void {
                s -= 0.04;
            }
            s += f32::from(o.max_safe_steps) * 0.025;
            if let Some(t) = nav_target {
                let mut d_start = hex_distance(step_exp.pos.coord, t);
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
                    d_start = d_start.max(2);
                }
                s += f32::from(d_start - o.min_nav_dist) * 0.06;
            }
            s
        }
    }
}
