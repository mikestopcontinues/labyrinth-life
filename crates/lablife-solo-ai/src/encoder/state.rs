use crate::encoder::STATE_DIM;
use crate::encoder::ctx::HexFootprint;
use crate::encoder::geom::{compute_board_maze_health, open_frontier_portals_on};
use crate::encoder::masks::{observable_target_masks, primary_nav_target};
use crate::encoder::outlook::{LookaheadOutlook, write_outlook_slice};
use crate::encoder::outlook_sim::compute_5step_outlook_tracked;
use crate::encoder::state_modes::{
    write_state_mode_scalars, write_state_mode_tail, write_state_patron_sightline_extras,
    write_state_spatial_scalars,
};
use lablife_core::TileType;
use lablife_rules::graph::{BoardOverlay2, card_outer_portal_mask, rotate_portal_mask};
use lablife_rules::hex::{ALL_EDGES, hex_distance, neighbor_coord, opposite_edge};
use lablife_rules::types::{ExplorerState, HexCoord, Power};
use lablife_solo::engine::get_actor_explorer;
use lablife_solo::modes::{lead_actor, objective_anchors};
use lablife_solo::types::{ArchetypeState, MoveKind, SoloActor, SoloPhase, SoloState};

/// Reusable baseline masks, anchors, nav target, and 5-step outlooks produced during
/// `encode_solo_state_features_with_shared` so `SoloActionEncodeCtx` skips duplicate 5-step DFS
/// and heap `objective_anchors` allocation whenever `active_actor == lead`.
pub(super) struct SharedStateOutlook {
    pub(super) pos_mask: u16,
    pub(super) poison_mask: u16,
    pub(super) sec_mask: u16,
    pub(super) anchors: Vec<HexCoord>,
    pub(super) nav_target: Option<HexCoord>,
    pub(super) active_actor: SoloActor,
    pub(super) active_exp: ExplorerState,
    pub(super) active_pos_mask: u16,
    pub(super) active_poison_mask: u16,
    pub(super) fwd: LookaheadOutlook,
    pub(super) fwd_fp: Option<HexFootprint>,
    pub(super) rev: LookaheadOutlook,
    pub(super) rev_fp: Option<HexFootprint>,
}

/// Strictly **observable-only** GPU-ready state encoder (`STATE_DIM = 384`).
/// Never inspects `draw_pile[known_top .. len-known_bottom]`, `clock_pile`, or `unseen_reserve`!
pub fn encode_solo_state_features(state: &SoloState) -> [f32; STATE_DIM] {
    encode_solo_state_features_with_shared(state, false, false).0
}

pub(super) fn encode_solo_state_features_with_shared(
    state: &SoloState,
    track_fwd_fp: bool,
    track_rev_fp: bool,
) -> ([f32; STATE_DIM], SharedStateOutlook) {
    let mut out = [0.0f32; STATE_DIM];
    // [0..12]: phase one-hot (preserving exact solo-v7b slots 1..=7 and 11; retired 0, 8, 9, 10 stay 0.0!)
    let phase_idx = match state.phase {
        SoloPhase::ChooseTurnOrder => Some(1),
        SoloPhase::PlayCard { .. } => Some(2),
        SoloPhase::ChoosePower { .. } => Some(3),
        SoloPhase::ResolvePower { .. } => Some(4),
        SoloPhase::Move { .. } => Some(5),
        SoloPhase::ChooseSwapGoal { .. } => Some(6),
        SoloPhase::ChooseLuckDiscard { .. } => Some(7),
        SoloPhase::ChooseLead => Some(11),
        SoloPhase::GameOver { .. } => None,
    };
    if let Some(pi) = phase_idx {
        out[pi] = 1.0;
    }

    // [12..24]: core global observable scalars
    out[12] = state.turn as f32 / 40.0;
    out[13] = state.remaining_clock() as f32 / 48.0;
    out[14] = state.board.len() as f32 / 37.0;
    out[15] = state.hand.len() as f32 / 5.0;
    out[16] = state.discard_pile.len() as f32 / 60.0;
    out[17] = f32::from(state.is_sanctuary_active());
    out[18] = f32::from(state.is_sanctuary_on_cooldown());
    out[19] = f32::from(state.turn_played_card);
    out[20] = f32::from(state.turn_moved);
    out[21] = f32::from(state.turn_loud);
    out[22] = f32::from(state.turn_score_gained) / 4.0;
    out[23] = f32::from(state.primary_triggered_hex.is_some());

    // [24..32]: primary explorer state & rotary streaks
    out[24] = f32::from(state.explorer.pos.coord.q) / 6.0;
    out[25] = f32::from(state.explorer.pos.coord.r) / 6.0;
    out[26] = f32::from(state.explorer.pos.world_edge) / 5.0;
    out[27] = state.explorer.pos.portal as u8 as f32 / 2.0;
    out[28] = state.explorer.facing as u8 as f32;
    out[29] = f32::from(state.primary_idle_turns.min(3)) / 3.0;
    out[30] = f32::from(state.partner_idle_turns.min(3)) / 3.0;
    out[31] = if state.telemetry.total_move_phases > 0 {
        state.telemetry.stall_rotary_move_phases as f32 / state.telemetry.total_move_phases as f32
    } else {
        0.0
    };

    // [32..48]: hand power counts
    for &cid in &state.hand {
        for p in state.card(cid).powers {
            out[32 + p.index()] += 0.33;
        }
    }

    // [48..64]: board power density (public)
    let inv_board = if state.board.is_empty() {
        0.0
    } else {
        1.0 / state.board.len() as f32
    };
    for placed in state.board.values() {
        for p in state.card(placed.card_id).powers {
            out[48 + p.index()] += inv_board;
        }
    }

    // [64..80]: discard power counts (public card counting!)
    for &cid in &state.discard_pile {
        for p in state.card(cid).powers {
            out[64 + p.index()] += 0.1;
        }
    }

    // [80..96]: active chain powers mask
    for p in Power::ALL {
        if (state.turn_chain_powers_mask & p.bit()) != 0 {
            out[80 + p.index()] = 1.0;
        }
    }

    // [96..112]: ONLY observable top peeked deck cards (1.0 for immediate flip draw_pile[0],
    // 0.35 for deeper known cards).
    let kt = state.known_top_deck_count.min(state.draw_pile.len());
    for (idx, &cid) in state.draw_pile[..kt].iter().enumerate() {
        let w = if idx == 0 { 1.0 } else { 0.35 };
        for p in state.card(cid).powers {
            out[96 + p.index()] += w;
        }
    }

    // [112..128]: ONLY observable bottom-tucked deck cards
    let len = state.draw_pile.len();
    let kb = state.known_bottom_deck_count.min(len.saturating_sub(kt));
    for &cid in &state.draw_pile[len - kb..] {
        for p in state.card(cid).powers {
            out[112 + p.index()] += 0.5;
        }
    }

    // [128..144]: positive target mask; [144..160]: poison / bust mask; [192..208]: secondary target mask
    let (pos_mask, poison_mask, sec_mask) = observable_target_masks(state);
    for p in Power::ALL {
        if (pos_mask & p.bit()) != 0 {
            out[128 + p.index()] = 1.0;
        }
        if (poison_mask & p.bit()) != 0 {
            out[144 + p.index()] = 1.0;
        }
        if (sec_mask & p.bit()) != 0 {
            out[192 + p.index()] = 1.0;
        }
    }

    // [160..176]: archetype-specific observable state
    write_state_mode_scalars(state, &mut out);

    // [176..180] + [190..192]: uniform `last_placed_coord` context across ALL 4 crowned archetypes
    // (eliminates 100% of Depth-1 `ChoosePower` cache collisions on dist >= 2 placements/rotations!).
    let nav_target = primary_nav_target(state);
    if let Some(lp) = state.last_placed_coord {
        out[176] = f32::from(lp.q) / 6.0;
        out[177] = f32::from(lp.r) / 6.0;
        let ref_coord = nav_target.unwrap_or(state.explorer.pos.coord);
        out[178] = 1.0 / (1.0 + f32::from(hex_distance(lp, ref_coord)));
        if let Some(placed) = state.board.get(&lp) {
            let wm = rotate_portal_mask(
                card_outer_portal_mask(&state.cards, placed.card_id),
                placed.rotation,
            );
            out[179] = f32::from(open_frontier_portals_on(state, lp, wm)) / 4.0;
            out[190] = f32::from(placed.rotation) / 5.0;
            out[191] = f32::from(wm) / 63.0;
        }
    }

    // [180..190]: active SoloPhase::Move context (active actor, remaining steps, MoveKind, flags)
    if let SoloPhase::Move {
        actor,
        steps_remaining,
        kind,
        hit_hazard_this_move,
        entered_other_hex_this_move,
        ..
    } = state.phase
    {
        out[180] = f32::from(matches!(actor, SoloActor::Primary));
        out[181] = f32::from(matches!(actor, SoloActor::Partner));
        out[182] = f32::from(matches!(
            actor,
            SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron
        ));
        out[183] = f32::from(steps_remaining) / 5.0;
        out[184] = f32::from(matches!(kind, MoveKind::Gusto));
        out[185] = f32::from(matches!(kind, MoveKind::Command { .. }));
        // out[186] preserved as 0.0 (retired split_pivot slot) for solo-v7b parity!
        out[187] = f32::from(entered_other_hex_this_move);
        out[188] = f32::from(hit_hazard_this_move);
        out[189] = f32::from(matches!(kind, MoveKind::CursedMarch));
    }

    // [144..152]: per-archetype spatial scalars in permanently-zero poison slots (never clobber [192..208]!).
    write_state_spatial_scalars(state, &mut out);

    // [208..348] (7 × 20 = 140 dims): local 7-hex neighborhood centered on the actively moving
    // actor (including `COMMAND`ed `Patron`/`Rival`/`Hunter`, `[CRITICAL-3]`!).
    let active_actor = match state.phase {
        SoloPhase::Move { actor, .. } => actor,
        SoloPhase::ChooseLead
        | SoloPhase::ChooseTurnOrder
        | SoloPhase::PlayCard { .. }
        | SoloPhase::ChoosePower { .. }
        | SoloPhase::ResolvePower { .. }
        | SoloPhase::ChooseSwapGoal { .. }
        | SoloPhase::ChooseLuckDiscard { .. }
        | SoloPhase::GameOver { .. } => lead_actor(state),
    };
    let active_exp = get_actor_explorer(state, active_actor);
    let eff_poison_mask = poison_mask;
    let (active_pos_mask, active_poison_mask) = match active_actor {
        SoloActor::Partner => (sec_mask, 0),
        SoloActor::Primary | SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {
            (pos_mask, eff_poison_mask)
        }
    };
    let active_trig = match active_actor {
        SoloActor::Partner => {
            if let ArchetypeState::OtherYou(oy) = &state.mode {
                oy.partner_triggered_hex
            } else {
                None
            }
        }
        SoloActor::Primary | SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {
            state.primary_triggered_hex
        }
    };
    let center = active_exp.pos.coord;
    let anchors = objective_anchors(state);
    let mut ring = [center; 7];
    for e in ALL_EDGES {
        ring[1 + e as usize] = neighbor_coord(center, e);
    }
    let center_portal_mask = state.board.get(&center).map_or(0u8, |p| {
        rotate_portal_mask(card_outer_portal_mask(&state.cards, p.card_id), p.rotation)
    });
    for (slot_idx, coord) in ring.into_iter().enumerate() {
        let base = 208 + slot_idx * 20;
        let Some(placed) = state.board.get(&coord) else {
            continue;
        };
        let card = state.card(placed.card_id);
        out[base] = 1.0;
        let wmask = rotate_portal_mask(
            card_outer_portal_mask(&state.cards, placed.card_id),
            placed.rotation,
        );
        for e in ALL_EDGES {
            out[base + 1 + e as usize] = f32::from((wmask & (1u8 << e)) != 0);
        }
        let mut counts = [0u8; 5];
        for t in card.tiles {
            let idx = match t {
                TileType::Wall => 0,
                TileType::Loop => 1,
                TileType::East => 2,
                TileType::West => 3,
                TileType::Fork => 4,
            };
            counts[idx] += 1;
        }
        for k in 0..5 {
            out[base + 7 + k] = f32::from(counts[k]) / 6.0;
        }
        // Edge connectivity to center hex
        out[base + 12] = if slot_idx == 0 {
            1.0
        } else {
            let e = (slot_idx - 1) as u8;
            let opp = opposite_edge(e);
            f32::from((center_portal_mask & (1u8 << e)) != 0 && (wmask & (1u8 << opp)) != 0)
        };
        let cm = card.power_mask();
        out[base + 13] = f32::from((cm & active_pos_mask) != 0);
        out[base + 14] = f32::from((cm & active_poison_mask) != 0);
        out[base + 15] = if matches!(
            active_actor,
            SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron
        ) {
            f32::from(state.explorer.pos.coord == coord)
        } else {
            match &state.mode {
                ArchetypeState::OtherYou(oy) => {
                    let other_c = if matches!(active_actor, SoloActor::Partner) {
                        state.explorer.pos.coord
                    } else {
                        oy.partner.pos.coord
                    };
                    f32::from(other_c == coord)
                }
                ArchetypeState::ShadowHunt(sh) => {
                    f32::from(sh.hunters.iter().any(|h| h.pos.pos.coord == coord))
                }
                ArchetypeState::UsurpersWake(uw) => {
                    f32::from(uw.rival_pawn.is_some_and(|rp| rp.pos.coord == coord))
                }
                ArchetypeState::PatronTour(pt) => f32::from(pt.patron.pos.coord == coord),
            }
        };
        out[base + 16] = f32::from(anchors.contains(&coord) && coord != center);
        out[base + 17] = f32::from(state.has_actor_scored_coord_this_turn(active_actor, coord));
        out[base + 18] = f32::from(active_trig == Some(coord));
        out[base + 19] = f32::from(hex_distance(coord, HexCoord::ORIGIN)) / 6.0;
    }

    // [348..364]: exact 5-step lookahead (forward + reversed)
    let mut fwd_fp = track_fwd_fp.then(HexFootprint::new);
    let fwd = compute_5step_outlook_tracked(
        state,
        active_actor,
        active_exp,
        BoardOverlay2::None,
        active_pos_mask,
        active_poison_mask,
        &anchors,
        nav_target,
        fwd_fp.as_mut(),
    );
    write_outlook_slice(&mut out[348..356], fwd);

    let mut flipped = active_exp;
    flipped.facing = flipped.facing.flip();
    let mut rev_fp = track_rev_fp.then(HexFootprint::new);
    let rev = compute_5step_outlook_tracked(
        state,
        active_actor,
        flipped,
        BoardOverlay2::None,
        active_pos_mask,
        active_poison_mask,
        &anchors,
        nav_target,
        rev_fp.as_mut(),
    );
    write_outlook_slice(&mut out[356..364], rev);

    // [148..156]: PatronTour Panorama / CHARM / Diva / depth-1 Sightline extras
    write_state_patron_sightline_extras(state, pos_mask, &fwd, &rev, &mut out);

    // [364..380]: archetype-specific lookahead, urgency, and BFS features
    let (open_fr, conn_pairs, goal_cnt, poison_cnt, _min_fr_dist) =
        compute_board_maze_health(state, pos_mask, poison_mask, None);
    write_state_mode_tail(state, active_actor, pos_mask, sec_mask, &anchors, &mut out);

    // [380..384]: global maze health across ALL crowned archetypes (anti-MazeSealed & board density!)
    out[380] = (f32::from(open_fr) / 24.0).clamp(0.0, 2.0);
    out[381] = (f32::from(conn_pairs) / 36.0).clamp(0.0, 2.0);
    out[382] = (f32::from(goal_cnt) / 12.0).clamp(0.0, 2.0);
    out[383] = (f32::from(poison_cnt) / 12.0).clamp(0.0, 2.0);

    let shared = SharedStateOutlook {
        pos_mask,
        poison_mask,
        sec_mask,
        anchors,
        nav_target,
        active_actor,
        active_exp,
        active_pos_mask,
        active_poison_mask,
        fwd,
        fwd_fp,
        rev,
        rev_fp,
    };
    (out, shared)
}
