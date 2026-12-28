use crate::encoder::action_cross::write_power_choice_cross_terms;
use crate::encoder::action_modes::{
    encode_power_charm_hunter_dir, encode_power_charm_pawn, encode_power_command_pawn,
    encode_power_philosophy, encode_step_move,
};
use crate::encoder::action_play::{encode_play_card, write_overlay_outlook_tail};
use crate::encoder::ctx::SoloActionEncodeCtx;
use crate::encoder::geom::compute_placement_geom;
use crate::encoder::masks::causal_persona_target_mask;
use crate::encoder::outlook::write_outlook_slice;
use crate::encoder::outlook_entry::exact_entry_points_at;
use crate::encoder::outlook_sim::compute_5step_outlook_tracked;
use crate::encoder::ACTION_DIM;
use lablife_core::TileType;
use lablife_rules::graph::{card_outer_portal_mask, BoardOverlay2, BoardOverlayEntry};
use lablife_rules::hex::{hex_distance, ALL_EDGES};
use lablife_rules::types::{CardId, ExplorerState, HexCoord, Power};
use lablife_solo::board::sightline_ray;
use lablife_solo::config::SoloArchetypeConfig;
use lablife_solo::engine::is_power_live;
use lablife_solo::types::{ArchetypeState, SoloAction, SoloActor, SoloState};

pub(super) const fn encode_actor_scalar(actor: SoloActor) -> f32 {
    match actor {
        SoloActor::Primary => 0.0,
        SoloActor::Partner => 0.33,
        SoloActor::Hunter(0) => 0.67,
        SoloActor::Hunter(_) | SoloActor::Rival => 1.0,
        SoloActor::Patron => 0.50,
    }
}

/// Writes rotated world portals (`[35..41]`), per-edge junction scores (`[41..47]`),
/// `net_open_frontier_delta` (`[47]`), tile counts (`[64..68]`), live power bits (`[68..72]`),
/// and navigation/bridge/safety geometry (`[72..78]`) into an `ACTION_DIM` vector.
pub(super) fn write_placement_action_geometry(
    out: &mut [f32; ACTION_DIM],
    state: &SoloState,
    card_id: CardId,
    coord: HexCoord,
    rotation: u8,
    nav_target: Option<HexCoord>,
) {
    let geom = compute_placement_geom(state, card_id, coord, rotation);
    for e in ALL_EDGES {
        out[35 + e as usize] = f32::from((geom.wmask & (1u8 << e)) != 0);
        out[41 + e as usize] = geom.edge_scores[e as usize];
    }
    out[47] = (f32::from(geom.net_open_frontier_delta) / 4.0).clamp(-1.5, 1.5);

    let card = state.card(card_id);
    let mut walls = 0u8;
    let mut loops = 0u8;
    let mut bends = 0u8;
    let mut forks = 0u8;
    for t in card.tiles {
        match t {
            TileType::Wall => walls += 1,
            TileType::Loop => loops += 1,
            TileType::East | TileType::West => bends += 1,
            TileType::Fork => forks += 1,
        }
    }
    out[64] = f32::from(walls) / 6.0;
    out[65] = f32::from(loops) / 6.0;
    out[66] = f32::from(bends) / 6.0;
    out[67] = f32::from(forks) / 6.0;

    let live0 = is_power_live(state, card.powers[0]);
    let live1 = is_power_live(state, card.powers[1]);
    out[68] = f32::from(live0);
    out[69] = f32::from(live1);
    out[70] = f32::from(live0 || live1);
    out[71] = f32::from(
        (live0
            && matches!(
                card.powers[0],
                Power::Greed | Power::Gusto | Power::Stealth | Power::Logic | Power::Creativity
            ))
            || (live1
                && matches!(
                    card.powers[1],
                    Power::Greed | Power::Gusto | Power::Stealth | Power::Logic | Power::Creativity
                )),
    );

    out[72] = nav_target.map_or(0.0, |t| 1.0 / (1.0 + f32::from(hex_distance(coord, t))));
    out[74] = f32::from(geom.connected_bridges) / 4.0;
    out[75] = f32::from(geom.blocked_junctions) / 4.0;
    out[76] = match (&state.config.archetype, &state.mode) {
        (_, ArchetypeState::ShadowHunt(sh)) => sh
            .hunters
            .iter()
            .map(|h| hex_distance(coord, h.pos.pos.coord))
            .min()
            .map_or(1.0, |d| f32::from(d) / 6.0),
        (_, ArchetypeState::OtherYou(oy)) => {
            1.0 / (1.0 + f32::from(hex_distance(coord, oy.partner.pos.coord)))
        }
        (_, ArchetypeState::PatronTour(pt)) => {
            1.0 / (1.0 + f32::from(hex_distance(coord, pt.patron.pos.coord)))
        }
        (_, ArchetypeState::UsurpersWake(uw)) if uw.rival_pawn.is_some() => {
            let rc = uw.rival_pawn.map_or(HexCoord::ORIGIN, |rp| rp.pos.coord);
            f32::from(hex_distance(coord, rc)) / 6.0
        }
        _ => 1.0 / (1.0 + f32::from(hex_distance(coord, state.explorer.pos.coord))),
    };
    out[77] = f32::from(hex_distance(coord, HexCoord::ORIGIN)) / 6.0;
}

/// Fixed `ACTION_DIM = 112` GPU-ready action encoding with rotated portal/junction/frontier
/// geometry (`[35..48]`, `[64..80]`) and zero-alloc `BoardOverlay2` 5-step move-outlook deltas
/// (`[80..112]`).
pub fn encode_solo_action_features(state: &SoloState, action: SoloAction) -> [f32; ACTION_DIM] {
    let ctx = SoloActionEncodeCtx::new(state);
    encode_solo_action_features_with_ctx(state, &ctx, action)
}

pub(super) fn encode_solo_action_features_with_ctx(
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    action: SoloAction,
) -> [f32; ACTION_DIM] {
    let mut out = [0.0f32; ACTION_DIM];
    let pos_mask = ctx.pos_mask;
    let poison_mask = ctx.poison_mask;
    let sec_mask = ctx.sec_mask;
    let anchors = &ctx.anchors;
    let nav_target = ctx.nav_target;
    let lead = ctx.lead;
    let lead_pos_mask = ctx.lead_pos_mask;
    let lead_poison_mask = ctx.lead_poison_mask;

    let mut overlay: Option<BoardOverlay2> = None;

    match action {
        SoloAction::ChooseLead { primary } => {
            out[1] = 1.0;
            out[32] = if primary { 1.0 } else { -1.0 };
            out[33] = 1.0;
            if let (
                SoloArchetypeConfig::TheOtherYou {
                    goal_entries_to_bank,
                    ..
                },
                ArchetypeState::OtherYou(oy),
            ) = (&state.config.archetype, &state.mode)
            {
                let pa =
                    oy.banked_a.len() * (*goal_entries_to_bank as usize) + usize::from(oy.hits_a);
                let pb =
                    oy.banked_b.len() * (*goal_entries_to_bank as usize) + usize::from(oy.hits_b);
                let chosen_lag = if primary {
                    pb as i32 - pa as i32
                } else {
                    pa as i32 - pb as i32
                };
                out[80] = (chosen_lag as f32 / 4.0).clamp(-1.0, 1.0);
                out[81] = f32::from(if primary {
                    state.primary_idle_turns
                } else {
                    state.partner_idle_turns
                }) / 2.0;
                out[82] = f32::from(if primary { !oy.spent_a } else { !oy.spent_b });
                let (chosen_actor, chosen_exp, chosen_mask, other_c) = if primary {
                    (
                        SoloActor::Primary,
                        state.explorer,
                        pos_mask,
                        oy.partner.pos.coord,
                    )
                } else {
                    (
                        SoloActor::Partner,
                        oy.partner,
                        sec_mask,
                        state.explorer.pos.coord,
                    )
                };
                let o = compute_5step_outlook_tracked(
                    state,
                    chosen_actor,
                    chosen_exp,
                    BoardOverlay2::None,
                    chosen_mask,
                    0,
                    anchors,
                    Some(other_c),
                    None,
                );
                write_outlook_slice(&mut out[96..104], o);
            }
        }
        SoloAction::ChooseTurnOrder { play_first } => {
            out[1] = 1.0;
            out[32] = if play_first { 1.0 } else { -1.0 };
        }
        SoloAction::PlayCard {
            card_id,
            coord,
            rotation,
        } => {
            overlay = Some(encode_play_card(
                &mut out, state, ctx, card_id, coord, rotation,
            ));
        }
        SoloAction::PassSealedPlacement => out[3] = 1.0,
        SoloAction::ChoosePower { power } => {
            out[4] = 1.0;
            out[48 + power.index()] = 1.0;
            write_power_choice_cross_terms(&mut out, state, ctx, power);
        }
        SoloAction::DeclinePower => out[5] = 1.0,
        SoloAction::PowerFizzle => out[6] = 1.0,
        SoloAction::StepMove { branch } => encode_step_move(&mut out, state, ctx, branch),
        SoloAction::ChooseSwapGoal { swap, card_id } => {
            out[9] = 1.0;
            out[32] = f32::from(swap);
            if let Some(cid) = card_id {
                for p in state.card(cid).powers {
                    out[48 + p.index()] = 1.0;
                }
            }
        }
        SoloAction::DiscardLuckCard { card_id } => {
            out[10] = 1.0;
            let cm = state.card(card_id).power_mask();
            for p in state.card(card_id).powers {
                out[48 + p.index()] = 1.0;
            }
            let causal_pm = causal_persona_target_mask(state);
            out[80] = f32::from((cm & pos_mask) != 0);
            out[81] = f32::from((cm & poison_mask) != 0);
            out[82] = f32::from((cm & (sec_mask | causal_pm)) != 0);
            out[83] = card_outer_portal_mask(&state.cards, card_id).count_ones() as f32 / 6.0;
        }
        SoloAction::PowerCuriosity { facing } => {
            out[15] = 1.0;
            out[32] = facing as u8 as f32;
        }
        SoloAction::PowerCharmPawn { target, facing } => {
            encode_power_charm_pawn(&mut out, state, ctx, target, facing);
        }
        SoloAction::PowerCharmHunterDir { hunter_idx, edge } => {
            encode_power_charm_hunter_dir(&mut out, state, ctx, hunter_idx, edge);
        }
        SoloAction::PowerCharmRivalBounce => out[16] = 1.0,
        SoloAction::PowerGusto => out[17] = 1.0,
        SoloAction::PowerCommandPawn { target } => {
            encode_power_command_pawn(&mut out, state, ctx, target);
        }
        SoloAction::PowerCommandSprint => out[18] = 1.0,
        SoloAction::PowerCommandRivalPlace { slot, swap_others } => {
            out[18] = 1.0;
            out[32] = f32::from(slot) / 4.0;
            out[33] = f32::from(swap_others);
            if let ArchetypeState::UsurpersWake(uw) = &state.mode {
                let s = slot as usize;
                if let Some(Some(cid)) = uw.slots.get(s) {
                    for p in state.card(*cid).powers {
                        out[64 + p.index()] = 1.0;
                    }
                }
                if let Some(&prot) = uw.protected_this_turn.get(s) {
                    out[80] = f32::from(prot);
                }
            }
        }
        SoloAction::PowerStealth { dest, facing } => {
            out[19] = 1.0;
            out[32] = f32::from(dest.coord.q) / 6.0;
            out[33] = f32::from(dest.coord.r) / 6.0;
            out[34] = f32::from(dest.world_edge) / 5.0;
            out[35] = dest.portal as u8 as f32 / 2.0;
            out[36] = facing as u8 as f32;
            if let Some(p) = state.board.get(&dest.coord) {
                let cm = state.card(p.card_id).power_mask();
                out[80] = f32::from((cm & lead_pos_mask) != 0);
                out[81] = f32::from((cm & lead_poison_mask) != 0);
            }
            let base_o = ctx.base_o.map_or_else(
                || {
                    compute_5step_outlook_tracked(
                        state,
                        lead,
                        ctx.lead_exp,
                        BoardOverlay2::None,
                        lead_pos_mask,
                        lead_poison_mask,
                        anchors,
                        nav_target,
                        None,
                    )
                },
                |(o, _)| o,
            );
            let next_o = compute_5step_outlook_tracked(
                state,
                lead,
                ExplorerState { pos: dest, facing },
                BoardOverlay2::None,
                lead_pos_mask,
                lead_poison_mask,
                anchors,
                nav_target,
                None,
            );
            write_outlook_slice(&mut out[96..104], next_o);
            out[73] = f32::from(base_o.min_nav_dist - next_o.min_nav_dist) / 4.0;
            out[104] = (f32::from(next_o.score_hits) - f32::from(base_o.score_hits)) / 3.0;
            out[105] = (f32::from(base_o.poison_hits) - f32::from(next_o.poison_hits)) / 2.0;
            out[106] = (f32::from(next_o.max_safe_steps) - f32::from(base_o.max_safe_steps)) / 5.0;
            out[107] = f32::from(next_o.leaves_start) - f32::from(base_o.leaves_start);
            out[108] = f32::from(base_o.hits_dead_end) - f32::from(next_o.hits_dead_end);
            out[109] = f32::from(base_o.hits_void) - f32::from(next_o.hits_void);
        }
        SoloAction::PowerLogic { coord, rotation } => {
            out[20] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
            out[34] = f32::from(rotation) / 5.0;
            if let Some(p) = state.board.get(&coord) {
                write_placement_action_geometry(
                    &mut out,
                    state,
                    p.card_id,
                    coord,
                    rotation,
                    nav_target,
                );
                let cand_ov = BoardOverlay2::single_placed(coord, p.card_id, rotation);
                let cm = state.card(p.card_id).power_mask();
                out[80] =
                    f32::from(exact_entry_points_at(state, cm, coord, cand_ov, pos_mask, sec_mask))
                        / 5.0;
                overlay = Some(cand_ov);
            }
        }
        SoloAction::PowerBrawn { from, to, rotation } => {
            out[21] = 1.0;
            out[32] = f32::from(from.q) / 6.0;
            out[33] = f32::from(from.r) / 6.0;
            out[34] = f32::from(to.q) / 6.0;
            out[35] = f32::from(to.r) / 6.0;
            out[36] = f32::from(rotation) / 5.0;
            if let Some(p) = state.board.get(&from) {
                write_placement_action_geometry(
                    &mut out,
                    state,
                    p.card_id,
                    to,
                    rotation,
                    nav_target,
                );
                let cand_ov = BoardOverlay2::Two(
                    BoardOverlayEntry::Removed { coord: from },
                    BoardOverlayEntry::Placed {
                        coord: to,
                        card_id: p.card_id,
                        rotation,
                    },
                );
                let cm = state.card(p.card_id).power_mask();
                out[80] =
                    f32::from(exact_entry_points_at(state, cm, to, cand_ov, pos_mask, sec_mask))
                        / 5.0;
                overlay = Some(cand_ov);
            }
        }
        SoloAction::PowerDeviance {
            coord_a,
            coord_b,
            rotation_a,
            rotation_b,
        } => {
            out[22] = 1.0;
            out[32] = f32::from(coord_a.q) / 6.0;
            out[33] = f32::from(coord_a.r) / 6.0;
            out[34] = f32::from(coord_b.q) / 6.0;
            out[35] = f32::from(coord_b.r) / 6.0;
            if let (Some(pa), Some(pb)) = (state.board.get(&coord_a), state.board.get(&coord_b)) {
                overlay = Some(BoardOverlay2::Two(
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
                ));
            }
        }
        SoloAction::PowerCreativity {
            hand_card_id,
            target,
            rotation,
        } => {
            out[23] = 1.0;
            out[32] = f32::from(target.q) / 6.0;
            out[33] = f32::from(target.r) / 6.0;
            out[34] = f32::from(rotation) / 5.0;
            let cm = state.card(hand_card_id).power_mask();
            for p in state.card(hand_card_id).powers {
                out[48 + p.index()] = 1.0;
            }
            write_placement_action_geometry(
                &mut out,
                state,
                hand_card_id,
                target,
                rotation,
                nav_target,
            );
            let cand_ov = BoardOverlay2::single_placed(target, hand_card_id, rotation);
            let entry_pts = exact_entry_points_at(state, cm, target, cand_ov, pos_mask, sec_mask);
            out[80] = f32::from(entry_pts) / 5.0;
            out[88] = f32::from((cm & pos_mask) != 0);
            out[89] = f32::from((cm & poison_mask) != 0);
            out[90] = f32::from(hex_distance(target, state.explorer.pos.coord)) / 6.0;
            if let ArchetypeState::PatronTour(pt) = &state.mode {
                let (ray, ext) = sightline_ray(
                    &state.board,
                    pt.patron.pos.coord,
                    pt.patron_edge,
                    state.config.common.board.playmat_spec(),
                );
                out[94] = f32::from(ray.contains(&target) || ext == Some(target));
            }
            overlay = Some(cand_ov);
        }
        SoloAction::PowerKnowHow { coord } => {
            out[24] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
            overlay = Some(BoardOverlay2::single_removed(coord));
        }
        SoloAction::PowerSanctuary => out[25] = 1.0,
        SoloAction::PowerLuck => out[26] = 1.0,
        SoloAction::PowerPhilosophy { hand_card_id, slot } => {
            encode_power_philosophy(&mut out, state, ctx, hand_card_id, slot);
        }
        SoloAction::PowerFaith { power } => {
            out[28] = 1.0;
            out[48 + power.index()] = 1.0;
            write_power_choice_cross_terms(&mut out, state, ctx, power);
        }
        SoloAction::PowerWit { power } => {
            out[29] = 1.0;
            out[48 + power.index()] = 1.0;
            write_power_choice_cross_terms(&mut out, state, ctx, power);
        }
        SoloAction::PowerGreed => out[30] = 1.0,
        SoloAction::PowerLust {
            hand_card_id,
            power,
        } => {
            out[31] = 1.0;
            out[48 + power.index()] = 1.0;
            for p in state.card(hand_card_id).powers {
                out[64 + p.index()] = 1.0;
            }
            write_power_choice_cross_terms(&mut out, state, ctx, power);
        }
    }

    if let Some(ov) = overlay {
        write_overlay_outlook_tail(&mut out, state, ctx, action, ov);
    }

    out
}
