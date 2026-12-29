use crate::config::BoardGeometry;
use lablife_rules::graph::{
    get_candidate_placement_coords_unsorted, get_world_tile_type, has_any_path_connection_at,
    resolve_outer_neighbor,
};
use lablife_rules::hex::{ALL_EDGES, hex_distance};
use lablife_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, Facing, HexCoord, PlacedCard, PlaymatSpec,
    Portal, TilePos,
};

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
