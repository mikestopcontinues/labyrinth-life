mod connectivity;
mod frontier;
mod stealth;

pub use connectivity::{
    card_exit_mask, card_outer_portal_mask, compute_card_reachability,
    compute_neighbor_portal_mask, get_path_connected_neighbors, has_any_path_connection_at,
    has_any_path_connection_overlay2, internal_can_reach_exact, internal_reachable_exits,
    is_board_connectivity_valid, is_board_connectivity_valid_with_overlay2,
    neighbor_outer_portal_mask, neighbor_outer_portal_mask_with_peer, rotate_portal_mask,
};
pub use frontier::{
    get_candidate_placement_coords, get_candidate_placement_coords_unsorted,
    get_candidate_placement_coords_unsorted_excluding,
};
pub use stealth::{StealthDestination, get_stealth_destinations, get_stealth_shortcuts};

use crate::hex::{
    ALL_EDGES, ccw_edge, cw_edge, get_playmat_rim_exit_with_spec, neighbor_coord, opposite_edge,
    world_to_local_edge,
};
use crate::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, Facing, HexCoord, PlacedCard, PlaymatSpec,
    Portal, TilePos, TileType, board_grid_slot,
};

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
        board_grid_slot(coord)
            .is_none_or(|slot| (self.bits[slot >> 6] & (1u64 << (slot & 63))) != 0)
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

    #[inline]
    const fn resolved(self) -> Option<(CardId, EdgeIdx)> {
        match self {
            Self::Placed {
                card_id, rotation, ..
            } => Some((card_id, rotation)),
            Self::Removed { .. } => None,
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
                    return e0.resolved();
                }
                board.get(&coord).map(|p| (p.card_id, p.rotation))
            }
            Self::Two(e0, e1) => {
                if e0.coord() == coord {
                    return e0.resolved();
                }
                if e1.coord() == coord {
                    return e1.resolved();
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

pub fn get_all_board_tiles(board: &BoardMap, cards: &[CardDef]) -> Vec<TilePos> {
    let mut out = Vec::with_capacity(board.len() * 12);
    for placed in board.values() {
        out.extend(get_card_tiles(placed, cards));
    }
    out
}

#[inline]
pub fn is_valid_tile_pos(board: &BoardMap, cards: &[CardDef], pos: TilePos) -> bool {
    if pos.world_edge >= 6 {
        return false;
    }
    let Some(placed) = board.get(&pos.coord) else {
        return false;
    };
    get_world_tile_type(placed, cards, pos.world_edge)
        .portals()
        .contains(&pos.portal)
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
        let mk_out = |p: Portal| ExplorerState {
            pos: TilePos {
                coord: pos.coord,
                world_edge: pos.world_edge,
                portal: p,
            },
            facing: Facing::Out,
        };
        match tile_internal_exits(tile_type, pos.portal) {
            [] => StepOutcome::DeadEnd,
            [p] => StepOutcome::Move {
                next: mk_out(*p),
                entered_coord: None,
            },
            [p0, p1, ..] => StepOutcome::Choice {
                options: [
                    StepOption {
                        branch: *p0,
                        next: mk_out(*p0),
                        entered_coord: None,
                    },
                    StepOption {
                        branch: *p1,
                        next: mk_out(*p1),
                        entered_coord: None,
                    },
                ],
            },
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
