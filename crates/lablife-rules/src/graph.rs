use crate::hex::{
    ALL_EDGES, ccw_edge, cw_edge, get_coords_within_radius, get_playmat_rim_exit_with_spec,
    hex_distance, neighbor_coord, opposite_edge, world_to_local_edge,
};
use crate::types::{
    board_grid_slot, BoardMap, CardDef, CardId, ConnectivityMode, EdgeIdx, ExplorerState, Facing,
    HexCoord, PlacedCard, PlaymatSpec, Portal, TilePos, TileType,
};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepOption {
    pub branch: Portal,
    pub next: ExplorerState,
    pub entered_coord: Option<HexCoord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepOutcome {
    Move {
        next: ExplorerState,
        entered_coord: Option<HexCoord>,
    },
    Choice {
        options: [StepOption; 2],
    },
    DeadEnd,
    Void,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StealthDestination {
    pub dest: TilePos,
    pub entered_coords: Vec<HexCoord>,
}

/// Stack-allocated 73-byte grid bitset of hex coordinates probed during a bounded movement/runway
/// traversal. All coordinates inside the `23x23` `BOARD_GRID_DIM` grid map to O(1) bit operations;
/// out-of-grid coordinates flip `overflow = true` so `contains()` conservatively returns `true`.
#[derive(Debug, Clone, Copy)]
pub struct HexFootprint {
    bits: [u64; 9],
    overflow: bool,
}

impl Default for HexFootprint {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl HexFootprint {
    #[inline]
    pub const fn new() -> Self {
        Self {
            bits: [0u64; 9],
            overflow: false,
        }
    }

    #[inline]
    pub fn record(&mut self, coord: HexCoord) {
        if self.overflow {
            return;
        }
        if let Some(slot) = board_grid_slot(coord) {
            self.bits[slot >> 6] |= 1u64 << (slot & 63);
        } else {
            self.overflow = true;
        }
    }

    #[inline]
    pub fn contains(&self, coord: HexCoord) -> bool {
        if self.overflow {
            return true;
        }
        board_grid_slot(coord).is_none_or(|slot| (self.bits[slot >> 6] & (1u64 << (slot & 63))) != 0)
    }

    #[inline]
    pub fn contains_any_two(&self, a: HexCoord, b: HexCoord) -> bool {
        self.contains(a) || self.contains(b)
    }
}

/// Zero-allocation single-card board override used by action-feature lookahead (`PlayCard` / `PowerLogic`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoardOverlay {
    pub coord: HexCoord,
    pub card_id: CardId,
    pub rotation: EdgeIdx,
}

/// Single entry in a zero-allocation 2-slot board overlay (supports placed cards and tombstones).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardOverlayEntry {
    Placed {
        coord: HexCoord,
        card_id: CardId,
        rotation: EdgeIdx,
    },
    Removed {
        coord: HexCoord,
    },
}

impl BoardOverlayEntry {
    #[inline]
    pub const fn coord(self) -> HexCoord {
        match self {
            Self::Placed { coord, .. } | Self::Removed { coord } => coord,
        }
    }
}

/// Zero-allocation 0-, 1-, or 2-cell board overlay with tombstone support (`PlayCard`, `PowerLogic`,
/// `PowerBrawn`, `PowerDeviance`, `PowerKnowHow`, `PowerCreativity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BoardOverlay2 {
    #[default]
    None,
    One(BoardOverlayEntry),
    Two(BoardOverlayEntry, BoardOverlayEntry),
}

impl BoardOverlay2 {
    #[inline]
    pub const fn single_placed(coord: HexCoord, card_id: CardId, rotation: EdgeIdx) -> Self {
        Self::One(BoardOverlayEntry::Placed {
            coord,
            card_id,
            rotation,
        })
    }

    #[inline]
    pub const fn single_removed(coord: HexCoord) -> Self {
        Self::One(BoardOverlayEntry::Removed { coord })
    }

    #[inline]
    pub const fn from_single(ov: Option<BoardOverlay>) -> Self {
        match ov {
            Some(o) => Self::single_placed(o.coord, o.card_id, o.rotation),
            None => Self::None,
        }
    }

    /// Resolves `(card_id, rotation)` at `coord` against `self` then `board`.
    #[inline]
    pub fn resolve(self, board: &BoardMap, coord: HexCoord) -> Option<(CardId, EdgeIdx)> {
        match self {
            Self::None => board.get(&coord).map(|p| (p.card_id, p.rotation)),
            Self::One(e0) => {
                if e0.coord() == coord {
                    return match e0 {
                        BoardOverlayEntry::Placed {
                            card_id, rotation, ..
                        } => Some((card_id, rotation)),
                        BoardOverlayEntry::Removed { .. } => None,
                    };
                }
                board.get(&coord).map(|p| (p.card_id, p.rotation))
            }
            Self::Two(e0, e1) => {
                if e0.coord() == coord {
                    return match e0 {
                        BoardOverlayEntry::Placed {
                            card_id, rotation, ..
                        } => Some((card_id, rotation)),
                        BoardOverlayEntry::Removed { .. } => None,
                    };
                }
                if e1.coord() == coord {
                    return match e1 {
                        BoardOverlayEntry::Placed {
                            card_id, rotation, ..
                        } => Some((card_id, rotation)),
                        BoardOverlayEntry::Removed { .. } => None,
                    };
                }
                board.get(&coord).map(|p| (p.card_id, p.rotation))
            }
        }
    }
}

#[inline]
pub fn get_world_tile_type(
    placed: &PlacedCard,
    cards: &[CardDef],
    world_edge: EdgeIdx,
) -> TileType {
    let card = &cards[(placed.card_id as usize) - 1];
    card.tiles[world_to_local_edge(world_edge, placed.rotation) as usize]
}

pub fn get_card_tiles(placed: &PlacedCard, cards: &[CardDef]) -> Vec<TilePos> {
    let mut out = Vec::with_capacity(14);
    for world_edge in ALL_EDGES {
        let t = get_world_tile_type(placed, cards, world_edge);
        for &portal in t.portals() {
            out.push(TilePos {
                coord: placed.coord,
                world_edge,
                portal,
            });
        }
    }
    out
}

pub fn get_all_board_tiles(
    board: &BoardMap,
    cards: &[CardDef],
) -> Vec<TilePos> {
    let mut out = Vec::with_capacity(board.len() * 12);
    for placed in board.values() {
        out.extend(get_card_tiles(placed, cards));
    }
    out
}

#[inline]
pub fn is_valid_tile_pos(
    board: &BoardMap,
    cards: &[CardDef],
    pos: TilePos,
) -> bool {
    let Some(placed) = board.get(&pos.coord) else {
        return false;
    };
    let t = get_world_tile_type(placed, cards, pos.world_edge);
    t.portals().contains(&pos.portal)
}

#[inline]
pub fn resolve_outer_neighbor(
    coord: HexCoord,
    world_edge: EdgeIdx,
    playmat_spec: Option<PlaymatSpec>,
) -> (HexCoord, EdgeIdx) {
    if let Some(spec) = playmat_spec
        && let Some(rim) = get_playmat_rim_exit_with_spec(coord, world_edge, spec)
    {
        return (rim.target_coord, rim.target_edge);
    }
    (neighbor_coord(coord, world_edge), opposite_edge(world_edge))
}

#[inline]
pub fn step_explorer_with_overlay2(
    board: &BoardMap,
    cards: &[CardDef],
    explorer: ExplorerState,
    playmat_radius: Option<PlaymatSpec>,
    overlay: BoardOverlay2,
    footprint: Option<&mut HexFootprint>,
) -> StepOutcome {
    step_explorer_with_overlay2_known(
        board,
        cards,
        explorer,
        playmat_radius,
        overlay,
        footprint,
        false,
    )
}

#[inline]
pub fn step_explorer_with_overlay2_known(
    board: &BoardMap,
    cards: &[CardDef],
    explorer: ExplorerState,
    playmat_radius: Option<PlaymatSpec>,
    overlay: BoardOverlay2,
    mut footprint: Option<&mut HexFootprint>,
    coord_known_present: bool,
) -> StepOutcome {
    let pos = explorer.pos;
    if let Some(fp) = footprint.as_deref_mut() {
        fp.record(pos.coord);
    }

    if explorer.facing == Facing::Out {
        // On Facing::Out, current card's tile_type is never needed — only verify pos.coord exists
        // when not already guaranteed present by the immediately preceding step!
        if !coord_known_present && overlay.resolve(board, pos.coord).is_none() {
            return StepOutcome::Void;
        }
        match pos.portal {
            Portal::Outer => {
                let (next_coord, target_edge) =
                    resolve_outer_neighbor(pos.coord, pos.world_edge, playmat_radius);
                if let Some(fp) = footprint {
                    fp.record(next_coord);
                }
                let Some((n_card_id, n_rotation)) = overlay.resolve(board, next_coord) else {
                    return StepOutcome::Void;
                };
                let n_type = cards[(n_card_id as usize) - 1].tiles
                    [world_to_local_edge(target_edge, n_rotation) as usize];
                if !n_type.has_outer_portal() {
                    return StepOutcome::DeadEnd;
                }
                StepOutcome::Move {
                    next: ExplorerState {
                        pos: TilePos {
                            coord: next_coord,
                            world_edge: target_edge,
                            portal: Portal::Outer,
                        },
                        facing: Facing::In,
                    },
                    entered_coord: Some(next_coord),
                }
            }
            Portal::Ccw => StepOutcome::Move {
                next: ExplorerState {
                    pos: TilePos {
                        coord: pos.coord,
                        world_edge: ccw_edge(pos.world_edge),
                        portal: Portal::Cw,
                    },
                    facing: Facing::In,
                },
                entered_coord: None,
            },
            Portal::Cw => StepOutcome::Move {
                next: ExplorerState {
                    pos: TilePos {
                        coord: pos.coord,
                        world_edge: cw_edge(pos.world_edge),
                        portal: Portal::Ccw,
                    },
                    facing: Facing::In,
                },
                entered_coord: None,
            },
        }
    } else {
        let Some((card_id, rotation)) = overlay.resolve(board, pos.coord) else {
            return StepOutcome::Void;
        };
        let tile_type = cards[(card_id as usize) - 1].tiles
            [world_to_local_edge(pos.world_edge, rotation) as usize];
        let mk_move = |p: Portal| StepOutcome::Move {
            next: ExplorerState {
                pos: TilePos {
                    coord: pos.coord,
                    world_edge: pos.world_edge,
                    portal: p,
                },
                facing: Facing::Out,
            },
            entered_coord: None,
        };
        let mk_choice = |p0: Portal, p1: Portal| StepOutcome::Choice {
            options: [
                StepOption {
                    branch: p0,
                    next: ExplorerState {
                        pos: TilePos {
                            coord: pos.coord,
                            world_edge: pos.world_edge,
                            portal: p0,
                        },
                        facing: Facing::Out,
                    },
                    entered_coord: None,
                },
                StepOption {
                    branch: p1,
                    next: ExplorerState {
                        pos: TilePos {
                            coord: pos.coord,
                            world_edge: pos.world_edge,
                            portal: p1,
                        },
                        facing: Facing::Out,
                    },
                    entered_coord: None,
                },
            ],
        };
        match tile_internal_exits(tile_type, pos.portal) {
            [] => StepOutcome::DeadEnd,
            [p] => mk_move(*p),
            [p0, p1, ..] => mk_choice(*p0, *p1),
        }
    }
}

/// Single canonical intra-tile portal connectivity table shared by 2P–6P movement and 1P Solo
/// reachability/circuit solvers.
#[inline]
pub const fn tile_internal_exits(tile_type: TileType, entry_portal: Portal) -> &'static [Portal] {
    match (tile_type, entry_portal) {
        (TileType::Loop, Portal::Ccw) | (TileType::East, Portal::Outer) => &[Portal::Cw],
        (TileType::Loop, Portal::Cw) | (TileType::West, Portal::Outer) => &[Portal::Ccw],
        (TileType::West, Portal::Ccw) | (TileType::East, Portal::Cw) => &[Portal::Outer],
        (TileType::Fork | TileType::Loop, Portal::Outer) => &[Portal::Ccw, Portal::Cw],
        (TileType::Fork | TileType::East, Portal::Ccw) => &[Portal::Outer, Portal::Cw],
        (TileType::Fork | TileType::West, Portal::Cw) => &[Portal::Outer, Portal::Ccw],
        (TileType::Wall, Portal::Outer | Portal::Ccw | Portal::Cw) => &[],
    }
}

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

/// Returns the bitmask of local exit edges (`Outer, Out`) reachable from an arbitrary internal
/// starting `(local_edge, portal, facing)` inside a single card without exiting the card.
pub fn internal_reachable_exits(
    tiles: &crate::types::TileLoop,
    start_edge: EdgeIdx,
    start_portal: Portal,
    start_facing: Facing,
) -> u8 {
    let mut visited = [false; 36];
    let mut stack = [(0u8, Portal::Outer, Facing::In); 36];
    let mut sp = 0usize;
    let init = internal_state_id(start_edge, start_portal, start_facing);
    visited[init] = true;
    stack[sp] = (start_edge, start_portal, start_facing);
    sp += 1;

    let mut exits = 0u8;
    while sp > 0 {
        sp -= 1;
        let (e, p, f) = stack[sp];
        if f == Facing::Out {
            match p {
                Portal::Outer => {
                    exits |= 1u8 << e;
                }
                Portal::Ccw => {
                    let ne = ccw_edge(e);
                    let id = internal_state_id(ne, Portal::Cw, Facing::In);
                    if !visited[id] {
                        visited[id] = true;
                        stack[sp] = (ne, Portal::Cw, Facing::In);
                        sp += 1;
                    }
                }
                Portal::Cw => {
                    let ne = cw_edge(e);
                    let id = internal_state_id(ne, Portal::Ccw, Facing::In);
                    if !visited[id] {
                        visited[id] = true;
                        stack[sp] = (ne, Portal::Ccw, Facing::In);
                        sp += 1;
                    }
                }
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
    exits
}

/// Checks whether entering `tiles` at `(entry_local_edge, Outer, In)` can reach exact target
/// `(target_local_edge, target_portal, target_facing)` internally without exiting the card.
pub fn internal_can_reach_exact(
    tiles: &crate::types::TileLoop,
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
    let mut visited = [false; 36];
    let mut stack = [(0u8, Portal::Outer, Facing::In); 36];
    let init = internal_state_id(entry_local_edge, Portal::Outer, Facing::In);
    visited[init] = true;
    stack[0] = (entry_local_edge, Portal::Outer, Facing::In);
    let mut sp = 1usize;
    while sp > 0 {
        sp -= 1;
        let (e, p, f) = stack[sp];
        if internal_state_id(e, p, f) == goal_id {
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

/// Computes per-entry-edge local exit masks `[u8; 6]` where bit `exit_edge` is set iff
/// `(entry_local_edge, Outer, In)` reaches `(exit_local_edge, Outer, Out)` inside `tiles`.
pub fn compute_card_reachability(tiles: &crate::types::TileLoop) -> [u8; 6] {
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
    let local_entry = world_to_local_edge(entry_world_edge, placed.rotation);
    let reach = compute_card_reachability(&cards[(placed.card_id as usize) - 1].tiles);
    let local_mask = reach[local_entry as usize];
    ((local_mask << placed.rotation) | (local_mask >> (6 - placed.rotation))) & 0x3F
}

#[inline]
pub fn step_explorer_with_overlay(
    board: &BoardMap,
    cards: &[CardDef],
    explorer: ExplorerState,
    playmat_radius: Option<PlaymatSpec>,
    overlay: Option<BoardOverlay>,
    footprint: Option<&mut HexFootprint>,
) -> StepOutcome {
    step_explorer_with_overlay2(
        board,
        cards,
        explorer,
        playmat_radius,
        BoardOverlay2::from_single(overlay),
        footprint,
    )
}

#[inline]
pub fn step_explorer(
    board: &BoardMap,
    cards: &[CardDef],
    explorer: ExplorerState,
    playmat_radius: Option<PlaymatSpec>,
) -> StepOutcome {
    step_explorer_with_overlay(board, cards, explorer, playmat_radius, None, None)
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
    let mut mask = 0u8;
    for edge in ALL_EDGES {
        let (n_coord, target_edge) = resolve_outer_neighbor(coord, edge, playmat_radius);
        if let Some(neighbor) = board.get(&n_coord) {
            let n_type = get_world_tile_type(neighbor, cards, target_edge);
            if n_type.has_outer_portal() {
                mask |= 1u8 << edge;
            }
        }
    }
    mask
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
        if cards[(n.card_id as usize) - 1].tiles[world_to_local_edge(target_edge, n.rotation) as usize]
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
        if cards[(n.card_id as usize) - 1].tiles[world_to_local_edge(target_edge, n.rotation) as usize]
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

/// Computes all valid STEALTH shortcuts through unmarked white space adjacent to `start_pos`.
pub fn get_stealth_shortcuts(
    board: &BoardMap,
    cards: &[CardDef],
    start_pos: TilePos,
    allow_revisit_card: bool,
) -> Vec<StealthDestination> {
    let Some(start_placed) = board.get(&start_pos.coord) else {
        return Vec::new();
    };
    let start_type = get_world_tile_type(start_placed, cards, start_pos.world_edge);

    let mut visited_white: HashSet<(HexCoord, EdgeIdx)> = HashSet::new();
    let mut queue: VecDeque<((HexCoord, EdgeIdx), Vec<HexCoord>)> = VecDeque::new();

    if start_type.has_white_region() {
        let node = (start_pos.coord, start_pos.world_edge);
        if visited_white.insert(node) {
            queue.push_back((node, Vec::new()));
        }
    }

    if start_pos.portal == Portal::Outer {
        let n_coord = neighbor_coord(start_placed.coord, start_pos.world_edge);
        if let Some(neighbor) = board.get(&n_coord) {
            let opp = opposite_edge(start_pos.world_edge);
            let n_type = get_world_tile_type(neighbor, cards, opp);
            if n_type.white_touches_outer() {
                let node = (n_coord, opp);
                if visited_white.insert(node) {
                    queue.push_back((node, vec![n_coord]));
                }
            }
        }
    }

    let mut dest_map: BTreeMap<TilePos, StealthDestination> = BTreeMap::new();
    let mut record_dest = |dest: TilePos, entered: &[HexCoord]| {
        if dest == start_pos {
            return;
        }
        dest_map.entry(dest).or_insert_with(|| StealthDestination {
            dest,
            entered_coords: entered.to_vec(),
        });
    };

    while let Some(((card_coord, world_edge), entered)) = queue.pop_front() {
        let Some(placed) = board.get(&card_coord) else {
            continue;
        };
        let t = get_world_tile_type(placed, cards, world_edge);

        for &portal in t.portals() {
            record_dest(
                TilePos {
                    coord: card_coord,
                    world_edge,
                    portal,
                },
                &entered,
            );
        }

        if t.white_touches_ccw() {
            let prev = ccw_edge(world_edge);
            let prev_type = get_world_tile_type(placed, cards, prev);
            if prev_type.white_touches_cw() {
                let next_node = (card_coord, prev);
                if visited_white.insert(next_node) {
                    queue.push_back((next_node, entered.clone()));
                }
            }
        }

        if t.white_touches_cw() {
            let next = cw_edge(world_edge);
            let next_type = get_world_tile_type(placed, cards, next);
            if next_type.white_touches_ccw() {
                let next_node = (card_coord, next);
                if visited_white.insert(next_node) {
                    queue.push_back((next_node, entered.clone()));
                }
            }
        }

        if t.white_touches_outer() {
            let n_coord = neighbor_coord(placed.coord, world_edge);
            if let Some(neighbor) = board.get(&n_coord) {
                let is_revisit = !allow_revisit_card
                    && (n_coord == start_pos.coord || entered.contains(&n_coord));
                if !is_revisit {
                    let opp = opposite_edge(world_edge);
                    let n_type = get_world_tile_type(neighbor, cards, opp);
                    let mut next_entered = entered.clone();
                    if next_entered.last() != Some(&n_coord) {
                        next_entered.push(n_coord);
                    }
                    if n_type.white_touches_outer() {
                        let next_node = (n_coord, opp);
                        if visited_white.insert(next_node) {
                            queue.push_back((next_node, next_entered));
                        }
                    } else if n_type.has_outer_portal() {
                        record_dest(
                            TilePos {
                                coord: n_coord,
                                world_edge: opp,
                                portal: Portal::Outer,
                            },
                            &next_entered,
                        );
                    }
                }
            }
        }
    }

    dest_map.into_values().collect()
}
