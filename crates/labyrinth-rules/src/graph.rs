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

/// Stack-allocated set of hex coordinates probed during a bounded movement/runway traversal.
/// If more than 48 unique coordinates are visited, `overflow` flips to `true` and `contains()`
/// conservatively returns `true` for every coordinate.
#[derive(Debug, Clone, Copy)]
pub struct HexFootprint {
    coords: [HexCoord; 48],
    len: u8,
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
            coords: [HexCoord::ORIGIN; 48],
            len: 0,
            overflow: false,
        }
    }

    #[inline]
    pub fn record(&mut self, coord: HexCoord) {
        if self.overflow {
            return;
        }
        let n = self.len as usize;
        for &c in &self.coords[..n] {
            if c == coord {
                return;
            }
        }
        if n < 48 {
            self.coords[n] = coord;
            self.len += 1;
        } else {
            self.overflow = true;
        }
    }

    #[inline]
    pub fn contains(&self, coord: HexCoord) -> bool {
        if self.overflow {
            return true;
        }
        self.coords[..(self.len as usize)].contains(&coord)
    }
}

/// Zero-allocation single-card board override used by action-feature lookahead (`PlayCard` / `PowerLogic`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoardOverlay {
    pub coord: HexCoord,
    pub card_id: CardId,
    pub rotation: EdgeIdx,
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
pub fn step_explorer_with_overlay(
    board: &BoardMap,
    cards: &[CardDef],
    explorer: ExplorerState,
    playmat_radius: Option<PlaymatSpec>,
    overlay: Option<BoardOverlay>,
    mut footprint: Option<&mut HexFootprint>,
) -> StepOutcome {
    let pos = explorer.pos;
    if let Some(fp) = footprint.as_deref_mut() {
        fp.record(pos.coord);
    }
    let (card_id, rotation) = match overlay {
        Some(ov) if ov.coord == pos.coord => (ov.card_id, ov.rotation),
        _ => match board.get(&pos.coord) {
            Some(placed) => (placed.card_id, placed.rotation),
            None => return StepOutcome::Void,
        },
    };

    let tile_type =
        cards[(card_id as usize) - 1].tiles[world_to_local_edge(pos.world_edge, rotation) as usize];

    if explorer.facing == Facing::Out {
        match pos.portal {
            Portal::Outer => {
                let (next_coord, target_edge) =
                    resolve_outer_neighbor(pos.coord, pos.world_edge, playmat_radius);
                if let Some(fp) = footprint {
                    fp.record(next_coord);
                }
                let (n_card_id, n_rotation) = match overlay {
                    Some(ov) if ov.coord == next_coord => (ov.card_id, ov.rotation),
                    _ => match board.get(&next_coord) {
                        Some(neighbor) => (neighbor.card_id, neighbor.rotation),
                        None => return StepOutcome::Void,
                    },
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
        let mut others = [Portal::Outer; 2];
        let mut count = 0usize;
        for &p in tile_type.portals() {
            if p != pos.portal {
                others[count] = p;
                count += 1;
            }
        }
        match count {
            1 => StepOutcome::Move {
                next: ExplorerState {
                    pos: TilePos {
                        coord: pos.coord,
                        world_edge: pos.world_edge,
                        portal: others[0],
                    },
                    facing: Facing::Out,
                },
                entered_coord: None,
            },
            2 => StepOutcome::Choice {
                options: [
                    StepOption {
                        branch: others[0],
                        next: ExplorerState {
                            pos: TilePos {
                                coord: pos.coord,
                                world_edge: pos.world_edge,
                                portal: others[0],
                            },
                            facing: Facing::Out,
                        },
                        entered_coord: None,
                    },
                    StepOption {
                        branch: others[1],
                        next: ExplorerState {
                            pos: TilePos {
                                coord: pos.coord,
                                world_edge: pos.world_edge,
                                portal: others[1],
                            },
                            facing: Facing::Out,
                        },
                        entered_coord: None,
                    },
                ],
            },
            _ => StepOutcome::DeadEnd,
        }
    }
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

pub fn get_candidate_placement_coords<S: std::hash::BuildHasher>(
    board: &BoardMap,
    inhabited: &HashSet<HexCoord, S>,
    board_radius_limit: Option<i16>,
) -> (Vec<HexCoord>, bool) {
    if board.is_empty() {
        return (vec![HexCoord::ORIGIN], false);
    }

    // Fast stack bitset over the 24x24 BoardMap grid (9 * 64 = 576 bits) avoids BTreeSet node allocs!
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
        candidates.sort_unstable();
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
