use crate::config::{BoardGeometry, GateRing, PatronMotion, RivalBoardMode, SoloArchetypeConfig};
use crate::types::{ArchetypeState, SoloState};
use labyrinth_rules::graph::{
    get_candidate_placement_coords_unsorted, get_world_tile_type, has_any_path_connection_at,
    resolve_outer_neighbor, step_explorer, BoardOverlay2, BoardOverlayEntry, StepOutcome,
};
use labyrinth_rules::hex::{
    ccw_edge, cw_edge, hex_distance, neighbor_coord, opposite_edge, world_to_local_edge, ALL_EDGES,
};
use labyrinth_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, Facing, HexCoord, PlacedCard, PlaymatSpec,
    Portal, TileLoop, TilePos, TileType,
};

/// Returns the canonical 3 Gate coordinates for `OuroborosHex`.
pub const fn ouroboros_gate_coords(ring: GateRing) -> [HexCoord; 3] {
    match ring {
        GateRing::Radius2 => [
            HexCoord::new(2, 0),
            HexCoord::new(-2, 2),
            HexCoord::new(0, -2),
        ],
        GateRing::Radius2Midpoints => [
            HexCoord::new(2, -1),
            HexCoord::new(-1, 2),
            HexCoord::new(-1, -1),
        ],
        GateRing::Radius3 => [
            HexCoord::new(3, 0),
            HexCoord::new(-3, 3),
            HexCoord::new(0, -3),
        ],
    }
}

/// Returns the 3 connecting arm coordinates needed when placing `Radius3` Gates.
pub const fn ouroboros_r3_arm_coords() -> [HexCoord; 3] {
    [
        HexCoord::new(2, 0),
        HexCoord::new(-2, 2),
        HexCoord::new(0, -2),
    ]
}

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
        ArchetypeState::NoHonor(nh) => {
            out.push(HexCoord::ORIGIN);
            if let Some(w) = nh.watchman {
                out.push(w.pos.coord);
            }
        }
        ArchetypeState::Ferryman(f) => {
            if !f.carrying {
                out.push(f.passenger_coord);
            }
            out.push(f.dest_coord);
        }
        ArchetypeState::Ouroboros(ob) => {
            out.extend_from_slice(&ob.gate_coords);
        }
        ArchetypeState::UsurpersWake(uw) => {
            if let Some(rp) = uw.rival_pawn {
                out.push(rp.pos.coord);
            }
        }
        ArchetypeState::PatronTour(pt) => {
            out.push(pt.patron.pos.coord);
        }
        ArchetypeState::DevilsArithmetic(_) => {}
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

/// Returns the first valid `Outer` portal position on `coord` facing `In`, falling back to any
/// legal portal if none are `Outer` (should never happen since every canonical loop has >= 1 Outer).
pub fn first_valid_explorer_on(
    board: &BoardMap,
    cards: &[CardDef],
    coord: HexCoord,
) -> Option<ExplorerState> {
    let placed = board.get(&coord)?;
    for edge in ALL_EDGES {
        let t = get_world_tile_type(placed, cards, edge);
        if t.has_outer_portal() {
            return Some(ExplorerState {
                pos: TilePos {
                    coord,
                    world_edge: edge,
                    portal: Portal::Outer,
                },
                facing: Facing::In,
            });
        }
    }
    for edge in ALL_EDGES {
        let t = get_world_tile_type(placed, cards, edge);
        if let Some(&portal) = t.portals().first() {
            return Some(ExplorerState {
                pos: TilePos {
                    coord,
                    world_edge: edge,
                    portal,
                },
                facing: Facing::In,
            });
        }
    }
    None
}

/// Returns a valid `Outer` portal `Facing::In` on `coord` whose outer neighbor connects back
/// if possible, else any valid `Outer` portal on `coord`.
pub fn best_connected_explorer_on(
    board: &BoardMap,
    cards: &[CardDef],
    coord: HexCoord,
    playmat: Option<PlaymatSpec>,
) -> Option<ExplorerState> {
    let placed = board.get(&coord)?;
    for edge in ALL_EDGES {
        let t = get_world_tile_type(placed, cards, edge);
        if !t.has_outer_portal() {
            continue;
        }
        let (nc, te) = resolve_outer_neighbor(coord, edge, playmat);
        if let Some(np) = board.get(&nc)
            && get_world_tile_type(np, cards, te).has_outer_portal()
        {
            return Some(ExplorerState {
                pos: TilePos {
                    coord,
                    world_edge: edge,
                    portal: Portal::Outer,
                },
                facing: Facing::In,
            });
        }
    }
    first_valid_explorer_on(board, cards, coord)
}

/// Finds a rotation for `card_id` placed at `coord` that connects to at least one existing
/// occupied neighbor (or returns `0` if none connect).
pub fn find_connecting_rotation(
    board: &BoardMap,
    cards: &[CardDef],
    card_id: CardId,
    coord: HexCoord,
    playmat: Option<PlaymatSpec>,
) -> EdgeIdx {
    for rot in ALL_EDGES {
        if has_any_path_connection_at(board, cards, card_id, coord, rot, None, None, playmat) {
            return rot;
        }
    }
    0
}

/// Finds a rotation for `card_id` placed at `coord` ensuring `>= 2` outer portals face valid
/// in-bounds coordinates (or wrapping rim exits) AND `>= 1` connects to an existing board neighbor.
/// Used during `OuroborosHex` setup (fixes C1.3!).
pub fn find_gate_setup_rotation(
    board: &BoardMap,
    cards: &[CardDef],
    card_id: CardId,
    coord: HexCoord,
    geom: BoardGeometry,
) -> Option<EdgeIdx> {
    let radius = geom.board_radius_limit();
    let playmat = geom.playmat_spec();
    let reach = compute_card_reachability(&cards[(card_id as usize) - 1].tiles);
    for rot in ALL_EDGES {
        if !has_any_path_connection_at(board, cards, card_id, coord, rot, None, None, playmat) {
            continue;
        }
        let mut usable_exits = 0u8;
        let mut in_bounds_mask = 0u8;
        for we in ALL_EDGES {
            let le = world_to_local_edge(we, rot);
            if !cards[(card_id as usize) - 1].tiles[le as usize].has_outer_portal() {
                continue;
            }
            let (nc, _) = resolve_outer_neighbor(coord, we, playmat);
            let in_bounds = radius.is_none_or(|r| hex_distance(HexCoord::ORIGIN, nc) <= r);
            if in_bounds {
                in_bounds_mask |= 1u8 << le;
                usable_exits += 1;
            }
        }
        if usable_exits < 2 {
            continue;
        }
        // Check that at least one pair of in-bounds outer portals is internally connected.
        let mut connected_pair = false;
        for le in ALL_EDGES {
            if (in_bounds_mask & (1u8 << le)) == 0 {
                continue;
            }
            let other_in_bounds = in_bounds_mask & !(1u8 << le);
            if (reach[le as usize] & other_in_bounds) != 0 {
                connected_pair = true;
                break;
            }
        }
        if connected_pair {
            return Some(rot);
        }
    }
    None
}

/// Exact count of distinct `Outer` portals on a card (`[Fork, Loop^5]` has 1; all other 57 loops have >= 2).
pub fn count_outer_portals(tiles: &TileLoop) -> u8 {
    tiles.iter().filter(|t| t.has_outer_portal()).count() as u8
}

/// Returns true iff the card has `>= 2` distinct `Outer` portals that are internally reachable
/// from one another along printed maze paths (excludes `[Fork, Loop^5]` and disconnected singletons).
pub fn gate_has_usable_through_route(tiles: &TileLoop) -> bool {
    let reach = compute_card_reachability(tiles);
    for le in ALL_EDGES {
        if (reach[le as usize] & !(1u8 << le)) != 0 {
            return true;
        }
    }
    false
}

/// Precomputes the exact 6×6 intra-card reachability matrix in local edges:
/// `reach[entry_local_edge]` has bit `exit_local_edge` set iff an explorer entering at
/// `(entry_local_edge, Outer, In)` can reach `(exit_local_edge, Outer, Out)` inside this card.
/// Completely eliminates `[Fork; 6]` exponential internal path blowup (fixes C2!).
pub fn compute_card_reachability(tiles: &TileLoop) -> [u8; 6] {
    let mut reach = [0u8; 6];
    for entry_edge in ALL_EDGES {
        if !tiles[entry_edge as usize].has_outer_portal() {
            continue;
        }
        reach[entry_edge as usize] = internal_reachable_exits(tiles, entry_edge, Portal::Outer, Facing::In);
    }
    reach
}

/// World-edge exit mask reachable from `entry_world_edge` (entering `Outer, In`).
#[inline]
pub fn card_exit_mask(placed: &PlacedCard, cards: &[CardDef], entry_world_edge: EdgeIdx) -> u8 {
    let local_entry = world_to_local_edge(entry_world_edge, placed.rotation);
    let reach = compute_card_reachability(&cards[(placed.card_id as usize) - 1].tiles);
    let local_mask = reach[local_entry as usize];
    // Rotate local_mask by `placed.rotation` mod 6.
    ((local_mask << placed.rotation) | (local_mask >> (6 - placed.rotation))) & 0x3F
}

/// Returns the bitmask of local exit edges (`Outer, Out`) reachable from an arbitrary internal
/// starting `(local_edge, portal, facing)` inside a single card without exiting the card.
pub fn internal_reachable_exits(
    tiles: &TileLoop,
    start_edge: EdgeIdx,
    start_portal: Portal,
    start_facing: Facing,
) -> u8 {
    // 36 internal states: (edge 0..6, portal 0..3, facing 0..2).
    const fn state_id(e: EdgeIdx, p: Portal, f: Facing) -> usize {
        let pi = match p {
            Portal::Outer => 0,
            Portal::Ccw => 1,
            Portal::Cw => 2,
        };
        let fi = match f {
            Facing::In => 0,
            Facing::Out => 1,
        };
        (e as usize) * 6 + pi * 2 + fi
    }

    let mut visited = [false; 36];
    let mut stack = [(0u8, Portal::Outer, Facing::In); 36];
    let mut sp = 0usize;
    let init = state_id(start_edge, start_portal, start_facing);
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
                    let np = Portal::Cw;
                    let id = state_id(ne, np, Facing::In);
                    if !visited[id] {
                        visited[id] = true;
                        stack[sp] = (ne, np, Facing::In);
                        sp += 1;
                    }
                }
                Portal::Cw => {
                    let ne = cw_edge(e);
                    let np = Portal::Ccw;
                    let id = state_id(ne, np, Facing::In);
                    if !visited[id] {
                        visited[id] = true;
                        stack[sp] = (ne, np, Facing::In);
                        sp += 1;
                    }
                }
            }
        } else {
            let t = tiles[e as usize];
            let nexts: &[Portal] = match (t, p) {
                (TileType::Loop, Portal::Ccw) | (TileType::East, Portal::Outer) => &[Portal::Cw],
                (TileType::Loop, Portal::Cw) | (TileType::West, Portal::Outer) => &[Portal::Ccw],
                (TileType::West, Portal::Ccw) | (TileType::East, Portal::Cw) => &[Portal::Outer],
                (TileType::Fork | TileType::Loop, Portal::Outer) => &[Portal::Ccw, Portal::Cw],
                (TileType::Fork | TileType::East, Portal::Ccw) => &[Portal::Outer, Portal::Cw],
                (TileType::Fork | TileType::West, Portal::Cw) => &[Portal::Outer, Portal::Ccw],
                (TileType::Wall, Portal::Outer | Portal::Ccw | Portal::Cw) => &[],
            };
            for &np in nexts {
                let id = state_id(e, np, Facing::Out);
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
    tiles: &TileLoop,
    entry_local_edge: EdgeIdx,
    target_local_edge: EdgeIdx,
    target_portal: Portal,
    target_facing: Facing,
) -> bool {
    const fn state_id(e: EdgeIdx, p: Portal, f: Facing) -> usize {
        let pi = match p {
            Portal::Outer => 0,
            Portal::Ccw => 1,
            Portal::Cw => 2,
        };
        let fi = match f {
            Facing::In => 0,
            Facing::Out => 1,
        };
        (e as usize) * 6 + pi * 2 + fi
    }
    if target_portal == Portal::Outer && target_facing == Facing::In {
        return entry_local_edge == target_local_edge;
    }
    if !tiles[entry_local_edge as usize].has_outer_portal() {
        return false;
    }
    let goal_id = state_id(target_local_edge, target_portal, target_facing);
    let mut visited = [false; 36];
    let mut stack = [(0u8, Portal::Outer, Facing::In); 36];
    let init = state_id(entry_local_edge, Portal::Outer, Facing::In);
    visited[init] = true;
    stack[0] = (entry_local_edge, Portal::Outer, Facing::In);
    let mut sp = 1usize;
    while sp > 0 {
        sp -= 1;
        let (e, p, f) = stack[sp];
        if state_id(e, p, f) == goal_id {
            return true;
        }
        if f == Facing::Out {
            let (ne, np) = match p {
                Portal::Outer => continue,
                Portal::Ccw => (ccw_edge(e), Portal::Cw),
                Portal::Cw => (cw_edge(e), Portal::Ccw),
            };
            let id = state_id(ne, np, Facing::In);
            if !visited[id] {
                visited[id] = true;
                stack[sp] = (ne, np, Facing::In);
                sp += 1;
            }
        } else {
            let t = tiles[e as usize];
            let nexts: &[Portal] = match (t, p) {
                (TileType::Loop, Portal::Ccw) | (TileType::East, Portal::Outer) => &[Portal::Cw],
                (TileType::Loop, Portal::Cw) | (TileType::West, Portal::Outer) => &[Portal::Ccw],
                (TileType::West, Portal::Ccw) | (TileType::East, Portal::Cw) => &[Portal::Outer],
                (TileType::Fork | TileType::Loop, Portal::Outer) => &[Portal::Ccw, Portal::Cw],
                (TileType::Fork | TileType::East, Portal::Ccw) => &[Portal::Outer, Portal::Cw],
                (TileType::Fork | TileType::West, Portal::Cw) => &[Portal::Outer, Portal::Ccw],
                (TileType::Wall, Portal::Outer | Portal::Ccw | Portal::Cw) => &[],
            };
            for &np in nexts {
                let id = state_id(e, np, Facing::Out);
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

/// Automatically checks whether an exact closed circuit exists starting and ending at `start`
/// (`ExplorerState`, NOT just `(coord, facing)` — fixes C2.1!), visiting all 3 `gates`, using at
/// most `max_cards` distinct hex cards, and respecting `allow_single_non_gate_revisit`.
///
/// Uses precomputed intra-card exit masks + Steiner distance lower-bound pruning + hard node cap.
#[allow(clippy::items_after_statements)]
pub fn verify_ouroboros_circuit(
    board: &BoardMap,
    cards: &[CardDef],
    playmat: Option<PlaymatSpec>,
    gates: [HexCoord; 3],
    start: ExplorerState,
    max_cards: u8,
    allow_single_non_gate_revisit: bool,
) -> Option<u8> {
    let start_coord = start.pos.coord;
    let start_placed = board.get(&start_coord)?;
    let start_local_edge = world_to_local_edge(start.pos.world_edge, start_placed.rotation);
    let start_tiles = &cards[(start_placed.card_id as usize) - 1].tiles;

    let mut initial_exit_local_mask =
        internal_reachable_exits(start_tiles, start_local_edge, start.pos.portal, start.facing);
    if start.pos.portal == Portal::Outer && start.facing == Facing::Out {
        initial_exit_local_mask |= 1u8 << start_local_edge;
    }
    let init_world_mask = ((initial_exit_local_mask << start_placed.rotation)
        | (initial_exit_local_mask >> (6 - start_placed.rotation)))
        & 0x3F;

    let mut init_gate_mask = 0u8;
    for (gi, &gc) in gates.iter().enumerate() {
        if gc == start_coord {
            init_gate_mask |= 1u8 << gi;
        }
    }

    struct SearchCtx<'a> {
        board: &'a BoardMap,
        cards: &'a [CardDef],
        playmat: Option<PlaymatSpec>,
        gates: [HexCoord; 3],
        start: ExplorerState,
        max_cards: usize,
        allow_revisit: bool,
        nodes_left: u32,
        best: Option<u8>,
    }

    fn min_remaining_bound(
        curr: HexCoord,
        start_coord: HexCoord,
        gates: [HexCoord; 3],
        gate_mask: u8,
    ) -> usize {
        if gate_mask == 0b111 {
            return hex_distance(curr, start_coord) as usize;
        }
        // Admissible lower bound: min over all permutations of remaining gates (<= 2 gates!).
        let mut rem = [HexCoord::ORIGIN; 3];
        let mut rn = 0usize;
        for (i, &g) in gates.iter().enumerate() {
            if (gate_mask & (1u8 << i)) == 0 {
                rem[rn] = g;
                rn += 1;
            }
        }
        match rn {
            0 => hex_distance(curr, start_coord) as usize,
            1 => (hex_distance(curr, rem[0]) + hex_distance(rem[0], start_coord)) as usize,
            2 => {
                let d0 = hex_distance(curr, rem[0])
                    + hex_distance(rem[0], rem[1])
                    + hex_distance(rem[1], start_coord);
                let d1 = hex_distance(curr, rem[1])
                    + hex_distance(rem[1], rem[0])
                    + hex_distance(rem[0], start_coord);
                d0.min(d1) as usize
            }
            _ => {
                let mut best = i16::MAX;
                let perms: [[usize; 3]; 6] = [
                    [0, 1, 2],
                    [0, 2, 1],
                    [1, 0, 2],
                    [1, 2, 0],
                    [2, 0, 1],
                    [2, 1, 0],
                ];
                for p in perms {
                    let d = hex_distance(curr, rem[p[0]])
                        + hex_distance(rem[p[0]], rem[p[1]])
                        + hex_distance(rem[p[1]], rem[p[2]])
                        + hex_distance(rem[p[2]], start_coord);
                    best = best.min(d);
                }
                best as usize
            }
        }
    }

    fn dfs(
        ctx: &mut SearchCtx<'_>,
        curr_coord: HexCoord,
        curr_exit_world_mask: u8,
        visited: &mut Vec<HexCoord>,
        gate_mask: u8,
        revisit_used: bool,
    ) {
        if ctx.nodes_left == 0 {
            return;
        }
        ctx.nodes_left -= 1;

        let cap = ctx.best.map_or(ctx.max_cards, |b| (b as usize).saturating_sub(1));
        for we in ALL_EDGES {
            if (curr_exit_world_mask & (1u8 << we)) == 0 {
                continue;
            }
            let (next_coord, entry_edge) = resolve_outer_neighbor(curr_coord, we, ctx.playmat);
            let Some(n_placed) = ctx.board.get(&next_coord) else {
                continue;
            };
            let n_local_entry = world_to_local_edge(entry_edge, n_placed.rotation);
            let n_tiles = &ctx.cards[(n_placed.card_id as usize) - 1].tiles;
            if !n_tiles[n_local_entry as usize].has_outer_portal() {
                continue;
            }

            // Exact circuit closure check on return to `start.pos.coord`!
            if next_coord == ctx.start.pos.coord && gate_mask == 0b111 && visited.len() >= 3 {
                let start_local_edge = world_to_local_edge(
                    ctx.start.pos.world_edge,
                    ctx.board.get(&ctx.start.pos.coord).map_or(0, |p| p.rotation),
                );
                if internal_can_reach_exact(
                    n_tiles,
                    n_local_entry,
                    start_local_edge,
                    ctx.start.pos.portal,
                    ctx.start.facing,
                ) {
                    ctx.best = Some(visited.len() as u8);
                    continue;
                }
            }

            let already_visited = visited.contains(&next_coord);
            let is_gate = ctx.gates.contains(&next_coord);
            let next_revisit_used = if already_visited {
                if !ctx.allow_revisit || revisit_used || is_gate {
                    continue;
                }
                true
            } else {
                revisit_used
            };

            let next_distinct = visited.len() + usize::from(!already_visited);
            if next_distinct > cap {
                continue;
            }

            let mut next_gate_mask = gate_mask;
            for (gi, &gc) in ctx.gates.iter().enumerate() {
                if gc == next_coord {
                    next_gate_mask |= 1u8 << gi;
                }
            }

            // Admissible lower-bound pruning (subtract 1 because `next_coord` is already counted,
            // and returning to `start_coord` doesn't add a new distinct card).
            let rem = min_remaining_bound(next_coord, ctx.start.pos.coord, ctx.gates, next_gate_mask);
            let extra_needed = rem.saturating_sub(1);
            if next_distinct + extra_needed > cap {
                continue;
            }

            let next_exit_mask = card_exit_mask(n_placed, ctx.cards, entry_edge);
            if next_exit_mask == 0 {
                continue;
            }

            if !already_visited {
                visited.push(next_coord);
            }
            dfs(
                ctx,
                next_coord,
                next_exit_mask,
                visited,
                next_gate_mask,
                next_revisit_used,
            );
            if !already_visited {
                visited.pop();
            }
        }
    }

    let mut ctx = SearchCtx {
        board,
        cards,
        playmat,
        gates,
        start,
        max_cards: max_cards as usize,
        allow_revisit: allow_single_non_gate_revisit,
        nodes_left: 8_000,
        best: None,
    };
    let mut visited = Vec::with_capacity(max_cards as usize + 1);
    visited.push(start_coord);
    dfs(&mut ctx, start_coord, init_world_mask, &mut visited, init_gate_mask, false);
    ctx.best
}

/// Computes candidate placement coordinates prioritized by minimum distance to objective `anchors`
/// (fixes M4: prevents truncating placements near distant Gates / Destination / Twin!).
pub fn prioritized_placement_coords(
    board: &BoardMap,
    inhabited: &[HexCoord],
    geom: BoardGeometry,
    anchors: &[HexCoord],
) -> Vec<HexCoord> {
    let (mut coords, is_sky) =
        get_candidate_placement_coords_unsorted(board, inhabited, geom.board_radius_limit());
    if is_sky {
        // Skyscraper stacking replaces uninhabited tiles — keep deterministic anchor order.
        coords.retain(|c| !inhabited.contains(c));
    }
    coords.sort_by_key(|&c| {
        let min_d = anchors
            .iter()
            .map(|&a| hex_distance(c, a))
            .min()
            .unwrap_or(0);
        (min_d, c.q, c.r)
    });
    coords
}

/// Places a card during setup (without connectivity errors).
pub fn place_setup_card(board: &mut BoardMap, card_id: CardId, coord: HexCoord, rotation: EdgeIdx) {
    board.insert(coord, PlacedCard::new(card_id, coord, rotation));
}

/// Computes Hunter `PathFollow` branch choice over the actual `options: [StepOption; 2]` returned
/// by `step_explorer` (fixes C6!).
pub fn choose_hunter_branch(
    board: &BoardMap,
    playmat: Option<PlaymatSpec>,
    hunter_coord: HexCoord,
    explorer_coord: HexCoord,
    options: [labyrinth_rules::graph::StepOption; 2],
) -> Portal {
    let curr_dist = hex_distance(hunter_coord, explorer_coord);

    // If either option exits via `Outer`, take `Outer` iff destination is occupied AND strictly closer.
    if options[0].branch == Portal::Outer || options[1].branch == Portal::Outer {
        let (outer_opt, other_opt) = if options[0].branch == Portal::Outer {
            (options[0], options[1])
        } else {
            (options[1], options[0])
        };
        let (nc, _) = resolve_outer_neighbor(
            outer_opt.next.pos.coord,
            outer_opt.next.pos.world_edge,
            playmat,
        );
        if board.contains_key(&nc) && hex_distance(nc, explorer_coord) < curr_dist {
            return Portal::Outer;
        }
        return other_opt.branch;
    }

    // Otherwise options are [Portal::Ccw, Portal::Cw]: compare adjacent neighbor distances, tie -> Cw.
    let c0 = neighbor_coord(options[0].next.pos.coord, options[0].next.pos.world_edge);
    let c1 = neighbor_coord(options[1].next.pos.coord, options[1].next.pos.world_edge);
    let d0 = hex_distance(c0, explorer_coord);
    let d1 = hex_distance(c1, explorer_coord);
    match d0.cmp(&d1) {
        std::cmp::Ordering::Less => options[0].branch,
        std::cmp::Ordering::Greater => options[1].branch,
        std::cmp::Ordering::Equal => Portal::Cw,
    }
}

/// Checks if stepping `explorer` leads immediately to an occupied hex across `Outer` or stays
/// safely inside the board. Used for deterministic `CursedSelf` marches and quick checks.
#[inline]
pub fn deterministic_cursed_branch(options: [labyrinth_rules::graph::StepOption; 2]) -> Portal {
    // Fixed engine portal priority: Outer > Cw > Ccw (zero screen-left/right chirality!).
    let rank = |p: Portal| match p {
        Portal::Outer => 0u8,
        Portal::Cw => 1u8,
        Portal::Ccw => 2u8,
    };
    if rank(options[0].branch) <= rank(options[1].branch) {
        options[0].branch
    } else {
        options[1].branch
    }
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

/// Finds the closest valid unoccupied `Outer` portal position matching `prefer_goal_mask` first,
/// then any unoccupied hex, then `explorer_coord` itself (fixes H3.2!).
pub fn find_hunter_relocation(
    state: &SoloState,
    explorer_coord: HexCoord,
    prefer_goal_mask: u16,
    occupied_others: &[HexCoord],
    farthest: bool,
) -> Option<ExplorerState> {
    let playmat = state.config.common.board.playmat_spec();
    let score_key = |c: HexCoord, goal_match: bool| -> (u8, i16, i16, i16) {
        let d = hex_distance(c, explorer_coord);
        let d_key = if farthest { -d } else { d };
        let g_key = u8::from(farthest || !goal_match);
        (g_key, d_key, c.q, c.r)
    };

    let mut best: Option<((u8, i16, i16, i16), HexCoord)> = None;
    for placed in state.board.values() {
        if placed.coord == explorer_coord || occupied_others.contains(&placed.coord) {
            continue;
        }
        let goal_match = (state.card(placed.card_id).power_mask() & prefer_goal_mask) != 0;
        let key = score_key(placed.coord, goal_match);
        if best.is_none_or(|(bk, _)| key < bk) {
            best = Some((key, placed.coord));
        }
    }

    let target_coord = best.map_or(explorer_coord, |(_, c)| c);
    best_connected_explorer_on(&state.board, &state.cards, target_coord, playmat)
}

/// Finds the CLOSEST unoccupied board hex at `dist >= min_dist` from `explorer_coord` (falling back
/// to farthest hex if no hex reaches `min_dist`), fixing Shadow Hunt's farthest-hex teleport bug!
pub fn find_hunter_relocation_min_dist(
    state: &SoloState,
    explorer_coord: HexCoord,
    min_dist: i16,
    occupied_others: &[HexCoord],
) -> Option<ExplorerState> {
    let playmat = state.config.common.board.playmat_spec();
    let mut best_ge: Option<((i16, i16, i16), HexCoord)> = None;
    let mut best_far: Option<((i16, i16, i16), HexCoord)> = None;
    for placed in state.board.values() {
        if placed.coord == explorer_coord || occupied_others.contains(&placed.coord) {
            continue;
        }
        let d = hex_distance(placed.coord, explorer_coord);
        if d >= min_dist {
            let k = (d, placed.coord.q, placed.coord.r);
            if best_ge.is_none_or(|(bk, _)| k < bk) {
                best_ge = Some((k, placed.coord));
            }
        }
        let fk = (-d, placed.coord.q, placed.coord.r);
        if best_far.is_none_or(|(bk, _)| fk < bk) {
            best_far = Some((fk, placed.coord));
        }
    }
    let target_coord = best_ge
        .or(best_far)
        .map_or(explorer_coord, |(_, c)| c);
    best_connected_explorer_on(&state.board, &state.cards, target_coord, playmat)
}

/// Returns a neighbor of `coord` with an open edge matching `target_edge` orientation check.
#[inline]
pub fn opposite_world_edge(edge: EdgeIdx) -> EdgeIdx {
    opposite_edge(edge)
}

#[inline]
fn board_contains_with_overlay(
    board: &BoardMap,
    overlay: BoardOverlay2,
    coord: HexCoord,
) -> bool {
    let check_entry = |e: BoardOverlayEntry| -> Option<bool> {
        match e {
            BoardOverlayEntry::Placed { coord: c, .. } if c == coord => Some(true),
            BoardOverlayEntry::Removed { coord: c } if c == coord => Some(false),
            BoardOverlayEntry::Placed { .. } | BoardOverlayEntry::Removed { .. } => None,
        }
    };
    match overlay {
        BoardOverlay2::None => board.contains_key(&coord),
        BoardOverlay2::One(e) => check_entry(e).unwrap_or_else(|| board.contains_key(&coord)),
        BoardOverlay2::Two(e1, e2) => check_entry(e2)
            .or_else(|| check_entry(e1))
            .unwrap_or_else(|| board.contains_key(&coord)),
    }
}

/// Checks whether `target` lies on the straight contiguous occupied-hex Sightline ray extending
/// from `origin` along `edge` (`0..6`), respecting `overlay`. Empty hexes block the ray.
/// Returns `Some(distance)` (`1..=16`) if `target` is illuminated, else `None`.
pub fn is_on_sightline_with_overlay(
    board: &BoardMap,
    origin: HexCoord,
    edge: EdgeIdx,
    target: HexCoord,
    overlay: BoardOverlay2,
) -> Option<u8> {
    let e = edge % 6;
    let mut probe = neighbor_coord(origin, e);
    for dist in 1..=16u8 {
        if !board_contains_with_overlay(board, overlay, probe) {
            return None;
        }
        if probe == target {
            return Some(dist);
        }
        probe = neighbor_coord(probe, e);
    }
    None
}

/// Checks whether `target` lies on the contiguous occupied-hex Sightline ray from `origin` along `edge`.
#[inline]
pub fn is_on_sightline(
    board: &BoardMap,
    origin: HexCoord,
    edge: EdgeIdx,
    target: HexCoord,
) -> Option<u8> {
    is_on_sightline_with_overlay(board, origin, edge, target, BoardOverlay2::None)
}

/// Traces the contiguous occupied-hex Sightline ray from `origin` along `edge`, respecting `overlay`.
/// Returns `(occupied_ray_coords, first_empty_extension_coord)` (up to 8 coords in `CoordSet8`).
pub fn sightline_ray_with_overlay(
    board: &BoardMap,
    origin: HexCoord,
    edge: EdgeIdx,
    overlay: BoardOverlay2,
) -> (CoordSet8, Option<HexCoord>) {
    let e = edge % 6;
    let mut ray = CoordSet8::new();
    let mut probe = neighbor_coord(origin, e);
    for _ in 0..16 {
        if !board_contains_with_overlay(board, overlay, probe) {
            return (ray, Some(probe));
        }
        ray.push(probe);
        probe = neighbor_coord(probe, e);
    }
    (ray, None)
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

/// Derives the physical straight Sightline direction edge (`0..6`) from any directional pawn
/// (`Facing::Out -> world_edge`, `Facing::In -> opposite_edge(world_edge)` — zero extra pawn state!).
#[inline]
pub const fn explorer_sightline_edge(exp: ExplorerState) -> EdgeIdx {
    match exp.facing {
        Facing::Out => exp.pos.world_edge % 6,
        Facing::In => (exp.pos.world_edge + 3) % 6,
    }
}

/// Zero-alloc stack BFS computing `start`'s connected occupied-hex component on `board`
/// (shared by `on_maze_rival` and `heist_watchman` `WakeCollapse` island moat rescues!).
pub fn connected_occupied_component(board: &BoardMap, start: HexCoord) -> ([HexCoord; 128], usize) {
    let mut comp = [HexCoord::ORIGIN; 128];
    if !board.contains_key(&start) {
        return (comp, 0);
    }
    comp[0] = start;
    let mut len = 1usize;
    let mut head = 0usize;
    while head < len {
        let cur = comp[head];
        head += 1;
        for e in ALL_EDGES {
            let nc = neighbor_coord(cur, e);
            if board.contains_key(&nc) && !comp[..len].contains(&nc) && len < comp.len() {
                comp[len] = nc;
                len += 1;
            }
        }
    }
    (comp, len)
}

/// Zero-BFS CW corridor re-aim (shared canonical helper across `PatronTour`, `OnMazeRival`, and lookahead):
/// prefers the first *strictly rotated* CW edge (`1..=5`, never returning `cur_e`) illuminating
/// `>= 2` occupied tiles, falling back to the first CW occupied neighbor, then `(cur_e + 1) % 6`.
pub fn pick_vista_cw(board: &BoardMap, from: HexCoord, cur_e: EdgeIdx) -> EdgeIdx {
    (1..=5u8)
        .map(|d| (cur_e + d) % 6)
        .find(|&e| sightline_ray(board, from, e).0.len() >= 2)
        .or_else(|| {
            (1..=5u8)
                .map(|d| (cur_e + d) % 6)
                .find(|&e| board.contains_key(&neighbor_coord(from, e)))
        })
        .unwrap_or((cur_e + 1) % 6)
}

/// Predicts the next-turn Sightline `(occupied_ray, first_empty_extension)` for touring/clockwork
/// pawns (`PatronTour` & On-Maze `UsurpersWake`) given optional candidate board `overlay`.
pub fn predict_next_sightline_ray_with_overlay(
    state: &SoloState,
    overlay: BoardOverlay2,
) -> Option<(CoordSet8, Option<HexCoord>)> {
    let pick_vista_ov = |from: HexCoord, cur_e: EdgeIdx| -> EdgeIdx {
        (1..=5u8)
            .map(|d| (cur_e + d) % 6)
            .find(|&e| sightline_ray_with_overlay(&state.board, from, e, overlay).0.len() >= 2)
            .or_else(|| {
                (1..=5u8)
                    .map(|d| (cur_e + d) % 6)
                    .find(|&e| board_contains_with_overlay(&state.board, overlay, neighbor_coord(from, e)))
            })
            .unwrap_or((cur_e + 1) % 6)
    };
    let exp_coord = state.explorer.pos.coord;
    match (&state.config.archetype, &state.mode) {
        (SoloArchetypeConfig::PatronTour { motion, .. }, ArchetypeState::PatronTour(pt)) => {
            let (nc, ne) = if state.is_sanctuary_active()
                || pt.patron_locked_this_turn
                || pt.patron_command_moved_this_turn
            {
                (pt.patron.pos.coord, pt.patron_edge)
            } else {
                match motion {
                    PatronMotion::Rotate60Cw => (pt.patron.pos.coord, (pt.patron_edge + 1) % 6),
                    PatronMotion::TurnAwayOnScore => (pt.patron.pos.coord, (pt.patron_edge + 3) % 6),
                    PatronMotion::WanderingCelebrity => {
                        let fwd = neighbor_coord(pt.patron.pos.coord, pt.patron_edge);
                        if board_contains_with_overlay(&state.board, overlay, fwd) && fwd != exp_coord
                        {
                            let next_e = if board_contains_with_overlay(
                                &state.board,
                                overlay,
                                neighbor_coord(fwd, pt.patron_edge),
                            ) {
                                pt.patron_edge
                            } else {
                                pick_vista_ov(fwd, pt.patron_edge)
                            };
                            (fwd, next_e)
                        } else {
                            (pt.patron.pos.coord, pick_vista_ov(pt.patron.pos.coord, pt.patron_edge))
                        }
                    }
                }
            };
            Some(sightline_ray_with_overlay(&state.board, nc, ne, overlay))
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                rival_board_mode, ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) if *rival_board_mode != RivalBoardMode::OffBoardMarket => {
            let rp = uw.rival_pawn?;
            let (nc, ne) = if state.is_sanctuary_active()
                || uw.rival_frozen_this_turn
                || uw.rival_command_moved_this_turn
                || uw.denied_rival_this_turn
            {
                (rp.pos.coord, uw.rival_edge)
            } else {
                let fwd = neighbor_coord(rp.pos.coord, uw.rival_edge);
                match rival_board_mode {
                    RivalBoardMode::ClockworkAdvance | RivalBoardMode::ClockworkAdvanceGapPause => {
                        if board_contains_with_overlay(&state.board, overlay, fwd)
                            && fwd != exp_coord
                        {
                            let next_e = if board_contains_with_overlay(
                                &state.board,
                                overlay,
                                neighbor_coord(fwd, uw.rival_edge),
                            ) {
                                uw.rival_edge
                            } else {
                                pick_vista_ov(fwd, uw.rival_edge)
                            };
                            (fwd, next_e)
                        } else if uw.rival_edge_locked_this_turn {
                            (rp.pos.coord, uw.rival_edge)
                        } else if *rival_board_mode == RivalBoardMode::ClockworkAdvanceGapPause
                            && !board_contains_with_overlay(&state.board, overlay, fwd)
                        {
                            (rp.pos.coord, pick_vista_ov(rp.pos.coord, uw.rival_edge))
                        } else if let Some((step_e, step_c)) = (1..=5u8)
                            .map(|d| (uw.rival_edge + d) % 6)
                            .map(|e| (e, neighbor_coord(rp.pos.coord, e)))
                            .find(|&(_, c)| {
                                board_contains_with_overlay(&state.board, overlay, c)
                                    && c != exp_coord
                            })
                        {
                            let next_e = if board_contains_with_overlay(
                                &state.board,
                                overlay,
                                neighbor_coord(step_c, step_e),
                            ) {
                                step_e
                            } else {
                                pick_vista_ov(step_c, step_e)
                            };
                            (step_c, next_e)
                        } else {
                            (rp.pos.coord, pick_vista_ov(rp.pos.coord, uw.rival_edge))
                        }
                    }
                    RivalBoardMode::ClockworkStep
                    | RivalBoardMode::HexArrowSeek
                    | RivalBoardMode::HexArrowSeekFast => {
                        if board_contains_with_overlay(&state.board, overlay, fwd)
                            && fwd != exp_coord
                        {
                            (fwd, uw.rival_edge)
                        } else {
                            (rp.pos.coord, (uw.rival_edge + 1) % 6)
                        }
                    }
                    RivalBoardMode::OffBoardMarket => (rp.pos.coord, uw.rival_edge),
                }
            };
            Some(sightline_ray_with_overlay(&state.board, nc, ne, overlay))
        }
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode: crate::config::HeistSubMode::WatchmanSpotlight,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => {
            let w = nh.watchman?;
            let (nc, ne) = if state.is_sanctuary_active()
                || nh.watchman_command_moved_this_turn
            {
                (w.pos.coord, nh.watchman_edge)
            } else {
                let fwd = neighbor_coord(w.pos.coord, nh.watchman_edge);
                if board_contains_with_overlay(&state.board, overlay, fwd) && fwd != exp_coord {
                    let next_e = if board_contains_with_overlay(
                        &state.board,
                        overlay,
                        neighbor_coord(fwd, nh.watchman_edge),
                    ) {
                        nh.watchman_edge
                    } else {
                        pick_vista_ov(fwd, nh.watchman_edge)
                    };
                    (fwd, next_e)
                } else if nh.watchman_locked_this_turn {
                    (w.pos.coord, nh.watchman_edge)
                } else if let Some((step_e, step_c)) = (1..=5u8)
                    .map(|d| (nh.watchman_edge + d) % 6)
                    .map(|e| (e, neighbor_coord(w.pos.coord, e)))
                    .find(|&(_, c)| {
                        board_contains_with_overlay(&state.board, overlay, c) && c != exp_coord
                    })
                {
                    let next_e = if board_contains_with_overlay(
                        &state.board,
                        overlay,
                        neighbor_coord(step_c, step_e),
                    ) {
                        step_e
                    } else {
                        pick_vista_ov(step_c, step_e)
                    };
                    (step_c, next_e)
                } else {
                    (w.pos.coord, pick_vista_ov(w.pos.coord, nh.watchman_edge))
                }
            };
            Some(sightline_ray_with_overlay(&state.board, nc, ne, overlay))
        }
        _ => None,
    }
}

/// Traces the contiguous occupied-hex Sightline ray from `origin` along `edge`.
#[inline]
pub fn sightline_ray(
    board: &BoardMap,
    origin: HexCoord,
    edge: EdgeIdx,
) -> (CoordSet8, Option<HexCoord>) {
    sightline_ray_with_overlay(board, origin, edge, BoardOverlay2::None)
}
