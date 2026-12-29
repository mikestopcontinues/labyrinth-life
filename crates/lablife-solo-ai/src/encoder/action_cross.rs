use crate::encoder::ACTION_DIM;
use crate::encoder::ctx::SoloActionEncodeCtx;
use crate::encoder::outlook::{coord_is_end_of_move_safe, evaluate_pawn_sightline_at};
use crate::encoder::outlook_sim::{compute_5step_outlook_tracked, compute_nstep_outlook_tracked};
use lablife_rules::graph::{BoardOverlay2, resolve_outer_neighbor};
use lablife_rules::hex::{ALL_EDGES, hex_distance};
use lablife_rules::types::Power;
use lablife_solo::board::{explorer_sightline_edge, is_on_sightline, sightline_ray};
use lablife_solo::config::{HunterMotion, OtherYouSynergy, SoloArchetypeConfig};
use lablife_solo::types::{ArchetypeState, SoloActor, SoloState};

/// Explicit additive-bottleneck cross-terms on `ChoosePower` / `Faith` / `Wit` / `Lust` (`[CRITICAL-3]`):
/// exposes Mentor bonus hit, Shadow loudness, Dare+Command clawback, Curiosity flip delta, and Sanctuary urgency!
pub(super) fn write_power_choice_cross_terms(
    out: &mut [f32; ACTION_DIM],
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    power: Power,
) {
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::TheOtherYou {
                mentor_persona,
                muse_on_bank,
                synergy,
                follow_steps,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            if *mentor_persona || *synergy == OtherYouSynergy::CrossTwinResonance {
                let trigger_card = if *mentor_persona {
                    oy.mentor_persona
                } else if oy.lead_is_a {
                    oy.goal_b
                } else {
                    oy.goal_a
                };
                let triggers = !oy.mentor_triggered_this_turn
                    && trigger_card
                        .is_some_and(|tc| (state.card(tc).power_mask() & power.bit()) != 0)
                    && (2..=3).contains(&hex_distance(
                        state.explorer.pos.coord,
                        oy.partner.pos.coord,
                    ));
                out[80] = f32::from(triggers);
            } else {
                // Carbon High `[solo-v7b]` Point #5: Wave-5.5 TwinSightline + O5 Muse `ChoosePower`
                // cross-terms (`CHARM`, `COMMAND`, `PHILOSOPHY`)!
                let (other_actor, other_exp, other_mask, other_idle) =
                    if matches!(ctx.lead, SoloActor::Partner) {
                        (
                            SoloActor::Primary,
                            state.explorer,
                            ctx.pos_mask,
                            state.primary_idle_turns,
                        )
                    } else {
                        (
                            SoloActor::Partner,
                            oy.partner,
                            ctx.sec_mask,
                            state.partner_idle_turns,
                        )
                    };
                let fsteps = (*follow_steps).clamp(1, 5);
                if power == Power::Charm {
                    let ob = compute_nstep_outlook_tracked(
                        state,
                        other_actor,
                        other_exp,
                        fsteps,
                        BoardOverlay2::None,
                        other_mask,
                        0,
                        &ctx.anchors,
                        Some(ctx.lead_exp.pos.coord),
                        None,
                    );
                    let mut flipped = other_exp;
                    flipped.facing = flipped.facing.flip();
                    let of = compute_nstep_outlook_tracked(
                        state,
                        other_actor,
                        flipped,
                        fsteps,
                        BoardOverlay2::None,
                        other_mask,
                        0,
                        &ctx.anchors,
                        Some(ctx.lead_exp.pos.coord),
                        None,
                    );
                    let flip_gain = ((f32::from(of.score_hits) - f32::from(ob.score_hits)) / 2.0
                        + 0.35 * (f32::from(of.leaves_start) - f32::from(ob.leaves_start)))
                    .max(0.0);
                    let lead_o = ctx.base_o.map_or_else(
                        || {
                            compute_5step_outlook_tracked(
                                state,
                                ctx.lead,
                                ctx.lead_exp,
                                BoardOverlay2::None,
                                ctx.lead_pos_mask,
                                ctx.lead_poison_mask,
                                &ctx.anchors,
                                ctx.nav_target,
                                None,
                            )
                        },
                        |(o, _)| o,
                    );
                    let f_edge = explorer_sightline_edge(flipped);
                    let playmat = state.config.common.board.playmat_spec();
                    let aligns_lead = is_on_sightline(
                        &state.board,
                        flipped.pos.coord,
                        f_edge,
                        ctx.lead_exp.pos.coord,
                        playmat,
                    )
                    .is_some()
                        || (0..lead_o.entered_len as usize).any(|i| {
                            is_on_sightline(
                                &state.board,
                                flipped.pos.coord,
                                f_edge,
                                lead_o.entered_coords[i],
                                playmat,
                            )
                            .is_some()
                        });
                    out[80] = (flip_gain + if aligns_lead { 0.45 } else { 0.0 }).clamp(0.0, 1.0);
                } else if power == Power::Command {
                    let o5 = compute_5step_outlook_tracked(
                        state,
                        other_actor,
                        other_exp,
                        BoardOverlay2::None,
                        other_mask,
                        0,
                        &ctx.anchors,
                        Some(ctx.lead_exp.pos.coord),
                        None,
                    );
                    let unstall = state.config.common.restless_labyrinth
                        && other_idle >= 1
                        && o5.leaves_start;
                    out[81] = (f32::from(o5.score_hits) / 3.0 + if unstall { 0.45 } else { 0.0 })
                        .clamp(0.0, 1.0);
                } else if power == Power::Philosophy
                    && *muse_on_bank
                    && let Some(mp) = oy.mentor_persona
                {
                    let mm = state.card(mp).power_mask();
                    let hand_has = state
                        .hand
                        .iter()
                        .any(|&c| (state.card(c).power_mask() & mm) != 0);
                    let slot_missing = oy
                        .goal_a
                        .is_some_and(|g| (state.card(g).power_mask() & mm) == 0)
                        || oy
                            .goal_b
                            .is_some_and(|g| (state.card(g).power_mask() & mm) == 0);
                    out[82] = f32::from(hand_has && slot_missing);
                }
            }
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                hunter_motion,
                stalker_signature,
                gaze_dare,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            let loud_matters = !matches!(
                hunter_motion,
                HunterMotion::AlwaysOneHexToward
                    | HunterMotion::ScoreTriggeredOneHex
                    | HunterMotion::ClockworkPursue
            );
            let loud = loud_matters
                && if *stalker_signature {
                    sh.stalker_persona
                        .is_some_and(|sp| (state.card(sp).power_mask() & power.bit()) != 0)
                } else {
                    matches!(power, Power::Gusto | Power::Greed | Power::Stealth)
                };
            out[81] = f32::from(loud);
            if !*gaze_dare && power == Power::Command && sh.dared_this_turn {
                out[82] = -1.0;
            }
        }
        (SoloArchetypeConfig::PatronTour { diva_selfie, .. }, ArchetypeState::PatronTour(pt)) => {
            let pc = pt.patron.pos.coord;
            let fwd = resolve_outer_neighbor(
                pc,
                pt.patron_edge,
                state.config.common.board.playmat_spec(),
            )
            .0;
            let diva_threat = *diva_selfie
                && !pt.patron_locked_this_turn
                && !pt.patron_command_moved_this_turn
                && !state.is_sanctuary_active()
                && fwd != state.explorer.pos.coord
                && state
                    .board
                    .get(&fwd)
                    .is_some_and(|p| (state.card(p.card_id).power_mask() & ctx.pos_mask) != 0);
            let (cur_pts, _, _, _) = evaluate_pawn_sightline_at(
                state,
                SoloActor::Patron,
                pc,
                pt.patron_edge,
                ctx.pos_mask,
            );
            if power == Power::Charm {
                let best_pts = ALL_EDGES
                    .iter()
                    .map(|&e| {
                        evaluate_pawn_sightline_at(state, SoloActor::Patron, pc, e, ctx.pos_mask).0
                    })
                    .max()
                    .unwrap_or(cur_pts);
                let gain = f32::from(best_pts.saturating_sub(cur_pts)) / 5.0;
                out[80] = (gain + if diva_threat { 0.45 } else { 0.0 }).clamp(0.0, 1.0);
            } else if power == Power::Command {
                out[81] = if diva_threat {
                    1.0
                } else if cur_pts == 0 {
                    0.65
                } else {
                    0.25
                };
            } else if power == Power::Philosophy {
                let (ray, _) = sightline_ray(
                    &state.board,
                    pc,
                    pt.patron_edge,
                    state.config.common.board.playmat_spec(),
                );
                let ray_mask = ray.as_slice().iter().fold(0u16, |acc, &c| {
                    acc | state
                        .board
                        .get(&c)
                        .map_or(0u16, |p| state.card(p.card_id).power_mask())
                });
                let taste_mask = pt
                    .taste_persona
                    .map_or(0u16, |tp| state.card(tp).power_mask());
                let upgrade = state.hand.iter().any(|&cid| {
                    let hm = state.card(cid).power_mask();
                    (hm & ray_mask) != 0 || (taste_mask != 0 && (hm & taste_mask) != 0)
                });
                out[82] = f32::from(upgrade);
            }
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                auditor_spotlight, ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) if uw.rival_pawn.is_some() => {
            if let Some(rp) = uw.rival_pawn {
                let rc = rp.pos.coord;
                let exp_c = state.explorer.pos.coord;
                let playmat = state.config.common.board.playmat_spec();
                let fwd =
                    lablife_rules::graph::resolve_outer_neighbor(rc, uw.rival_edge, playmat).0;
                let steal_threat = !uw.rival_frozen_this_turn
                    && !uw.rival_embargoed_this_turn
                    && fwd != exp_c
                    && state
                        .board
                        .get(&fwd)
                        .is_some_and(|p| (state.card(p.card_id).power_mask() & ctx.pos_mask) != 0);
                let catch_threat = *auditor_spotlight
                    && !state.is_sanctuary_active()
                    && is_on_sightline(&state.board, rc, uw.rival_edge, exp_c, playmat).is_some();
                if power == Power::Charm {
                    out[80] = if steal_threat || catch_threat {
                        1.0
                    } else if !state.turn_moved && *auditor_spotlight {
                        0.45
                    } else {
                        0.15
                    };
                } else if power == Power::Command {
                    out[81] = if steal_threat || catch_threat {
                        1.0
                    } else {
                        0.40
                    };
                }
            }
        }
        _ => {}
    }
    if power == Power::Curiosity {
        let base_o = compute_5step_outlook_tracked(
            state,
            ctx.lead,
            ctx.lead_exp,
            BoardOverlay2::None,
            ctx.lead_pos_mask,
            ctx.lead_poison_mask,
            &ctx.anchors,
            ctx.nav_target,
            None,
        );
        let flip_o = compute_5step_outlook_tracked(
            state,
            ctx.lead,
            ctx.lead_flip,
            BoardOverlay2::None,
            ctx.lead_pos_mask,
            ctx.lead_poison_mask,
            &ctx.anchors,
            ctx.nav_target,
            None,
        );
        out[83] = ((f32::from(flip_o.score_hits) + f32::from(flip_o.best_pawn_sight_pts))
            - (f32::from(base_o.score_hits) + f32::from(base_o.best_pawn_sight_pts)))
            / 3.0;
        out[84] = f32::from(flip_o.leaves_start) - f32::from(base_o.leaves_start);
    } else if state.is_sanctuary_power(power) {
        let threat =
            !coord_is_end_of_move_safe(state, SoloActor::Primary, state.explorer.pos.coord)
                || (state.config.common.restless_labyrinth && state.primary_idle_turns >= 1);
        out[85] = f32::from(threat);
    } else if power == Power::Gusto {
        // Carbon High `[solo-v7b]` Point #5: direct Gusto scoring / Restless un-stall signal
        // across all modes (cures `28.5% -> 8.6%` Gusto collapse under interior K=64 drift!).
        let base_o = ctx.base_o.map_or_else(
            || {
                compute_5step_outlook_tracked(
                    state,
                    ctx.lead,
                    ctx.lead_exp,
                    BoardOverlay2::None,
                    ctx.lead_pos_mask,
                    ctx.lead_poison_mask,
                    &ctx.anchors,
                    ctx.nav_target,
                    None,
                )
            },
            |(o, _)| o,
        );
        let lead_idle = if matches!(ctx.lead, SoloActor::Partner) {
            state.partner_idle_turns
        } else {
            state.primary_idle_turns
        };
        let unstall =
            if state.config.common.restless_labyrinth && lead_idle >= 1 && base_o.leaves_start {
                0.5
            } else {
                0.0
            };
        out[86] = (f32::from(base_o.score_hits) / 3.0)
            .max(unstall)
            .clamp(0.0, 1.0);
    }
}
