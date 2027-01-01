mod hunter_nav;
mod placement;
mod sightline;

use crate::types::{ArchetypeState, SoloState};
use lablife_rules::graph::{StepOutcome, resolve_outer_neighbor, step_explorer};
use lablife_rules::hex::{ALL_EDGES, neighbor_coord, opposite_edge};
use lablife_rules::types::{
    BOARD_GRID_CELLS, BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, HexCoord, PlaymatSpec,
    board_grid_slot,
};

/// Intra-card reachability and exit-mask helpers re-exported from `lablife_rules::graph`
/// (exact 6×6 local-edge reachability matrices and intra-tile exit queries).
pub use lablife_rules::graph::{
    card_exit_mask, compute_card_reachability, internal_can_reach_exact, internal_reachable_exits,
};

pub use hunter_nav::{
    choose_hunter_branch, deterministic_cursed_branch, find_hunter_relocation,
    find_hunter_relocation_min_dist,
};
pub use placement::{
    best_connected_explorer_on, find_connecting_rotation, first_valid_explorer_on,
    place_setup_card, prioritized_placement_coords,
};
pub use sightline::{
    explorer_sightline_edge, is_on_sightline, is_on_sightline_with_overlay, pick_vista_cw,
    predict_next_sightline_ray_with_overlay, sightline_ray, sightline_ray_with_overlay,
    step_sightline_hex, trace_sightline_coords,
};

/// Fixed-capacity stack set of up to 8 hex coordinates (zero heap allocations in hot MCTS loops!).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoordSet8 {
    items: [HexCoord; 8],
    len: u8,
}

impl Default for CoordSet8 {
    fn default() -> Self {
        Self::new()
    }
}

impl CoordSet8 {
    #[inline]
    pub const fn new() -> Self {
        Self {
            items: [HexCoord::ORIGIN; 8],
            len: 0,
        }
    }

    #[inline]
    pub fn push(&mut self, coord: HexCoord) {
        if !self.contains(&coord) && (self.len as usize) < 8 {
            self.items[self.len as usize] = coord;
            self.len += 1;
        }
    }

    #[inline]
    pub fn extend_from_slice(&mut self, coords: &[HexCoord]) {
        for &c in coords {
            self.push(c);
        }
    }

    #[inline]
    pub fn contains(&self, coord: &HexCoord) -> bool {
        self.as_slice().contains(coord)
    }

    #[inline]
    pub fn as_slice(&self) -> &[HexCoord] {
        &self.items[..self.len as usize]
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Collects every coordinate currently protected by pawns, pinned anchors, or active markers.
pub fn occupied_or_pinned_coords(state: &SoloState) -> CoordSet8 {
    let mut out = CoordSet8::new();
    out.push(state.explorer.pos.coord);
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            out.push(oy.partner.pos.coord);
        }
        ArchetypeState::ShadowHunt(sh) => {
            for h in &sh.hunters {
                out.push(h.pos.pos.coord);
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
            if let Some(rp) = uw.rival_pawn {
                out.push(rp.pos.coord);
            }
        }
        ArchetypeState::PatronTour(pt) => {
            out.push(pt.patron.pos.coord);
        }
    }
    out
}

/// Removes a card from `board`, draining both `card_id` AND any `under_stack` into `discard_pile`
/// (fixes M1: exact 120-card conservation!).
pub fn discard_hex_with_stack(state: &mut SoloState, coord: HexCoord) -> bool {
    let Some(removed) = state.board.remove(&coord) else {
        return false;
    };
    state.discard_pile.push(removed.card_id);
    for &under_id in removed.under_stack_slice() {
        state.discard_pile.push(under_id);
    }
    state.telemetry.cards_eroded += 1;
    true
}

/// Queues a `WakeCollapse`-triggered hex for collapse once no pawn remains on it.
pub fn queue_wake_collapse(state: &mut SoloState, coord: HexCoord) {
    if !state.pending_collapse_coords.contains(&coord) {
        state.pending_collapse_coords.push(coord);
    }
}

/// Collapses every queued `WakeCollapse` hex that is no longer occupied or pinned by any pawn,
/// retaining shared hexes cleanly until the final pawn exits them.
pub fn flush_pending_wake_collapses(state: &mut SoloState) {
    if state.pending_collapse_coords.is_empty() {
        return;
    }
    let occupied = occupied_or_pinned_coords(state);
    let pending = std::mem::take(&mut state.pending_collapse_coords);
    let mut remaining = Vec::new();
    for tc in pending {
        if !state.board.contains_key(&tc) {
            continue;
        }
        if occupied.contains(&tc) {
            if !remaining.contains(&tc) {
                remaining.push(tc);
            }
        } else {
            discard_hex_with_stack(state, tc);
        }
    }
    state.pending_collapse_coords = remaining;
}

/// Helper to execute one `step_explorer` check against `state.board`.
#[inline]
pub fn solo_step_explorer(state: &SoloState, exp: ExplorerState) -> StepOutcome {
    step_explorer(
        &state.board,
        &state.cards,
        exp,
        state.config.common.board.playmat_spec(),
    )
}

/// Returns a neighbor of `coord` with an open edge matching `target_edge` orientation check.
#[inline]
pub fn opposite_world_edge(edge: EdgeIdx) -> EdgeIdx {
    opposite_edge(edge)
}

/// Returns the 6-bit local outer-portal mask for `card_id` (`bit e == 1` iff local edge `e` has an `Outer` portal).
#[inline]
pub fn card_outer_portal_mask(cards: &[CardDef], card_id: CardId) -> u8 {
    let tiles = &cards[(card_id as usize) - 1].tiles;
    let mut mask = 0u8;
    for e in ALL_EDGES {
        if tiles[e as usize].has_outer_portal() {
            mask |= 1u8 << e;
        }
    }
    mask
}

/// Rotates a 6-bit local outer-portal mask into world edges by `rotation` (`0..6`).
#[inline]
pub const fn rotate_portal_mask(mask: u8, rotation: EdgeIdx) -> u8 {
    let r = rotation % 6;
    ((mask << r) | (mask >> (6 - r))) & 0x3F
}

/// Zero-chirality 6-sector compass offset of `to` from `from` relative to `ref_edge` (`0..6`).
/// Returns `0` when `to == from`, else the exact relative clock sector `(best_edge + 6 - ref_edge) % 6`.
#[inline]
pub fn hex_sector_relative(from: HexCoord, to: HexCoord, ref_edge: EdgeIdx) -> u8 {
    if to == from {
        return 0;
    }
    let dq = i32::from(to.q) - i32::from(from.q);
    let dr = i32::from(to.r) - i32::from(from.r);
    let ds = -dq - dr;
    let mut best_edge = 0u8;
    let mut best_dot = i32::MIN;
    for e in ALL_EDGES {
        let nb = neighbor_coord(HexCoord::ORIGIN, e);
        let nq = i32::from(nb.q);
        let nr = i32::from(nb.r);
        let ns = -nq - nr;
        let dot = dq * nq + dr * nr + ds * ns;
        if dot > best_dot {
            best_dot = dot;
            best_edge = e;
        }
    }
    (best_edge + 6 - (ref_edge % 6)) % 6
}

/// Zero-alloc O(1)-bitset stack BFS computing `start`'s connected occupied-hex component on `board`
/// respecting optional `playmat` rim wraparound (used by `on_maze_rival` `WakeCollapse` moat rescues!).
pub fn connected_occupied_component(
    board: &BoardMap,
    start: HexCoord,
    playmat: Option<PlaymatSpec>,
) -> ([HexCoord; 128], usize) {
    let mut comp = [HexCoord::ORIGIN; 128];
    if !board.contains_key(&start) {
        return (comp, 0);
    }
    let mut visited_bits = [0u64; BOARD_GRID_CELLS.div_ceil(64)];
    if let Some(slot) = board_grid_slot(start) {
        visited_bits[slot >> 6] |= 1u64 << (slot & 63);
    }
    comp[0] = start;
    let mut len = 1usize;
    let mut head = 0usize;
    while head < len {
        let cur = comp[head];
        head += 1;
        for e in ALL_EDGES {
            let (nc, _) = resolve_outer_neighbor(cur, e, playmat);
            let already = if let Some(slot) = board_grid_slot(nc) {
                let w = slot >> 6;
                let b = 1u64 << (slot & 63);
                if (visited_bits[w] & b) != 0 {
                    true
                } else {
                    visited_bits[w] |= b;
                    false
                }
            } else {
                comp[..len].contains(&nc)
            };
            if !already && board.contains_key(&nc) && len < comp.len() {
                comp[len] = nc;
                len += 1;
            }
        }
    }
    (comp, len)
}
