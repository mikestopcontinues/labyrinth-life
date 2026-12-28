use crate::encoder::action::encode_actor_scalar;
use crate::encoder::ctx::SoloActionEncodeCtx;
use crate::encoder::geom::{board_bfs_portal_dist, patron_commission_pts_at_dist};
use crate::encoder::outlook::write_outlook_slice;
use crate::encoder::outlook_sim::{compute_5step_outlook_tracked, compute_nstep_outlook_tracked};
use crate::encoder::ACTION_DIM;
use lablife_rules::graph::{step_explorer_with_overlay2, BoardOverlay2, StepOutcome};
use lablife_rules::hex::hex_distance;
use lablife_rules::types::{CardId, Facing, Portal, Power};
use lablife_solo::board::{explorer_sightline_edge, is_on_sightline, sightline_ray};
use lablife_solo::config::{
    PatronScoring, SoloArchetypeConfig, TwinCollisionRule, UsurperObsession,
};
use lablife_solo::engine::{get_actor_explorer, is_power_live};
use lablife_solo::types::{ArchetypeState, SoloActor, SoloPhase, SoloState};

pub(super) fn encode_step_move(
    out: &mut [f32; ACTION_DIM],
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    branch: Option<Portal>,
) {
    let pos_mask = ctx.pos_mask;
    let poison_mask = ctx.poison_mask;
    let sec_mask = ctx.sec_mask;
    let anchors = &ctx.anchors;
    let nav_target = ctx.nav_target;

    out[7] = 1.0;
    out[32] = branch.map_or(0.0, |b| b as u8 as f32 + 1.0) / 3.0;
    let (move_actor, step_exp, actor_pos, actor_poison, rem_steps, start_coord, entered_other) =
        if let SoloPhase::Move {
            actor,
            steps_remaining,
            start_coord,
            entered_other_hex_this_move,
            ..
        } = state.phase
        {
            let exp = get_actor_explorer(state, actor);
            let (pm, zm) = match actor {
                SoloActor::Primary => (pos_mask, poison_mask),
                SoloActor::Partner => (sec_mask, 0),
                SoloActor::Patron | SoloActor::Rival => (pos_mask, 0),
                SoloActor::Hunter(_) => (0, 0),
            };
            (
                actor,
                exp,
                pm,
                zm,
                steps_remaining.saturating_sub(1),
                start_coord,
                entered_other_hex_this_move,
            )
        } else {
            (
                SoloActor::Primary,
                state.explorer,
                pos_mask,
                poison_mask,
                4,
                state.explorer.pos.coord,
                false,
            )
        };
    out[33] = encode_actor_scalar(move_actor);
    let playmat = state.config.common.board.playmat_spec();
    match step_explorer_with_overlay2(
        &state.board,
        &state.cards,
        step_exp,
        playmat,
        BoardOverlay2::None,
        None,
    ) {
        StepOutcome::DeadEnd => out[80] = -1.0,
        StepOutcome::Void => out[81] = 1.0,
        StepOutcome::Move {
            next,
            entered_coord,
        } => {
            if matches!(move_actor, SoloActor::Hunter(_)) {
                out[85] = f32::from(hex_distance(next.pos.coord, state.explorer.pos.coord)) / 6.0;
            }
            if let Some(ec) = entered_coord
                && let Some(p) = state.board.get(&ec)
            {
                let cm = state.card(p.card_id).power_mask();
                out[82] = 1.0;
                out[83] = f32::from((cm & actor_pos) != 0);
                out[84] = f32::from((cm & actor_poison) != 0);
            }
        }
        StepOutcome::Choice { options } => {
            let opt = if branch == Some(options[1].branch) {
                options[1]
            } else {
                options[0]
            };
            let move_nav = if let ArchetypeState::OtherYou(oy) = &state.mode {
                match move_actor {
                    SoloActor::Primary => Some(oy.partner.pos.coord),
                    SoloActor::Partner => Some(state.explorer.pos.coord),
                    SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => nav_target,
                }
            } else {
                nav_target
            };
            // `[CRITICAL-3]` Exact `rem_steps` bounded lookahead (fixes Step 3/4 Restless
            // blindness + `Patron`/`Rival`/`Hunter` `COMMAND` branch differentiation!).
            let after_step = compute_nstep_outlook_tracked(
                state,
                move_actor,
                opt.next,
                rem_steps,
                BoardOverlay2::None,
                actor_pos,
                actor_poison,
                anchors,
                move_nav,
                None,
            );
            write_outlook_slice(&mut out[96..104], after_step);
            out[73] = move_nav.map_or(0.0, |t| {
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
                f32::from(d_start - after_step.min_nav_dist) / 4.0
            });
            match move_actor {
                SoloActor::Patron => {
                    out[83] = f32::from(after_step.best_pawn_sight_pts) / 5.0;
                    out[84] = f32::from(after_step.best_pawn_ray_len) / 6.0;
                    out[85] = f32::from(after_step.min_pawn_ray_exp_dist) / 6.0;
                }
                SoloActor::Rival => {
                    out[83] = if state.turn_moved {
                        0.0
                    } else {
                        f32::from(after_step.best_pawn_sight_pts) / 3.0
                    };
                    out[84] = f32::from(after_step.can_end_safe);
                    out[85] = f32::from(after_step.can_stall_rival_fwd);
                }
                SoloActor::Hunter(_) => {
                    out[84] = if after_step.hits_explorer { -1.0 } else { 0.0 };
                    out[85] = f32::from(after_step.max_dist_from_explorer) / 6.0;
                }
                SoloActor::Primary | SoloActor::Partner => {
                    let exited = entered_other
                        || after_step.leaves_start
                        || opt.next.pos.coord != start_coord;
                    if state.config.common.restless_labyrinth && !exited {
                        let idle = if matches!(move_actor, SoloActor::Partner) {
                            state.partner_idle_turns
                        } else {
                            state.primary_idle_turns
                        };
                        out[86] = if idle >= 1 { 1.0 } else { 0.5 };
                    }
                    out[87] = f32::from(!after_step.can_end_safe);
                    out[88] = f32::from(after_step.lands_harmonic_orbit);
                }
            }
        }
    }
}

pub(super) fn encode_power_charm_pawn(
    out: &mut [f32; ACTION_DIM],
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    target: SoloActor,
    facing: Facing,
) {
    out[16] = 1.0;
    out[32] = facing as u8 as f32;
    out[33] = encode_actor_scalar(target);
    // Carbon High `[solo-v7b]` Point #5: expose Twin flip outlook & TwinSightline alignment!
    if let ArchetypeState::OtherYou(oy) = &state.mode {
        let (base_exp, tmask, other_exp, steps) = match target {
            SoloActor::Partner => {
                let s = if matches!(ctx.lead, SoloActor::Partner) {
                    5
                } else if let SoloArchetypeConfig::TheOtherYou { follow_steps, .. } =
                    state.config.archetype
                {
                    follow_steps.clamp(1, 5)
                } else {
                    5
                };
                (oy.partner, ctx.sec_mask, state.explorer, s)
            }
            SoloActor::Primary | SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {
                let s = if matches!(ctx.lead, SoloActor::Primary) {
                    5
                } else if let SoloArchetypeConfig::TheOtherYou { follow_steps, .. } =
                    state.config.archetype
                {
                    follow_steps.clamp(1, 5)
                } else {
                    5
                };
                (state.explorer, ctx.pos_mask, oy.partner, s)
            }
        };
        let mut next_exp = base_exp;
        next_exp.facing = facing;
        let ob = compute_nstep_outlook_tracked(
            state,
            target,
            base_exp,
            steps,
            BoardOverlay2::None,
            tmask,
            0,
            &ctx.anchors,
            Some(other_exp.pos.coord),
            None,
        );
        let on = compute_nstep_outlook_tracked(
            state,
            target,
            next_exp,
            steps,
            BoardOverlay2::None,
            tmask,
            0,
            &ctx.anchors,
            Some(other_exp.pos.coord),
            None,
        );
        out[80] = (f32::from(on.score_hits) - f32::from(ob.score_hits)) / 3.0;
        out[81] = f32::from(on.leaves_start) - f32::from(ob.leaves_start);
        out[82] = (f32::from(ob.poison_hits) - f32::from(on.poison_hits)) / 2.0;
        let aligns_sight = is_on_sightline(
            &state.board,
            next_exp.pos.coord,
            explorer_sightline_edge(next_exp),
            other_exp.pos.coord,
            state.config.common.board.playmat_spec(),
        )
        .is_some();
        out[83] = f32::from(aligns_sight);
    }
}

pub(super) fn encode_power_charm_hunter_dir(
    out: &mut [f32; ACTION_DIM],
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    hunter_idx: u8,
    edge: u8,
) {
    let pos_mask = ctx.pos_mask;
    let poison_mask = ctx.poison_mask;
    let anchors = &ctx.anchors;
    let nav_target = ctx.nav_target;

    out[16] = 1.0;
    out[32] = f32::from(hunter_idx);
    out[33] = f32::from(edge) / 5.0;
    let exp_c = state.explorer.pos.coord;
    let playmat = state.config.common.board.playmat_spec();
    match &state.mode {
        ArchetypeState::ShadowHunt(sh) => {
            if let Some(h) = sh.hunters.get(hunter_idx as usize) {
                let hc = h.pos.pos.coord;
                let fwd = lablife_rules::graph::resolve_outer_neighbor(hc, edge, playmat).0;
                let cur_d = hex_distance(hc, exp_c);
                let next_d = hex_distance(fwd, exp_c);
                out[80] = f32::from(next_d - cur_d) / 2.0;
                let (ray, _) = sightline_ray(&state.board, hc, edge, playmat);
                out[81] =
                    f32::from(is_on_sightline(&state.board, hc, edge, exp_c, playmat).is_some());
                let goal_hits = ray
                    .as_slice()
                    .iter()
                    .filter(|&&c| {
                        state
                            .board
                            .get(&c)
                            .is_some_and(|p| (state.card(p.card_id).power_mask() & pos_mask) != 0)
                    })
                    .count();
                out[82] = (goal_hits as f32 / 3.0).clamp(0.0, 1.0);
                out[83] = f32::from(!state.board.contains_key(&fwd));
            }
        }
        ArchetypeState::PatronTour(pt) => {
            let pc = pt.patron.pos.coord;
            let (scoring, taste_bonus_pts) = if let SoloArchetypeConfig::PatronTour {
                scoring,
                taste_bonus_pts,
                ..
            } = state.config.archetype
            {
                (scoring, taste_bonus_pts)
            } else {
                (PatronScoring::StrictSightline, 1)
            };
            let (ray, _) = sightline_ray(&state.board, pc, edge, playmat);
            let mut hits = 0usize;
            let mut best_enter_pts = 0u8;
            let mut best_bfs_pts = 0u8;
            let mut best_flip_pts = 0u8;
            let fwd_o = ctx.base_o.map_or_else(
                || {
                    compute_5step_outlook_tracked(
                        state,
                        SoloActor::Primary,
                        state.explorer,
                        BoardOverlay2::None,
                        pos_mask,
                        poison_mask,
                        anchors,
                        nav_target,
                        None,
                    )
                },
                |(o, _)| o,
            );
            let flip_o = if is_power_live(state, Power::Curiosity) {
                Some(ctx.base_flip.map_or_else(
                    || {
                        compute_5step_outlook_tracked(
                            state,
                            SoloActor::Primary,
                            ctx.lead_flip,
                            BoardOverlay2::None,
                            pos_mask,
                            poison_mask,
                            anchors,
                            nav_target,
                            None,
                        )
                    },
                    |(o, _)| o,
                ))
            } else {
                None
            };
            let patron_mask = state
                .board
                .get(&pc)
                .map_or(0u16, |p| state.card(p.card_id).power_mask());
            for (ri, &c) in ray.as_slice().iter().enumerate() {
                let dist = (ri + 1) as u8;
                let Some(p) = state.board.get(&c) else {
                    continue;
                };
                let cm = state.card(p.card_id).power_mask();
                if (cm & pos_mask) == 0 {
                    continue;
                }
                hits += 1;
                let c_best = patron_commission_pts_at_dist(
                    state,
                    pt,
                    scoring,
                    taste_bonus_pts,
                    patron_mask,
                    cm,
                    dist,
                );
                if fwd_o.enters(c) {
                    best_enter_pts = best_enter_pts.max(c_best);
                }
                if board_bfs_portal_dist(state, exp_c, c).is_some_and(|d| d <= 6) {
                    best_bfs_pts = best_bfs_pts.max(c_best);
                }
                if let Some(fo) = flip_o
                    && fo.enters(c)
                {
                    best_flip_pts = best_flip_pts.max(c_best);
                }
            }
            out[80] = (hits as f32 / 3.0).clamp(0.0, 1.0);
            out[81] = ray.len() as f32 / 6.0;
            out[82] = f32::from(best_enter_pts) / 5.0;
            out[83] = f32::from(best_bfs_pts) / 5.0;
            out[84] = f32::from(best_flip_pts) / 5.0;
        }
        ArchetypeState::UsurpersWake(uw) => {
            if let Some(rp) = uw.rival_pawn {
                let rc = rp.pos.coord;
                let fwd = lablife_rules::graph::resolve_outer_neighbor(rc, edge, playmat).0;
                let cur_d = hex_distance(rc, exp_c);
                let next_d = hex_distance(fwd, exp_c);
                out[80] = f32::from(next_d - cur_d) / 2.0;
                out[81] =
                    f32::from(is_on_sightline(&state.board, rc, edge, exp_c, playmat).is_some());
                let (ray, _) = sightline_ray(&state.board, rc, edge, playmat);
                let spot_hits = ray
                    .as_slice()
                    .iter()
                    .filter(|&&c| {
                        state
                            .board
                            .get(&c)
                            .is_some_and(|p| (state.card(p.card_id).power_mask() & pos_mask) != 0)
                    })
                    .count();
                out[82] = (spot_hits as f32 / 3.0).clamp(0.0, 1.0);
                out[83] = f32::from(!state.board.contains_key(&fwd) || fwd == exp_c);
                out[84] = f32::from(
                    state
                        .board
                        .get(&fwd)
                        .is_some_and(|p| (state.card(p.card_id).power_mask() & pos_mask) != 0),
                );
            }
        }
        ArchetypeState::OtherYou(_) => {}
    }
}

pub(super) fn encode_power_command_pawn(
    out: &mut [f32; ACTION_DIM],
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    target: SoloActor,
) {
    out[18] = 1.0;
    out[32] = encode_actor_scalar(target);
    // Carbon High `[solo-v7b]` Point #5: expose 5-step commanded Twin outlook!
    if let ArchetypeState::OtherYou(oy) = &state.mode {
        let (texp, tmask, other_c) = match target {
            SoloActor::Partner => (oy.partner, ctx.sec_mask, state.explorer.pos.coord),
            SoloActor::Primary | SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {
                (state.explorer, ctx.pos_mask, oy.partner.pos.coord)
            }
        };
        let o5 = compute_5step_outlook_tracked(
            state,
            target,
            texp,
            BoardOverlay2::None,
            tmask,
            0,
            &ctx.anchors,
            Some(other_c),
            None,
        );
        out[80] = f32::from(o5.score_hits) / 3.0;
        out[81] = f32::from(o5.leaves_start);
        out[82] = f32::from(o5.poison_hits) / 2.0;
        out[83] = f32::from(o5.hits_dead_end || o5.hits_void);
    }
}

pub(super) fn encode_power_philosophy(
    out: &mut [f32; ACTION_DIM],
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    hand_card_id: CardId,
    slot: u8,
) {
    out[27] = 1.0;
    out[32] = f32::from(slot) / 3.0;
    let hm = state.card(hand_card_id).power_mask();
    for p in state.card(hand_card_id).powers {
        out[48 + p.index()] = 1.0;
    }
    let mut old_slot_mask = 0u16;
    match &state.mode {
        ArchetypeState::UsurpersWake(uw) => {
            if let Some(Some(cid)) = uw.slots.get(slot as usize) {
                old_slot_mask = state.card(*cid).power_mask();
                for p in state.card(*cid).powers {
                    out[64 + p.index()] = 1.0;
                }
            }
        }
        ArchetypeState::PatronTour(pt) => {
            if let Some(Some(cid)) = pt.commissions.get(slot as usize) {
                old_slot_mask = state.card(*cid).power_mask();
                for p in state.card(*cid).powers {
                    out[64 + p.index()] = 1.0;
                }
            }
        }
        ArchetypeState::ShadowHunt(sh) => {
            if let Some(Some(cid)) = sh.goals.get(slot as usize) {
                old_slot_mask = state.card(*cid).power_mask();
                for p in state.card(*cid).powers {
                    out[64 + p.index()] = 1.0;
                }
                out[80] = f32::from(sh.goal_hits.get(slot as usize).copied().unwrap_or(0)) / 4.0;
            }
        }
        ArchetypeState::OtherYou(_) => {
            old_slot_mask = ctx.lead_pos_mask;
            for p in Power::ALL {
                if (old_slot_mask & p.bit()) != 0 {
                    out[64 + p.index()] = 1.0;
                }
            }
        }
    }
    // Carbon High Wave-5 polish: explicit Persona-upgrade bit (`hand matches Persona & old slot didn't`)!
    let persona_mask = match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::ShadowHunt {
                stalker_stun_on_match: true,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => sh.stalker_persona.map_or(0, |c| state.card(c).power_mask()),
        (
            SoloArchetypeConfig::TheOtherYou {
                muse_on_bank: true, ..
            },
            ArchetypeState::OtherYou(oy),
        ) => oy.mentor_persona.map_or(0, |c| state.card(c).power_mask()),
        (
            SoloArchetypeConfig::PatronTour {
                taste_persona: true,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) => pt.taste_persona.map_or(0, |c| state.card(c).power_mask()),
        (
            SoloArchetypeConfig::UsurpersWake { obsession, .. },
            ArchetypeState::UsurpersWake(uw),
        ) if !matches!(obsession, UsurperObsession::None) => {
            uw.usurper_persona.map_or(0, |c| state.card(c).power_mask())
        }
        _ => 0,
    };
    if persona_mask != 0 {
        out[81] = f32::from((hm & persona_mask) != 0 && (old_slot_mask & persona_mask) == 0);
    }
}
