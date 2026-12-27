use super::{
    get_world_tile_type, resolve_outer_neighbor, tile_internal_exits, BoardOverlay2,
    BoardOverlayEntry,
};
use crate::hex::{ccw_edge, cw_edge, world_to_local_edge, ALL_EDGES};
use crate::types::{
    board_grid_slot, BoardMap, CardDef, CardId, ConnectivityMode, EdgeIdx, Facing, HexCoord,
    PlacedCard, PlaymatSpec, Portal, TileLoop,
};
use std::collections::{BTreeSet, HashSet, VecDeque};

#[inline]
const fn internal_state_id(edge: EdgeIdx, portal: Portal, facing: Facing) -> usize {
    let pi = match portal {
        Portal::Outer => 0,
        Portal::Ccw => 1,
        Portal::Cw => 2,
    };
    let fi = match facing {
        Facing::In => 0,
        Facing::Out => 1,
    };
    (edge as usize) * 6 + pi * 2 + fi
}

/// Stack-allocated 36-state intra-card DFS starting at `(start_edge, start_portal, start_facing)`.
/// Invokes `visit(edge, portal, facing)` on each popped state; returning `true` terminates early.
fn visit_internal_states(
    tiles: TileLoop,
    start_edge: EdgeIdx,
    start_portal: Portal,
    start_facing: Facing,
    mut visit: impl FnMut(EdgeIdx, Portal, Facing) -> bool,
) -> bool {
    let mut visited = [false; 36];
    let mut stack = [(0u8, Portal::Outer, Facing::In); 36];
    let init = internal_state_id(start_edge, start_portal, start_facing);
    visited[init] = true;
    stack[0] = (start_edge, start_portal, start_facing);
    let mut sp = 1usize;

    while sp > 0 {
        sp -= 1;
        let (e, p, f) = stack[sp];
        if visit(e, p, f) {
            return true;
        }
        if f == Facing::Out {
            let (ne, np) = match p {
                Portal::Outer => continue,
                Portal::Ccw => (ccw_edge(e), Portal::Cw),
                Portal::Cw => (cw_edge(e), Portal::Ccw),
            };
            let id = internal_state_id(ne, np, Facing::In);
            if !visited[id] {
                visited[id] = true;
                stack[sp] = (ne, np, Facing::In);
                sp += 1;
            }
        } else {
            for &np in tile_internal_exits(tiles[e as usize], p) {
                let id = internal_state_id(e, np, Facing::Out);
                if !visited[id] {
                    visited[id] = true;
                    stack[sp] = (e, np, Facing::Out);
                    sp += 1;
                }
            }
        }
    }
    false
}

/// Returns the bitmask of local exit edges (`Outer, Out`) reachable from an arbitrary internal
/// starting `(local_edge, portal, facing)` inside a single card without exiting the card.
pub fn internal_reachable_exits(
    tiles: &TileLoop,
    start_edge: EdgeIdx,
    start_portal: Portal,
    start_facing: Facing,
) -> u8 {
    let mut exits = 0u8;
    visit_internal_states(*tiles, start_edge, start_portal, start_facing, |e, p, f| {
        if f == Facing::Out && p == Portal::Outer {
            exits |= 1u8 << e;
        }
        false
    });
    exits
}

/// Checks whether entering `tiles` at `(entry_local_edge, Outer, In)` can reach exact target
/// `(target_local_edge, target_portal, target_facing)` internally without exiting the card.
pub fn internal_can_reach_exact(
    tiles: &TileLoop,
    entry_local_edge: EdgeIdx,
    target_local_edge: EdgeIdx,
    target_portal: Portal,
    target_facing: Facing,
) -> bool {
    if target_portal == Portal::Outer && target_facing == Facing::In {
        return entry_local_edge == target_local_edge;
    }
    if !tiles[entry_local_edge as usize].has_outer_portal() {
        return false;
    }
    let goal_id = internal_state_id(target_local_edge, target_portal, target_facing);
    visit_internal_states(
        *tiles,
        entry_local_edge,
        Portal::Outer,
        Facing::In,
        |e, p, f| internal_state_id(e, p, f) == goal_id,
    )
}

/// Computes per-entry-edge local exit masks `[u8; 6]` where bit `exit_edge` is set iff
/// `(entry_local_edge, Outer, In)` reaches `(exit_local_edge, Outer, Out)` inside `tiles`.
pub fn compute_card_reachability(tiles: &TileLoop) -> [u8; 6] {
    let mut reach = [0u8; 6];
    for entry_edge in ALL_EDGES {
        if !tiles[entry_edge as usize].has_outer_portal() {
            continue;
        }
        reach[entry_edge as usize] =
            internal_reachable_exits(tiles, entry_edge, Portal::Outer, Facing::In);
    }
    reach
}

/// World-edge exit mask reachable from `entry_world_edge` (entering `Outer, In`).
#[inline]
pub fn card_exit_mask(placed: &PlacedCard, cards: &[CardDef], entry_world_edge: EdgeIdx) -> u8 {
    let rot = placed.rotation % 6;
    let local_entry = world_to_local_edge(entry_world_edge % 6, rot);
    let reach = compute_card_reachability(&cards[(placed.card_id as usize) - 1].tiles);
    rotate_portal_mask(reach[local_entry as usize], rot)
}

pub fn get_path_connected_neighbors(
    board: &BoardMap,
    cards: &[CardDef],
    coord: HexCoord,
    playmat_radius: Option<PlaymatSpec>,
) -> Vec<HexCoord> {
    let Some(placed) = board.get(&coord) else {
        return Vec::new();
    };
    let mut connected = Vec::with_capacity(6);
    for edge in ALL_EDGES {
        let my_type = get_world_tile_type(placed, cards, edge);
        if !my_type.has_outer_portal() {
            continue;
        }
        let (n_coord, target_edge) = resolve_outer_neighbor(placed.coord, edge, playmat_radius);
        let Some(neighbor) = board.get(&n_coord) else {
            continue;
        };
        let n_type = get_world_tile_type(neighbor, cards, target_edge);
        if n_type.has_outer_portal() && !connected.contains(&n_coord) {
            connected.push(n_coord);
        }
    }
    connected
}

/// Computes a 6-bit mask of world edges `e in 0..6` where the neighbor across `e` (including
/// playmat rim wraps) is present on `board` and exposes an outer portal back into `coord`.
#[inline]
pub fn compute_neighbor_portal_mask(
    board: &BoardMap,
    cards: &[CardDef],
    coord: HexCoord,
    playmat_radius: Option<PlaymatSpec>,
) -> u8 {
    neighbor_outer_portal_mask(board, cards, coord, None, playmat_radius)
}

/// Computes a 6-bit local outer-portal mask for `card_id`, and rotates it by `rotation` (`0..6`).
#[inline]
pub fn card_outer_portal_mask(cards: &[CardDef], card_id: CardId) -> u8 {
    let card = &cards[(card_id as usize) - 1];
    let mut mask = 0u8;
    for edge in ALL_EDGES {
        if card.tiles[edge as usize].has_outer_portal() {
            mask |= 1u8 << edge;
        }
    }
    mask
}

#[inline]
pub const fn rotate_portal_mask(local_mask: u8, rotation: EdgeIdx) -> u8 {
    ((local_mask << (rotation % 6)) | (local_mask >> (6 - (rotation % 6)))) & 0x3F
}

/// 6-bit world-edge mask of neighbors around `coord` (excluding `excluded`) that expose an outer
/// portal facing back into `coord`.
#[inline]
#[must_use]
pub fn neighbor_outer_portal_mask(
    board: &BoardMap,
    cards: &[CardDef],
    coord: HexCoord,
    excluded: Option<HexCoord>,
    playmat_radius: Option<PlaymatSpec>,
) -> u8 {
    let mut mask = 0u8;
    for edge in ALL_EDGES {
        let (n_coord, target_edge) = resolve_outer_neighbor(coord, edge, playmat_radius);
        if excluded == Some(n_coord) {
            continue;
        }
        let Some(n) = board.get(&n_coord) else {
            continue;
        };
        if cards[(n.card_id as usize) - 1].tiles
            [world_to_local_edge(target_edge, n.rotation) as usize]
            .has_outer_portal()
        {
            mask |= 1u8 << edge;
        }
    }
    mask
}

/// Returns `(base_mask_excluding_other, [(world_edge_on_coord, target_edge_on_other); len])` so
/// `Power::Deviance` can check all 36 `(rot_a, rot_b)` swaps in O(1) bitwise ops without
/// repeating 432 `board.get` lookups per hex pair!
#[inline]
#[must_use]
pub fn neighbor_outer_portal_mask_with_peer(
    board: &BoardMap,
    cards: &[CardDef],
    coord: HexCoord,
    peer: HexCoord,
    playmat_radius: Option<PlaymatSpec>,
) -> (u8, [(EdgeIdx, EdgeIdx); 6], usize) {
    let mut base_mask = 0u8;
    let mut peer_links = [(0u8, 0u8); 6];
    let mut link_len = 0usize;
    for edge in ALL_EDGES {
        let (n_coord, target_edge) = resolve_outer_neighbor(coord, edge, playmat_radius);
        if n_coord == peer {
            peer_links[link_len] = (edge, target_edge);
            link_len += 1;
            continue;
        }
        let Some(n) = board.get(&n_coord) else {
            continue;
        };
        if cards[(n.card_id as usize) - 1].tiles
            [world_to_local_edge(target_edge, n.rotation) as usize]
            .has_outer_portal()
        {
            base_mask |= 1u8 << edge;
        }
    }
    (base_mask, peer_links, link_len)
}

/// Fast zero-allocation connectivity check matching TS `hasAnyPathConnectionAt`.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn has_any_path_connection_at(
    board: &BoardMap,
    cards: &[CardDef],
    card_id: CardId,
    coord: HexCoord,
    rotation: EdgeIdx,
    excluded: Option<HexCoord>,
    override_card: Option<(HexCoord, CardId, EdgeIdx)>,
    playmat_radius: Option<PlaymatSpec>,
) -> bool {
    let card = &cards[(card_id as usize) - 1];
    for edge in ALL_EDGES {
        let my_type = card.tiles[world_to_local_edge(edge, rotation) as usize];
        if !my_type.has_outer_portal() {
            continue;
        }
        let (n_coord, target_edge) = resolve_outer_neighbor(coord, edge, playmat_radius);
        if excluded == Some(n_coord) {
            continue;
        }
        let (n_card_id, n_rot) = if let Some((oc, oid, orot)) = override_card {
            if n_coord == oc {
                (oid, orot)
            } else {
                match board.get(&n_coord) {
                    Some(n) => (n.card_id, n.rotation),
                    None => continue,
                }
            }
        } else {
            match board.get(&n_coord) {
                Some(n) => (n.card_id, n.rotation),
                None => continue,
            }
        };
        let n_type =
            cards[(n_card_id as usize) - 1].tiles[world_to_local_edge(target_edge, n_rot) as usize];
        if n_type.has_outer_portal() {
            return true;
        }
    }
    false
}

#[inline]
fn overlay_board_len(board: &BoardMap, overlay: BoardOverlay2) -> usize {
    let mut len = board.len() as isize;
    let apply = |len: &mut isize, e: BoardOverlayEntry| {
        let existed = board.contains_key(&e.coord());
        match e {
            BoardOverlayEntry::Placed { .. } if !existed => *len += 1,
            BoardOverlayEntry::Removed { .. } if existed => *len -= 1,
            BoardOverlayEntry::Placed { .. } | BoardOverlayEntry::Removed { .. } => {}
        }
    };
    match overlay {
        BoardOverlay2::None => {}
        BoardOverlay2::One(e0) => apply(&mut len, e0),
        BoardOverlay2::Two(e0, e1) => {
            apply(&mut len, e0);
            if e1.coord() != e0.coord() {
                apply(&mut len, e1);
            }
        }
    }
    len.max(0) as usize
}

#[inline]
const fn overlay_placed_coords(overlay: BoardOverlay2) -> [Option<HexCoord>; 2] {
    match overlay {
        BoardOverlay2::None => [None, None],
        BoardOverlay2::One(e0) => match e0 {
            BoardOverlayEntry::Placed { coord, .. } => [Some(coord), None],
            BoardOverlayEntry::Removed { .. } => [None, None],
        },
        BoardOverlay2::Two(e0, e1) => [
            match e0 {
                BoardOverlayEntry::Placed { coord, .. } => Some(coord),
                BoardOverlayEntry::Removed { .. } => None,
            },
            match e1 {
                BoardOverlayEntry::Placed { coord, .. } => Some(coord),
                BoardOverlayEntry::Removed { .. } => None,
            },
        ],
    }
}

/// Zero-allocation check for whether `coord` (under `overlay`) has at least one path-connected
/// neighbor across any outer portal (including playmat rim wraps).
#[inline]
#[must_use]
pub fn has_any_path_connection_overlay2(
    board: &BoardMap,
    cards: &[CardDef],
    coord: HexCoord,
    overlay: BoardOverlay2,
    playmat_radius: Option<PlaymatSpec>,
) -> bool {
    let Some((card_id, rotation)) = overlay.resolve(board, coord) else {
        return false;
    };
    let card = &cards[(card_id as usize) - 1];
    for edge in ALL_EDGES {
        if !card.tiles[world_to_local_edge(edge, rotation) as usize].has_outer_portal() {
            continue;
        }
        let (n_coord, target_edge) = resolve_outer_neighbor(coord, edge, playmat_radius);
        let Some((n_card_id, n_rot)) = overlay.resolve(board, n_coord) else {
            continue;
        };
        if cards[(n_card_id as usize) - 1].tiles
            [world_to_local_edge(target_edge, n_rot) as usize]
            .has_outer_portal()
        {
            return true;
        }
    }
    false
}

/// Zero-allocation connectivity validator supporting up to 2 overlaid card mutations/removals.
pub fn is_board_connectivity_valid_with_overlay2(
    board: &BoardMap,
    cards: &[CardDef],
    touched: &[HexCoord],
    mode: ConnectivityMode,
    playmat_radius: Option<PlaymatSpec>,
    overlay: BoardOverlay2,
) -> bool {
    let eff_len = overlay_board_len(board, overlay);
    if eff_len <= 1 {
        return true;
    }

    match mode {
        ConnectivityMode::TouchedOnly => {
            for &coord in touched {
                if overlay.resolve(board, coord).is_none() {
                    continue;
                }
                if !has_any_path_connection_overlay2(board, cards, coord, overlay, playmat_radius) {
                    return false;
                }
            }
            true
        }
        ConnectivityMode::AllCards => {
            let mut seen_grid = [0u64; 9];
            let mut overflow_seen: Option<BTreeSet<HexCoord>> = None;
            let mut checked_any = false;
            let mut check_coord = |c: HexCoord| -> bool {
                if overlay.resolve(board, c).is_none() {
                    return true;
                }
                let first_time = if let Some(slot) = board_grid_slot(c) {
                    let word = slot >> 6;
                    let bit = 1u64 << (slot & 63);
                    if (seen_grid[word] & bit) == 0 {
                        seen_grid[word] |= bit;
                        true
                    } else {
                        false
                    }
                } else {
                    overflow_seen.get_or_insert_with(BTreeSet::new).insert(c)
                };
                if !first_time {
                    return true;
                }
                checked_any = true;
                has_any_path_connection_overlay2(board, cards, c, overlay, playmat_radius)
            };
            for &coord in touched {
                if !check_coord(coord) {
                    return false;
                }
                for edge in ALL_EDGES {
                    let (n_coord, _) = resolve_outer_neighbor(coord, edge, playmat_radius);
                    if !check_coord(n_coord) {
                        return false;
                    }
                }
            }
            if !checked_any {
                for &coord in board.keys() {
                    if overlay.resolve(board, coord).is_some()
                        && !has_any_path_connection_overlay2(
                            board,
                            cards,
                            coord,
                            overlay,
                            playmat_radius,
                        )
                    {
                        return false;
                    }
                }
                for coord in overlay_placed_coords(overlay).into_iter().flatten() {
                    if !board.contains_key(&coord)
                        && !has_any_path_connection_overlay2(
                            board,
                            cards,
                            coord,
                            overlay,
                            playmat_radius,
                        )
                    {
                        return false;
                    }
                }
            }
            true
        }
        ConnectivityMode::SingleComponent => {
            let start = board
                .keys()
                .copied()
                .find(|&c| overlay.resolve(board, c).is_some())
                .or_else(|| {
                    overlay_placed_coords(overlay)
                        .into_iter()
                        .flatten()
                        .find(|&c| overlay.resolve(board, c).is_some())
                });
            let Some(start) = start else {
                return true;
            };

            let mut visited_grid = [0u64; 9];
            let mut overflow_visited: Option<HashSet<HexCoord>> = None;
            let mut queue = [HexCoord::ORIGIN; 128];
            let mut q_head = 0usize;
            let mut q_tail = 1usize;
            let mut overflow_queue: VecDeque<HexCoord> = VecDeque::new();
            if let Some(slot) = board_grid_slot(start) {
                visited_grid[slot >> 6] |= 1u64 << (slot & 63);
            } else {
                overflow_visited
                    .get_or_insert_with(HashSet::new)
                    .insert(start);
            }
            queue[0] = start;
            let mut visited_count = 1usize;

            while q_head < q_tail || !overflow_queue.is_empty() {
                let curr = if q_head < q_tail {
                    let c = queue[q_head];
                    q_head += 1;
                    c
                } else if let Some(c) = overflow_queue.pop_front() {
                    c
                } else {
                    break;
                };
                let Some((card_id, rotation)) = overlay.resolve(board, curr) else {
                    continue;
                };
                let card = &cards[(card_id as usize) - 1];
                for edge in ALL_EDGES {
                    if !card.tiles[world_to_local_edge(edge, rotation) as usize].has_outer_portal()
                    {
                        continue;
                    }
                    let (n_coord, target_edge) = resolve_outer_neighbor(curr, edge, playmat_radius);
                    let already_visited = if let Some(slot) = board_grid_slot(n_coord) {
                        (visited_grid[slot >> 6] & (1u64 << (slot & 63))) != 0
                    } else {
                        overflow_visited
                            .as_ref()
                            .is_some_and(|s| s.contains(&n_coord))
                    };
                    if already_visited {
                        continue;
                    }
                    if let Some((n_card_id, n_rot)) = overlay.resolve(board, n_coord)
                        && cards[(n_card_id as usize) - 1].tiles
                            [world_to_local_edge(target_edge, n_rot) as usize]
                            .has_outer_portal()
                    {
                        if let Some(slot) = board_grid_slot(n_coord) {
                            visited_grid[slot >> 6] |= 1u64 << (slot & 63);
                        } else {
                            overflow_visited
                                .get_or_insert_with(HashSet::new)
                                .insert(n_coord);
                        }
                        visited_count += 1;
                        if visited_count == eff_len {
                            return true;
                        }
                        if q_tail < queue.len() {
                            queue[q_tail] = n_coord;
                            q_tail += 1;
                        } else {
                            overflow_queue.push_back(n_coord);
                        }
                    }
                }
            }
            visited_count == eff_len
        }
    }
}

pub fn is_board_connectivity_valid(
    board: &BoardMap,
    cards: &[CardDef],
    touched: &[HexCoord],
    mode: ConnectivityMode,
    playmat_radius: Option<PlaymatSpec>,
) -> bool {
    is_board_connectivity_valid_with_overlay2(
        board,
        cards,
        touched,
        mode,
        playmat_radius,
        BoardOverlay2::None,
    )
}
