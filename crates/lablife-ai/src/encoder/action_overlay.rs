use super::action_ext::{has_imminent_turn_end_hook, preview_playcard_powers};
use super::{ACTION_DIM, EncodedContext};
use crate::heuristic::{
    OutlookMemo, evaluate_move_outlook_and_runway_with_overlay2,
    evaluate_move_outlook_and_runway_with_overlay2_memo,
};
use lablife_core::CardId;
use lablife_rules::engine::{
    board_has_k_disjoint_open_frontier_pairs, has_any_placement_for_hand,
    is_coord_perimeter_shielded, is_player_warded, shares_power_with_goal,
};
use lablife_rules::graph::{
    BoardOverlay2, BoardOverlayEntry, HexFootprint, StealthDestination, card_outer_portal_mask,
    get_stealth_shortcuts,
};
use lablife_rules::hex::{ALL_EDGES, world_to_local_edge};
use lablife_rules::types::{
    BoardModifyScope, DeadlockMode, DevianceMode, ExplorerState, Facing, FreshHexMode, GameAction,
    GamePhase, GameState, HexCoord, KnowHowMode, PlayerId, PlayerState, Power, StealthScoring,
    TilePos, TurnOrderMode,
};

pub(super) struct EncodeScratch {
    outlook_memo: OutlookMemo,
    play_geo_epoch: u32,
    play_geo_cache: [(u32, u64, f32, u8); 64],
}

impl EncodeScratch {
    const fn new() -> Self {
        Self {
            outlook_memo: OutlookMemo::new(),
            play_geo_epoch: 1,
            play_geo_cache: [(0, 0, 0.0, 0); 64],
        }
    }
}

thread_local! {
    static ENCODE_SCRATCH: std::cell::RefCell<EncodeScratch> =
        const { std::cell::RefCell::new(EncodeScratch::new()) };
}

pub(super) fn with_encode_scratch<R>(f: impl FnOnce(&mut EncodeScratch) -> R) -> R {
    ENCODE_SCRATCH.with(|cell| f(&mut cell.borrow_mut()))
}

fn next_player_has_any_placement(state: &GameState) -> bool {
    let next_idx = (state.active_player_index as usize + 1) % state.players.len();
    let next_hand = &state.players[next_idx].hand;
    next_hand.is_empty() || has_any_placement_for_hand(state, next_hand)
}

fn next_player_has_open_frontier_pairs(state: &GameState, k: usize) -> bool {
    if state.ruleset.placement_scope != BoardModifyScope::AnyBoard {
        return false;
    }
    let next_idx = (state.active_player_index as usize + 1) % state.players.len();
    let next_hand = &state.players[next_idx].hand;
    next_hand.is_empty()
        || (next_hand
            .iter()
            .any(|&cid| card_outer_portal_mask(&state.cards, cid) != 0)
            && board_has_k_disjoint_open_frontier_pairs(state, k))
}

/// Per-leaf hoisted invariants and lazy O(1) deadlock / Stealth BFS caches shared across all
/// actions encoded for one `GameState` leaf.
pub(super) struct LeafOverlayState {
    end_turn_overlay_blocked: bool,
    turn_end_deadlock_impossible: bool,
    play_geo_initialized: bool,
    board_power_safe_cache: Option<bool>,
    non_board_end_turn_safe_cache: Option<bool>,
    stealth_empty_frontier_safe_cache: Option<bool>,
    inh_coords: [HexCoord; 6],
    inh_len: usize,
    stealth_shortcuts_cache: Option<Vec<StealthDestination>>,
}

impl LeafOverlayState {
    pub(super) fn new(state: &GameState) -> Self {
        let rs = &state.ruleset;
        let any_ward_expiring = state
            .players
            .iter()
            .any(|p| p.ward_until_turn == state.turn + 1);
        let end_turn_overlay_blocked = has_imminent_turn_end_hook(state)
            || state.sudden_death
            || state.draw_pile.len() < 2
            || any_ward_expiring;
        let turn_end_deadlock_impossible = rs.deadlock_mode != DeadlockMode::DrawTie
            || (rs.turn_order_mode == TurnOrderMode::MoveThenPlay && !rs.mid_stride_play)
            || !state.turn_moved;

        let (mut inh_coords, mut inh_len) = ([HexCoord::ORIGIN; 6], 0usize);
        for p in &state.players {
            if let Some(ex) = p.explorer
                && inh_len < 6
                && !inh_coords[..inh_len].contains(&ex.pos.coord)
            {
                inh_coords[inh_len] = ex.pos.coord;
                inh_len += 1;
            }
        }
        Self {
            end_turn_overlay_blocked,
            turn_end_deadlock_impossible,
            play_geo_initialized: false,
            board_power_safe_cache: None,
            non_board_end_turn_safe_cache: None,
            stealth_empty_frontier_safe_cache: None,
            inh_coords,
            inh_len,
            stealth_shortcuts_cache: None,
        }
    }

    #[inline]
    pub(super) fn is_inhabited(&self, c: HexCoord) -> bool {
        self.inh_coords[..self.inh_len].contains(&c)
    }

    pub(super) fn can_overlay_board_power(&mut self, state: &GameState) -> bool {
        let (blocked, impossible) = (
            self.end_turn_overlay_blocked,
            self.turn_end_deadlock_impossible,
        );
        *self.board_power_safe_cache.get_or_insert_with(|| {
            !blocked && (impossible || next_player_has_open_frontier_pairs(state, 3))
        })
    }

    pub(super) fn can_overlay_non_board_end_turn(&mut self, state: &GameState) -> bool {
        let (blocked, impossible) = (
            self.end_turn_overlay_blocked,
            self.turn_end_deadlock_impossible,
        );
        *self
            .non_board_end_turn_safe_cache
            .get_or_insert_with(|| !blocked && (impossible || next_player_has_any_placement(state)))
    }

    pub(super) fn can_overlay_stealth_end_turn(
        &mut self,
        state: &GameState,
        dest_coord: HexCoord,
        src_coord: HexCoord,
    ) -> bool {
        if self.end_turn_overlay_blocked {
            return false;
        }
        if self.turn_end_deadlock_impossible {
            return true;
        }
        if dest_coord == src_coord {
            return next_player_has_any_placement(state);
        }
        *self
            .stealth_empty_frontier_safe_cache
            .get_or_insert_with(|| next_player_has_open_frontier_pairs(state, 1))
    }
}

#[derive(Clone, Copy)]
enum TouchedCoords {
    One(HexCoord),
    Two(HexCoord, HexCoord),
}

impl TouchedCoords {
    #[inline]
    fn hits(self, fp: &HexFootprint) -> bool {
        match self {
            Self::One(c) => fp.contains(c),
            Self::Two(c0, c1) => fp.contains_any_two(c0, c1),
        }
    }
}

#[derive(Clone, Copy)]
struct BoardOverlaySpec {
    overlay: BoardOverlay2,
    touched: TouchedCoords,
    added_card: Option<CardId>,
    removed_card: Option<CardId>,
    play_geo: Option<(u64, Option<usize>)>,
}

impl BoardOverlaySpec {
    const fn no_card_change(overlay: BoardOverlay2, touched: TouchedCoords) -> Self {
        Self {
            overlay,
            touched,
            added_card: None,
            removed_card: None,
            play_geo: None,
        }
    }
}

/// Unified zero-clone overlay delta evaluator serving all 6 board-mutating fast paths
/// (`PlayCard`, `PowerLogic`, `PowerBrawn`, `PowerDeviance`, `PowerKnowHow`, `PowerCreativity`).
fn apply_board_overlay_deltas(
    state: &GameState,
    ctx: &EncodedContext,
    spec: BoardOverlaySpec,
    leaf: &mut LeafOverlayState,
    scratch: &mut EncodeScratch,
    a: &mut [f32; ACTION_DIM],
) {
    let steps = lablife_rules::STEPS_PER_MOVE;
    let actor_id = ctx.actor_id;

    if spec.play_geo.is_some() && !leaf.play_geo_initialized {
        scratch.play_geo_epoch = scratch.play_geo_epoch.wrapping_add(1);
        if scratch.play_geo_epoch == 0 {
            scratch.play_geo_cache.iter_mut().for_each(|s| s.0 = 0);
            scratch.play_geo_epoch = 1;
        }
        leaf.play_geo_initialized = true;
    }
    let geo_ep = scratch.play_geo_epoch;

    let mut eval_player_delta = |p: &PlayerState| -> (f32, f32, i32) {
        let pi = p.id as usize;
        let m_new = spec
            .added_card
            .is_some_and(|cid| shares_power_with_goal(state, p, cid));
        let m_old = spec
            .removed_card
            .is_some_and(|cid| shares_power_with_goal(state, p, cid));
        let md = i32::from(m_new) - i32::from(m_old);
        let Some(ex) = p.explorer else {
            return (0.0, 0.0, md);
        };
        if !(spec.touched.hits(&ctx.footprints[pi]) || (ctx.matches_before_u32[pi] <= 2 && md != 0))
        {
            return (0.0, 0.0, md);
        }
        let m_after = (ctx.matches_before_u32[pi] as i32 + md).max(0) as u32;
        let (out_after, rw_after) = if let Some((world_tiles_18, Some(cslot))) = spec.play_geo {
            let gkey = (1u64 << 63)
                | u64::from(p.id)
                | ((cslot as u64) << 3)
                | (world_tiles_18 << 13)
                | (u64::from(m_new) << 31)
                | (u64::from(m_after.min(7)) << 32);
            let idx = (gkey.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 58) as usize;
            let entry = scratch.play_geo_cache[idx];
            if entry.0 == geo_ep && entry.1 == gkey {
                (entry.2, entry.3)
            } else {
                let res = evaluate_move_outlook_and_runway_with_overlay2_memo(
                    state,
                    p.id,
                    ex,
                    steps,
                    true,
                    2,
                    spec.overlay,
                    Some(m_after),
                    &mut scratch.outlook_memo,
                );
                scratch.play_geo_cache[idx] = (geo_ep, gkey, res.0, res.1);
                res
            }
        } else {
            evaluate_move_outlook_and_runway_with_overlay2_memo(
                state,
                p.id,
                ex,
                steps,
                true,
                2,
                spec.overlay,
                Some(m_after),
                &mut scratch.outlook_memo,
            )
        };
        (
            ((out_after - ctx.outlook_before[pi]) / 5.0).clamp(-1.5, 1.5),
            ((rw_after as f32 - ctx.runway_before[pi]) / 5.0).clamp(-1.0, 1.0),
            md,
        )
    };

    let (my_od, my_rd, my_md) = eval_player_delta(&state.players[actor_id as usize]);
    a[50] = my_od;
    a[51] = my_rd;
    if my_md != 0 {
        a[52] = (my_md as f32) * 0.2;
    }

    let (mut w_out_d, mut w_rw_d) = (0.0f32, 0.0f32);
    for p in &state.players {
        if p.id == actor_id {
            continue;
        }
        let (od, rd, opp_md) = eval_player_delta(p);
        let w = ctx.opp_weights[p.id as usize];
        w_out_d += w * od;
        w_rw_d += w * rd;
        if Some(p.id) == ctx.t1_opt || Some(p.id) == ctx.t2_opt {
            let base = if Some(p.id) == ctx.t1_opt { 54 } else { 58 };
            a[base] = od;
            a[base + 1] = rd;
            if opp_md != 0 {
                a[base + 2] = (opp_md as f32) * 0.2;
            }
        }
    }
    a[62] = (w_out_d * ctx.inv_opp_w).clamp(-1.5, 1.5);
    a[63] = (w_rw_d * ctx.inv_opp_w).clamp(-1.0, 1.0);
}

fn resolve_board_overlay_spec(
    state: &GameState,
    action: GameAction,
    actor_id: PlayerId,
    can_overlay_playcard_stack: bool,
    leaf: &mut LeafOverlayState,
) -> Option<(BoardOverlaySpec, Option<(CardId, usize)>)> {
    let rs = &state.ruleset;
    if let GameAction::PlayCard {
        card_id,
        coord,
        rotation,
    } = action
    {
        if rotation >= 6
            || !matches!(state.phase, GamePhase::PlayCard { .. })
            || (state.board.contains_key(&coord) && !can_overlay_playcard_stack)
        {
            return None;
        }
        let old_card_id = state.board.get(&coord).map(|p| p.card_id);
        let tiles = &state.card(card_id).tiles;
        let mut world_tiles_18 = 0u64;
        for e in ALL_EDGES {
            world_tiles_18 |= (tiles[world_to_local_edge(e, rotation) as usize] as u64) << (e * 3);
        }
        let board_len_after = if old_card_id.is_some() {
            state.board.len()
        } else {
            state.board.len() + 1
        };
        return Some((
            BoardOverlaySpec {
                overlay: BoardOverlay2::single_placed(coord, card_id, rotation),
                touched: TouchedCoords::One(coord),
                added_card: Some(card_id),
                removed_card: old_card_id,
                play_geo: Some((world_tiles_18, lablife_rules::types::board_grid_slot(coord))),
            },
            Some((card_id, board_len_after)),
        ));
    }

    let GamePhase::ResolvePower { pending, .. } = &state.phase else {
        return None;
    };
    if rs.is_power_disabled(pending.power) {
        return None;
    }
    let is_modifiable =
        |c: HexCoord| !leaf.is_inhabited(c) && !is_coord_perimeter_shielded(state, c);
    let unstacked = |c: HexCoord| {
        state
            .board
            .get(&c)
            .filter(|p| p.under_stack_slice().is_empty())
    };

    let spec = if let GameAction::PowerLogic { coord, rotation } = action
        && rotation < 6
        && pending.power == Power::Logic
        && is_modifiable(coord)
        && let Some(placed) = state.board.get(&coord)
        && placed.rotation != rotation
    {
        BoardOverlaySpec::no_card_change(
            BoardOverlay2::single_placed(coord, placed.card_id, rotation),
            TouchedCoords::One(coord),
        )
    } else if let GameAction::PowerBrawn { from, to, rotation } = action
        && rotation < 6
        && pending.power == Power::Brawn
        && is_modifiable(from)
        && !state.board.contains_key(&to)
        && let Some(placed_from) = unstacked(from)
    {
        BoardOverlaySpec::no_card_change(
            BoardOverlay2::Two(
                BoardOverlayEntry::Removed { coord: from },
                BoardOverlayEntry::Placed {
                    coord: to,
                    card_id: placed_from.card_id,
                    rotation,
                },
            ),
            TouchedCoords::Two(from, to),
        )
    } else if let GameAction::PowerDeviance {
        coord_a,
        coord_b,
        rotation_a,
        rotation_b,
    } = action
        && rotation_a < 6
        && rotation_b < 6
        && coord_a != coord_b
        && pending.power == Power::Deviance
        && rs.deviance_mode != DevianceMode::Sanctuary
        && is_modifiable(coord_a)
        && is_modifiable(coord_b)
        && let (Some(pa), Some(pb)) = (unstacked(coord_a), unstacked(coord_b))
    {
        BoardOverlaySpec::no_card_change(
            BoardOverlay2::Two(
                BoardOverlayEntry::Placed {
                    coord: coord_a,
                    card_id: pb.card_id,
                    rotation: rotation_a,
                },
                BoardOverlayEntry::Placed {
                    coord: coord_b,
                    card_id: pa.card_id,
                    rotation: rotation_b,
                },
            ),
            TouchedCoords::Two(coord_a, coord_b),
        )
    } else if let GameAction::PowerKnowHow { coord } = action
        && pending.power == Power::KnowHow
        && rs.know_how_mode != KnowHowMode::Sanctuary
        && is_modifiable(coord)
        && (rs.know_how_mode == KnowHowMode::RemoveOnly
            || (rs.know_how_mode == KnowHowMode::RemoveAndDraw && state.draw_pile.len() >= 3))
        && let Some(removed_p) = unstacked(coord)
    {
        BoardOverlaySpec {
            overlay: BoardOverlay2::single_removed(coord),
            touched: TouchedCoords::One(coord),
            added_card: None,
            removed_card: Some(removed_p.card_id),
            play_geo: None,
        }
    } else if let GameAction::PowerCreativity {
        hand_card_id,
        target: target_coord,
        rotation,
    } = action
        && rotation < 6
        && pending.power == Power::Creativity
        && is_modifiable(target_coord)
        && state.players[actor_id as usize]
            .hand
            .contains(&hand_card_id)
        && let Some(old_p) = state.board.get(&target_coord)
    {
        BoardOverlaySpec {
            overlay: BoardOverlay2::single_placed(target_coord, hand_card_id, rotation),
            touched: TouchedCoords::One(target_coord),
            added_card: Some(hand_card_id),
            removed_card: Some(old_p.card_id),
            play_geo: None,
        }
    } else {
        return None;
    };

    leaf.can_overlay_board_power(state).then_some((spec, None))
}

/// Attempts zero-clone overlay encoding for all 6 board-mutating actions (`PlayCard`, `PowerLogic`,
/// `PowerBrawn`, `PowerDeviance`, `PowerKnowHow`, `PowerCreativity`). Returns `true` when handled.
#[allow(clippy::too_many_arguments)]
pub(super) fn try_encode_board_overlay_action(
    state: &GameState,
    action: GameAction,
    ctx: &EncodedContext,
    actions_known_legal: bool,
    can_overlay_playcard_stack: bool,
    leaf: &mut LeafOverlayState,
    scratch: &mut EncodeScratch,
    a: &mut [f32; ACTION_DIM],
) -> bool {
    if !actions_known_legal {
        return false;
    }
    let Some((spec, play_preview)) = resolve_board_overlay_spec(
        state,
        action,
        ctx.actor_id,
        can_overlay_playcard_stack,
        leaf,
    ) else {
        return false;
    };
    apply_board_overlay_deltas(state, ctx, spec, leaf, scratch, a);
    if let Some((card_id, board_len_after)) = play_preview {
        let me = &state.players[ctx.actor_id as usize];
        let pv = preview_playcard_powers(
            state,
            ctx.actor_id,
            card_id,
            ctx.t1_opt,
            me.hand.len().saturating_sub(1),
            board_len_after,
        );
        a[64..68].copy_from_slice(&pv);
    }
    true
}

/// Shared remaining-hand quality encoder (`a[91..94]`) for both `DiscardHandCard` fast path and
/// `DiscardHandCard` / `PowerCreativityMarket` post-action fallback.
#[inline]
pub(super) fn encode_hand_quality(
    state: &GameState,
    player: &PlayerState,
    skip_first: Option<CardId>,
    a: &mut [f32; ACTION_DIM],
) {
    let (mut skipped, mut kept) = (false, 0usize);
    let (mut hm, mut pmask, mut hexits) = (0.0f32, 0u16, 0.0f32);
    for &cid in &player.hand {
        if !skipped && skip_first == Some(cid) {
            skipped = true;
            continue;
        }
        kept += 1;
        if shares_power_with_goal(state, player, cid) {
            hm += 1.0;
        }
        let c = state.card(cid);
        pmask |= c.power_mask();
        hexits += c.tiles.iter().filter(|t| t.has_outer_portal()).count() as f32;
    }
    if kept > 0 {
        let hlen = kept as f32;
        a[91] = (hm / hlen).clamp(0.0, 1.0);
        a[92] = (pmask.count_ones() as f32 / (hlen * 2.0)).clamp(0.0, 1.0);
        a[93] = (hexits / (hlen * 6.0)).clamp(0.0, 1.0);
    }
}

/// Zero-clone `PowerStealth` fast path (`AllEntered` AND `DestinationOnly`).
#[allow(clippy::too_many_arguments)]
pub(super) fn try_encode_stealth_fast_path(
    state: &GameState,
    ctx: &EncodedContext,
    dest: TilePos,
    facing: Facing,
    target: f32,
    leaf: &mut LeafOverlayState,
    a: &mut [f32; ACTION_DIM],
) -> bool {
    let (rs, actor_id, ai) = (&state.ruleset, ctx.actor_id, ctx.actor_id as usize);
    let Some(ex) = state.players[ai].explorer else {
        return false;
    };
    if !matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
        if pending.power == Power::Stealth && !rs.is_power_disabled(Power::Stealth))
        || !leaf.can_overlay_stealth_end_turn(state, dest.coord, ex.pos.coord)
    {
        return false;
    }
    let shortcuts = leaf.stealth_shortcuts_cache.get_or_insert_with(|| {
        get_stealth_shortcuts(
            &state.board,
            &state.cards,
            ex.pos,
            rs.stealth_allow_revisit_card,
        )
    });
    let Some(sc) = shortcuts.iter().find(|s| s.dest == dest) else {
        return false;
    };

    let (match_pts, mismatch_pts, allow_neg) = (
        state.effective_match_points(),
        rs.mismatch_points,
        rs.allow_negative_scores,
    );
    let warded = is_player_warded(state, actor_id);
    let mut cur_score = ctx.scores_before[ai];
    let mut local_scored = [HexCoord { q: 0, r: 0 }; 8];
    let (mut local_scored_len, mut local_overflow) = (0usize, false);

    let coords_slice: &[HexCoord] = match rs.stealth_scoring {
        StealthScoring::AllEntered => sc.entered_coords.as_slice(),
        StealthScoring::DestinationOnly => {
            if sc.dest.coord == ex.pos.coord {
                &[]
            } else {
                std::slice::from_ref(&sc.dest.coord)
            }
        }
    };

    for &coord in coords_slice {
        let Some(placed) = state.board.get(&coord) else {
            continue;
        };
        let raw_delta = if shares_power_with_goal(state, &state.players[ai], placed.card_id) {
            if rs.fresh_hex_mode == FreshHexMode::Off {
                match_pts
            } else if state.turn_scored_coords.contains(&(actor_id, coord))
                || local_scored[..local_scored_len].contains(&coord)
            {
                0
            } else if local_scored_len < local_scored.len() {
                local_scored[local_scored_len] = coord;
                local_scored_len += 1;
                match_pts
            } else {
                local_overflow = true;
                break;
            }
        } else {
            mismatch_pts
        };
        let delta = if warded && raw_delta < 0 {
            0
        } else {
            raw_delta
        };
        let next_raw = cur_score.saturating_add(delta);
        cur_score = if allow_neg { next_raw } else { next_raw.max(0) };
    }

    let stealth_team_score = if state.is_twin_explorers
        && rs.two_player_mode == lablife_rules::types::TwoPlayerMode::TwinExplorersSum
    {
        cur_score + state.players[ai ^ 2].score
    } else {
        cur_score
    };
    if local_overflow
        || (!state.turn_moved && local_scored_len != 0)
        || stealth_team_score >= state.effective_target_points()
    {
        return false;
    }

    a[49] = ((cur_score - ctx.scores_before[ai]) as f32 / target).clamp(-1.0, 1.0);
    let (my_out_after, my_rw_after_u8) = evaluate_move_outlook_and_runway_with_overlay2(
        state,
        actor_id,
        ExplorerState { pos: dest, facing },
        lablife_rules::STEPS_PER_MOVE,
        true,
        2,
        BoardOverlay2::None,
        Some(ctx.matches_before_u32[ai]),
        None,
    );
    a[50] = ((my_out_after - ctx.outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
    a[51] = ((my_rw_after_u8 as f32 - ctx.runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
    true
}
