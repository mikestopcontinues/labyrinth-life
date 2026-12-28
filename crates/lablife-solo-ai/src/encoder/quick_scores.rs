use crate::encoder::ctx::{HexFootprint, SoloActionEncodeCtx};
use crate::encoder::geom::{
    board_bfs_portal_dist_with_overlay, compute_placement_geom, patron_commission_pts_at_dist,
};
use crate::encoder::masks::{card_can_invoke_live_charm_with_ctx, causal_persona_target_mask};
use crate::encoder::outlook::patron_best_charm_reachable_pts;
use crate::encoder::outlook_entry::exact_entry_points_at;
use crate::encoder::outlook_sim::{compute_5step_outlook_tracked, compute_nstep_outlook_tracked};
use lablife_rules::graph::{BoardOverlay2, BoardOverlayEntry};
use lablife_rules::hex::hex_distance;
use lablife_rules::types::{CardId, ExplorerState, HexCoord, Power};
use lablife_solo::board::{
    explorer_sightline_edge, predict_next_sightline_ray_with_overlay, sightline_ray,
};
use lablife_solo::config::{OtherYouSynergy, SoloArchetypeConfig, UsurperObsession};
use lablife_solo::types::{ArchetypeState, SoloAction, SoloActor, SoloState};

/// Fast observable spatial + 5-step lookahead pre-scorer using a hoisted `SoloActionEncodeCtx`
/// (shared across all candidate placements for `Greedy` and Top-12 progressive widening!).
pub(crate) fn quick_play_card_score_with_ctx(
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    card_id: CardId,
    coord: HexCoord,
    rotation: u8,
) -> f32 {
    let geom = compute_placement_geom(state, card_id, coord, rotation);
    let ov = BoardOverlay2::single_placed(coord, card_id, rotation);
    let (base_o, base_fp) = ctx.base_o.unwrap_or_else(|| {
        let mut fp = HexFootprint::new();
        let o = compute_5step_outlook_tracked(
            state,
            ctx.lead,
            ctx.lead_exp,
            BoardOverlay2::None,
            ctx.lead_pos_mask,
            ctx.lead_poison_mask,
            &ctx.anchors,
            ctx.nav_target,
            Some(&mut fp),
        );
        (o, fp)
    });
    let next_o = if base_fp.touches_overlay(ov) {
        compute_5step_outlook_tracked(
            state,
            ctx.lead,
            ctx.lead_exp,
            ov,
            ctx.lead_pos_mask,
            ctx.lead_poison_mask,
            &ctx.anchors,
            ctx.nav_target,
            None,
        )
    } else {
        base_o
    };

    let mut s = 0.0f32;
    s += 0.25 * (f32::from(next_o.score_hits) - f32::from(base_o.score_hits));
    s -= 0.30 * (f32::from(next_o.poison_hits) - f32::from(base_o.poison_hits));
    let leaves_w = if state.config.common.restless_labyrinth && state.primary_idle_turns >= 1 {
        0.22
    } else {
        0.14
    };
    s += leaves_w * (f32::from(next_o.leaves_start) - f32::from(base_o.leaves_start));
    s += 0.08 * (f32::from(base_o.hits_dead_end) - f32::from(next_o.hits_dead_end));
    let void_delta = f32::from(next_o.hits_void) - f32::from(base_o.hits_void);
    s += -0.05 * void_delta;
    s += 0.08 * (f32::from(next_o.max_safe_steps) - f32::from(base_o.max_safe_steps)) / 5.0;
    s += 0.12 * f32::from(base_o.min_nav_dist - next_o.min_nav_dist);
    s += 0.08 * f32::from(geom.net_open_frontier_delta.clamp(-3, 3));
    s += 0.05 * f32::from(geom.connected_bridges) - 0.04 * f32::from(geom.blocked_junctions);

    let cm = state.card(card_id).power_mask();
    let exact_pts = exact_entry_points_at(state, cm, coord, ov, ctx.pos_mask, ctx.sec_mask);
    s += 0.045 * f32::from(exact_pts);
    if (cm & ctx.lead_pos_mask) != 0 {
        s += 0.04;
    }
    if (cm & ctx.lead_poison_mask) != 0 {
        s -= 0.06;
    }
    // Carbon High `[solo-v7b]` Point #2: only reward next-turn Sightline placements when the card
    // actually matches an active Goal/Commission (never stuff 0-pt junk filler onto next ray!).
    if (cm & ctx.pos_mask) != 0
        && let Some((nray, next_ext)) = predict_next_sightline_ray_with_overlay(state, ov)
        && (next_ext == Some(coord) || nray.contains(&coord))
    {
        s += 0.04;
    }
    if let Some(t) = ctx.nav_target {
        s += 0.08 / (1.0 + f32::from(hex_distance(coord, t)));
    } else if hex_distance(coord, ctx.lead_exp.pos.coord) == 1 {
        s += 0.04;
    }
    if state.card(card_id).powers.iter().any(|&p| {
        matches!(
            p,
            Power::Greed | Power::Gusto | Power::Stealth | Power::Logic | Power::Creativity
        ) && ctx.is_power_live(state, p)
    }) {
        s += 0.03;
    }
    // Wave-2 / Wave-3 Persona & Sightline sensitivity in Top-12 widening (Audit Loop 3 H4 + Carbon High):
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::ShadowHunt {
                stalker_stun_on_match: true,
                ..
            },
            _,
        ) => {
            let cpm = causal_persona_target_mask(state);
            if cpm != 0 && (cm & cpm) != 0 {
                s += 0.05;
            }
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                stalker_signature: true,
                ..
            },
            _,
        ) if ctx.sec_mask != 0 => {
            let ps = state.card(card_id).powers;
            let live_quiet = ps
                .iter()
                .any(|&p| ctx.is_power_live(state, p) && (p.bit() & ctx.sec_mask) == 0);
            let live_loud = ps
                .iter()
                .any(|&p| ctx.is_power_live(state, p) && (p.bit() & ctx.sec_mask) != 0);
            if live_loud && !live_quiet {
                s -= 0.04;
            } else if live_quiet && !live_loud {
                s += 0.02;
            }
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                obsession,
                auditor_spotlight,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if !matches!(obsession, UsurperObsession::None)
                && ctx.sec_mask != 0
                && (cm & ctx.sec_mask) != 0
            {
                s += 0.04;
            }
            if let Some(rp) = uw.rival_pawn {
                // Audit Loop 5 [HIGH-1]: surface live CHARM/COMMAND cards into Top-12 widening!
                if state
                    .card(card_id)
                    .powers
                    .iter()
                    .any(|&p| matches!(p, Power::Charm | Power::Command) && ctx.is_power_live(state, p))
                {
                    s += 0.03;
                }
                if *auditor_spotlight {
                    let (ray, ext) = sightline_ray(
                        &state.board,
                        rp.pos.coord,
                        uw.rival_edge,
                        state.config.common.board.playmat_spec(),
                    );
                    if ext == Some(coord) || ray.contains(&coord) {
                        s += 0.05;
                    }
                }
            }
        }
        (
            SoloArchetypeConfig::PatronTour {
                motion,
                scoring,
                taste_persona,
                taste_bonus_pts,
                diva_selfie,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) => {
            let playmat = state.config.common.board.playmat_spec();
            let (ray, ext) =
                sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge, playmat);
            let patron_fwd = lablife_rules::graph::resolve_outer_neighbor(
                pt.patron.pos.coord,
                pt.patron_edge,
                playmat,
            )
            .0;
            // Carbon High `[HIGH-4]` + `[solo-v7b]` (`!patron_locked_this_turn` guard!):
            // NEVER reward placing an open Commission directly into Diva's end-of-turn Selfie
            // discard step unless Explorer banks it immediately or Patron is locked!
            let diva_trap = *diva_selfie
                && !pt.patron_locked_this_turn
                && !pt.patron_command_moved_this_turn
                && !state.is_sanctuary_active()
                && coord == patron_fwd
                && (cm & ctx.pos_mask) != 0
                && next_o.score_hits <= base_o.score_hits;
            if diva_trap {
                s -= 0.11;
            } else if ext == Some(coord) {
                if (cm & ctx.pos_mask) != 0 {
                    s += 0.09;
                } else {
                    s += 0.02;
                }
                // Separate portal-connected rotations at `ext` from wall-blocked rotations!
                match board_bfs_portal_dist_with_overlay(state, ov, ctx.lead_exp.pos.coord, coord) {
                    Some(d) if d <= 4 => s += 0.035,
                    Some(_) => {}
                    None => s -= 0.03,
                }
            } else if ray.contains(&coord) {
                s += 0.03;
            }
            // Carbon High `[solo-v7b]` Point #2: score next-turn Panorama+Taste setup across
            // BOTH `WanderingCelebrity` and `Rotate60Cw` (excluding Diva Selfie traps!).
            if !diva_trap
                && (cm & ctx.pos_mask) != 0
                && let Some((nray, _)) = predict_next_sightline_ray_with_overlay(state, ov)
                && let Some(pos_idx) = nray.as_slice().iter().position(|&c| c == coord)
            {
                let patron_mask = ov
                    .resolve(&state.board, pt.patron.pos.coord)
                    .map_or(0u16, |(pid, _)| state.card(pid).power_mask());
                let next_pts = patron_commission_pts_at_dist(
                    state,
                    pt,
                    *scoring,
                    *taste_bonus_pts,
                    patron_mask,
                    cm,
                    (pos_idx + 1) as u8,
                );
                s += 0.03 * f32::from(next_pts);
            }
            let _ = motion;
            // Audit Loop 5 [MEDIUM-3] + Wave-3.5: scale Taste widening bonus with taste_bonus_pts!
            if *taste_persona
                && let Some(tp) = pt.taste_persona
            {
                let tp_mask = state.card(tp).power_mask();
                let taste_comm_mask = pt
                    .commissions
                    .iter()
                    .flatten()
                    .map(|&cid| state.card(cid).power_mask())
                    .filter(|&m| (m & tp_mask) != 0)
                    .fold(0u16, |acc, m| acc | m);
                if (cm & taste_comm_mask) != 0 {
                    s += 0.04 * f32::from(*taste_bonus_pts);
                }
            }
            if state
                .card(card_id)
                .powers
                .iter()
                .any(|&p| matches!(p, Power::Charm | Power::Command) && ctx.is_power_live(state, p))
            {
                s += 0.03;
            }
            if card_can_invoke_live_charm_with_ctx(state, ctx, card_id) {
                let cpts = patron_best_charm_reachable_pts(state, ov, ctx.pos_mask, &next_o);
                s += 0.05 * f32::from(cpts);
            }
        }
        (
            SoloArchetypeConfig::TheOtherYou {
                mentor_persona,
                muse_on_bank,
                synergy,
                zero_death_burn_cards,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            if *muse_on_bank {
                let cpm = causal_persona_target_mask(state);
                if cpm != 0 && (cm & cpm) != 0 {
                    s += 0.05;
                }
            }
            if !oy.mentor_triggered_this_turn
                && hex_distance(state.explorer.pos.coord, oy.partner.pos.coord) <= 4
            {
                let trigger_card = if *mentor_persona {
                    oy.mentor_persona
                } else if *synergy == OtherYouSynergy::CrossTwinResonance {
                    if oy.lead_is_a { oy.goal_b } else { oy.goal_a }
                } else {
                    None
                };
                if let Some(tc) = trigger_card {
                    let tc_mask = state.card(tc).power_mask();
                    if state
                        .card(card_id)
                        .powers
                        .iter()
                        .any(|&p| (p.bit() & tc_mask) != 0 && ctx.is_power_live(state, p))
                    {
                        s += 0.05;
                    }
                }
            }
            if *synergy == OtherYouSynergy::TwinSightline {
                let playmat = state.config.common.board.playmat_spec();
                let (_, ext_a) = sightline_ray(
                    &state.board,
                    state.explorer.pos.coord,
                    explorer_sightline_edge(state.explorer),
                    playmat,
                );
                let (_, ext_b) = sightline_ray(
                    &state.board,
                    oy.partner.pos.coord,
                    explorer_sightline_edge(oy.partner),
                    playmat,
                );
                if ext_a == Some(coord) || ext_b == Some(coord) {
                    s += 0.04;
                }
            }
            // Carbon High `[HIGH-5]`: include Follow-Twin 3/5-step scoring, collision safety,
            // and Restless un-stall deltas in the PlayCard widening/warmstart prior!
            if let Some(oy_ctx) = ctx.other_oy
                && oy_ctx.fp.touches_overlay(ov)
            {
                let on = compute_nstep_outlook_tracked(
                    state,
                    oy_ctx.actor,
                    oy_ctx.exp,
                    oy_ctx.steps,
                    ov,
                    oy_ctx.mask,
                    0,
                    &ctx.anchors,
                    oy_ctx.target,
                    None,
                );
                let other_idle = if matches!(oy_ctx.actor, SoloActor::Partner) {
                    state.partner_idle_turns
                } else {
                    state.primary_idle_turns
                };
                let other_stall_w = if state.config.common.restless_labyrinth && other_idle >= 1 {
                    0.16
                } else {
                    0.08
                };
                s += 0.16 * (f32::from(on.score_hits) - f32::from(oy_ctx.ob.score_hits))
                    - 0.24 * (f32::from(on.poison_hits) - f32::from(oy_ctx.ob.poison_hits))
                    + other_stall_w
                        * (f32::from(on.leaves_start) - f32::from(oy_ctx.ob.leaves_start));
                if *zero_death_burn_cards > 0 {
                    let dead_d = f32::from(oy_ctx.ob.hits_dead_end) - f32::from(on.hits_dead_end);
                    let void_d = f32::from(oy_ctx.ob.hits_void) - f32::from(on.hits_void);
                    s += 0.07 * (dead_d + void_d);
                }
            }
        }
        _ => {}
    }
    s
}

/// Fast zero-clone 5-step lookahead pre-scorer for board-mutating `ResolvePower` actions
/// (`Logic`, `Brawn`, `Deviance`, `Creativity`, `Stealth`) — fixes Carbon High `[CRITICAL-B2]`
/// where 64 tied rotations/shifts starved Top-12 widening of corridor-connecting moves!
pub(crate) fn quick_overlay_action_score_with_ctx(
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    action: SoloAction,
) -> Option<f32> {
    let (ov, bonus_pts): (BoardOverlay2, f32) = match action {
        SoloAction::PowerLogic { coord, rotation } => {
            let p = state.board.get(&coord)?;
            (BoardOverlay2::single_placed(coord, p.card_id, rotation), 0.0)
        }
        SoloAction::PowerBrawn { from, to, rotation } => {
            let p = state.board.get(&from)?;
            let ov = BoardOverlay2::Two(
                BoardOverlayEntry::Removed { coord: from },
                BoardOverlayEntry::Placed {
                    coord: to,
                    card_id: p.card_id,
                    rotation,
                },
            );
            let cm = state.card(p.card_id).power_mask();
            let ep = exact_entry_points_at(state, cm, to, ov, ctx.pos_mask, ctx.sec_mask);
            (ov, f32::from(ep) * 0.045)
        }
        SoloAction::PowerDeviance {
            coord_a,
            coord_b,
            rotation_a,
            rotation_b,
        } => {
            let pa = state.board.get(&coord_a)?;
            let pb = state.board.get(&coord_b)?;
            let ov = BoardOverlay2::Two(
                BoardOverlayEntry::Placed {
                    coord: coord_b,
                    card_id: pa.card_id,
                    rotation: rotation_a,
                },
                BoardOverlayEntry::Placed {
                    coord: coord_a,
                    card_id: pb.card_id,
                    rotation: rotation_b,
                },
            );
            let epa = exact_entry_points_at(
                state,
                state.card(pa.card_id).power_mask(),
                coord_b,
                ov,
                ctx.pos_mask,
                ctx.sec_mask,
            );
            let epb = exact_entry_points_at(
                state,
                state.card(pb.card_id).power_mask(),
                coord_a,
                ov,
                ctx.pos_mask,
                ctx.sec_mask,
            );
            (ov, f32::from(epa.max(epb)) * 0.04)
        }
        SoloAction::PowerCreativity {
            hand_card_id,
            target,
            rotation,
        } => {
            let ov = BoardOverlay2::single_placed(target, hand_card_id, rotation);
            let cm = state.card(hand_card_id).power_mask();
            let ep = exact_entry_points_at(state, cm, target, ov, ctx.pos_mask, ctx.sec_mask);
            (ov, f32::from(ep) * 0.045)
        }
        SoloAction::PowerStealth { dest, facing } => {
            let (base_o, _) = ctx.base_o.unwrap_or_else(|| {
                let mut fp = HexFootprint::new();
                let o = compute_5step_outlook_tracked(
                    state,
                    ctx.lead,
                    ctx.lead_exp,
                    BoardOverlay2::None,
                    ctx.lead_pos_mask,
                    ctx.lead_poison_mask,
                    &ctx.anchors,
                    ctx.nav_target,
                    Some(&mut fp),
                );
                (o, fp)
            });
            let next_o = compute_5step_outlook_tracked(
                state,
                ctx.lead,
                ExplorerState { pos: dest, facing },
                BoardOverlay2::None,
                ctx.lead_pos_mask,
                ctx.lead_poison_mask,
                &ctx.anchors,
                ctx.nav_target,
                None,
            );
            let mut s = 0.25 * (f32::from(next_o.score_hits) - f32::from(base_o.score_hits))
                - 0.30 * (f32::from(next_o.poison_hits) - f32::from(base_o.poison_hits))
                + 0.14 * (f32::from(next_o.leaves_start) - f32::from(base_o.leaves_start))
                + 0.12 * f32::from(base_o.min_nav_dist - next_o.min_nav_dist)
                + 0.08 * (f32::from(next_o.max_safe_steps) - f32::from(base_o.max_safe_steps))
                    / 5.0;
            if next_o.can_end_safe {
                s += 0.12;
            }
            return Some(s);
        }
        SoloAction::ChooseLead { .. }
        | SoloAction::ChooseTurnOrder { .. }
        | SoloAction::PlayCard { .. }
        | SoloAction::PassSealedPlacement
        | SoloAction::ChoosePower { .. }
        | SoloAction::DeclinePower
        | SoloAction::PowerFizzle
        | SoloAction::StepMove { .. }
        | SoloAction::ChooseSwapGoal { .. }
        | SoloAction::DiscardLuckCard { .. }
        | SoloAction::PowerCuriosity { .. }
        | SoloAction::PowerCharmPawn { .. }
        | SoloAction::PowerCharmHunterDir { .. }
        | SoloAction::PowerCharmRivalBounce
        | SoloAction::PowerGusto
        | SoloAction::PowerCommandPawn { .. }
        | SoloAction::PowerCommandSprint
        | SoloAction::PowerCommandRivalPlace { .. }
        | SoloAction::PowerKnowHow { .. }
        | SoloAction::PowerSanctuary
        | SoloAction::PowerLuck
        | SoloAction::PowerPhilosophy { .. }
        | SoloAction::PowerFaith { .. }
        | SoloAction::PowerWit { .. }
        | SoloAction::PowerGreed
        | SoloAction::PowerLust { .. } => return None,
    };

    let (base_o, base_fp) = ctx.base_o.unwrap_or_else(|| {
        let mut fp = HexFootprint::new();
        let o = compute_5step_outlook_tracked(
            state,
            ctx.lead,
            ctx.lead_exp,
            BoardOverlay2::None,
            ctx.lead_pos_mask,
            ctx.lead_poison_mask,
            &ctx.anchors,
            ctx.nav_target,
            Some(&mut fp),
        );
        (o, fp)
    });
    let next_o = if base_fp.touches_overlay(ov) {
        compute_5step_outlook_tracked(
            state,
            ctx.lead,
            ctx.lead_exp,
            ov,
            ctx.lead_pos_mask,
            ctx.lead_poison_mask,
            &ctx.anchors,
            ctx.nav_target,
            None,
        )
    } else {
        base_o
    };
    let leaves_w = if state.config.common.restless_labyrinth && state.primary_idle_turns >= 1 {
        0.22
    } else {
        0.14
    };
    let mut s = bonus_pts
        + 0.25 * (f32::from(next_o.score_hits) - f32::from(base_o.score_hits))
        - 0.30 * (f32::from(next_o.poison_hits) - f32::from(base_o.poison_hits))
        + leaves_w * (f32::from(next_o.leaves_start) - f32::from(base_o.leaves_start))
        + 0.08 * (f32::from(base_o.hits_dead_end) - f32::from(next_o.hits_dead_end))
        + 0.08 * (f32::from(next_o.max_safe_steps) - f32::from(base_o.max_safe_steps)) / 5.0
        + 0.12 * f32::from(base_o.min_nav_dist - next_o.min_nav_dist);
    if next_o.can_end_safe && !base_o.can_end_safe {
        s += 0.12;
    }
    Some(s)
}
