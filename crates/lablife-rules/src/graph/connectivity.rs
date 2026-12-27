use super::{get_world_tile_type, resolve_outer_neighbor, tile_internal_exits};
use crate::hex::{
    ccw_edge, cw_edge, get_coords_within_radius, hex_distance, neighbor_coord, world_to_local_edge,
    ALL_EDGES,
};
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

pub fn is_board_connectivity_valid(
    board: &BoardMap,
    cards: &[CardDef],
    touched: &[HexCoord],
    mode: ConnectivityMode,
    playmat_radius: Option<PlaymatSpec>,
) -> bool {
    if board.len() <= 1 {
        return true;
    }

    match mode {
        ConnectivityMode::TouchedOnly => {
            for &coord in touched {
                if !board.contains_key(&coord) {
                    continue;
                }
                if get_path_connected_neighbors(board, cards, coord, playmat_radius).is_empty() {
                    return false;
                }
            }
            true
        }
        ConnectivityMode::AllCards => {
            let mut check_set = BTreeSet::new();
            for &coord in touched {
                if board.contains_key(&coord) {
                    check_set.insert(coord);
                }
                for edge in ALL_EDGES {
                    let (n_coord, _) = resolve_outer_neighbor(coord, edge, playmat_radius);
                    if board.contains_key(&n_coord) {
                        check_set.insert(n_coord);
                    }
                }
            }
            if check_set.is_empty() {
                for &coord in board.keys() {
                    if get_path_connected_neighbors(board, cards, coord, playmat_radius).is_empty()
                    {
                        return false;
                    }
                }
            } else {
                for coord in check_set {
                    if get_path_connected_neighbors(board, cards, coord, playmat_radius).is_empty()
                    {
                        return false;
                    }
                }
            }
            true
        }
        ConnectivityMode::SingleComponent => {
            let Some(&start) = board.keys().next() else {
                return true;
            };
            let mut visited = HashSet::with_capacity(board.len() * 2);
            let mut queue = VecDeque::with_capacity(board.len());
            visited.insert(start);
            queue.push_back(start);
            while let Some(curr) = queue.pop_front() {
                let Some(placed) = board.get(&curr) else {
                    continue;
                };
                for edge in ALL_EDGES {
                    let my_type = get_world_tile_type(placed, cards, edge);
                    if !my_type.has_outer_portal() {
                        continue;
                    }
                    let (n_coord, target_edge) =
                        resolve_outer_neighbor(placed.coord, edge, playmat_radius);
                    if visited.contains(&n_coord) {
                        continue;
                    }
                    if let Some(neighbor) = board.get(&n_coord)
                        && get_world_tile_type(neighbor, cards, target_edge).has_outer_portal()
                    {
                        visited.insert(n_coord);
                        queue.push_back(n_coord);
                    }
                }
            }
            visited.len() == board.len()
        }
    }
}

/// Stack-friendly, unsorted variant of `get_candidate_placement_coords` for `PlacementFrontier`,
/// avoiding both `HashSet<RandomState>` allocation and a redundant sort before proximity sorting.
pub fn get_candidate_placement_coords_unsorted(
    board: &BoardMap,
    inhabited: &[HexCoord],
    board_radius_limit: Option<i16>,
) -> (Vec<HexCoord>, bool) {
    if board.is_empty() {
        return (vec![HexCoord::ORIGIN], false);
    }

    let mut seen_grid = [0u64; 9];
    let mut candidates = Vec::with_capacity(board.len().saturating_mul(2).max(8));
    let mut overflow_seen: Option<BTreeSet<HexCoord>> = None;
    for &coord in board.keys() {
        for edge in ALL_EDGES {
            let n = neighbor_coord(coord, edge);
            if let Some(lim) = board_radius_limit
                && hex_distance(HexCoord::ORIGIN, n) > lim
            {
                continue;
            }
            if !board.contains_key(&n) {
                if let Some(slot) = board_grid_slot(n) {
                    let word = slot >> 6;
                    let bit = 1u64 << (slot & 63);
                    if (seen_grid[word] & bit) == 0 {
                        seen_grid[word] |= bit;
                        candidates.push(n);
                    }
                } else {
                    let set = overflow_seen.get_or_insert_with(BTreeSet::new);
                    if set.insert(n) {
                        candidates.push(n);
                    }
                }
            }
        }
    }

    if !candidates.is_empty() {
        return (candidates, false);
    }

    if let Some(lim) = board_radius_limit {
        let empty_in_bounds: Vec<HexCoord> = get_coords_within_radius(lim)
            .into_iter()
            .filter(|c| !board.contains_key(c))
            .collect();
        if !empty_in_bounds.is_empty() {
            return (empty_in_bounds, false);
        }

        let stackable: Vec<HexCoord> = board
            .keys()
            .copied()
            .filter(|c| !inhabited.contains(c))
            .collect();
        return (stackable, true);
    }

    (Vec::new(), false)
}

pub fn get_candidate_placement_coords<S: std::hash::BuildHasher>(
    board: &BoardMap,
    inhabited: &HashSet<HexCoord, S>,
    board_radius_limit: Option<i16>,
) -> (Vec<HexCoord>, bool) {
    let mut inh_buf = [HexCoord::ORIGIN; 6];
    let mut inh_len = 0usize;
    let mut overflow_inh = Vec::new();
    for &c in inhabited {
        if inh_len < 6 {
            inh_buf[inh_len] = c;
            inh_len += 1;
        } else {
            overflow_inh.push(c);
        }
    }
    let (mut coords, is_sky) = if overflow_inh.is_empty() {
        get_candidate_placement_coords_unsorted(board, &inh_buf[..inh_len], board_radius_limit)
    } else {
        overflow_inh.extend_from_slice(&inh_buf[..inh_len]);
        get_candidate_placement_coords_unsorted(board, &overflow_inh, board_radius_limit)
    };
    if !is_sky && !coords.is_empty() {
        coords.sort_unstable();
    }
    (coords, is_sky)
}
