use crate::config::{BoardGeometry, PatronMotion, RivalBoardMode, SoloArchetypeConfig};
use crate::types::{ArchetypeState, SoloState};
use lablife_rules::graph::{
    get_candidate_placement_coords_unsorted, get_world_tile_type, has_any_path_connection_at,
    resolve_outer_neighbor, step_explorer, BoardOverlay2, BoardOverlayEntry, StepOutcome,
};
use lablife_rules::hex::{hex_distance, neighbor_coord, opposite_edge, ALL_EDGES};
use lablife_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, Facing, HexCoord, PlacedCard, PlaymatSpec,
    Portal, TilePos,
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

/// Precomputes the exact 6×6 intra-card reachability matrix in local edges:
/// `reach[entry_local_edge]` has bit `exit_local_edge` set iff an explorer entering at
pub use lablife_rules::graph::{
    card_exit_mask, compute_card_reachability, internal_can_reach_exact, internal_reachable_exits,
};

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
    options: [lablife_rules::graph::StepOption; 2],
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
pub fn deterministic_cursed_branch(options: [lablife_rules::graph::StepOption; 2]) -> Portal {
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
/// (used by `on_maze_rival` `WakeCollapse` island moat rescues!).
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
