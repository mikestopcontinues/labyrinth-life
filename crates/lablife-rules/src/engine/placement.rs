use super::{InhabitedCoords, get_acting_player_index, get_inhabited_coords, is_coord_shielded};
use crate::graph::{
    card_outer_portal_mask, compute_neighbor_portal_mask, get_candidate_placement_coords_unsorted,
    get_world_tile_type, has_any_path_connection_at, rotate_portal_mask,
};
use crate::hex::{ALL_EDGES, hex_distance, neighbor_coord};
use crate::types::{GameState, HexCoord};
use lablife_core::{CardId, EdgeIdx};

#[derive(Debug, Clone, Copy)]
pub(super) struct PlacementSlot {
    pub(super) coord: HexCoord,
    pub(super) rotation: EdgeIdx,
    pub(super) is_skyscraper: bool,
}

#[inline]
fn is_placement_valid_at(
    state: &GameState,
    card_id: CardId,
    coord: HexCoord,
    rotation: EdgeIdx,
) -> bool {
    if state.board.is_empty() {
        return coord == HexCoord::ORIGIN;
    }
    has_any_path_connection_at(
        &state.board,
        &state.cards,
        card_id,
        coord,
        rotation,
        None,
        None,
        state.effective_playmat_spec(),
    )
}

/// Fast O(1) single-slot placement validator matching `get_legal_placements_for_card` exactly.
pub(super) fn validate_single_placement(
    state: &GameState,
    card_id: CardId,
    coord: HexCoord,
    rotation: EdgeIdx,
) -> Option<PlacementSlot> {
    if rotation >= 6 {
        return None;
    }
    if state.board.is_empty() {
        return (coord == HexCoord::ORIGIN).then_some(PlacementSlot {
            coord,
            rotation,
            is_skyscraper: false,
        });
    }

    let effective_radius = state.ruleset.effective_board_radius();

    if !state.board.contains_key(&coord) {
        let in_radius = effective_radius.is_none_or(|r| hex_distance(HexCoord::ORIGIN, coord) <= r);
        if in_radius
            && ALL_EDGES
                .iter()
                .any(|&e| state.board.contains_key(&neighbor_coord(coord, e)))
            && is_placement_valid_at(state, card_id, coord, rotation)
        {
            return Some(PlacementSlot {
                coord,
                rotation,
                is_skyscraper: false,
            });
        }
    }

    if state.board.contains_key(&coord) && is_coord_shielded(state, coord) {
        return None;
    }

    if let Some(rad) = effective_radius
        && let Ok(rad_u) = usize::try_from(rad)
    {
        let max_hexes = 1usize.saturating_add(
            3usize
                .saturating_mul(rad_u)
                .saturating_mul(rad_u.saturating_add(1)),
        );
        if state.board.len() >= max_hexes && state.board.contains_key(&coord) {
            let inhabited = get_inhabited_coords(state);
            if !inhabited.contains(coord)
                && !is_coord_shielded(state, coord)
                && is_placement_valid_at(state, card_id, coord, rotation)
            {
                return Some(PlacementSlot {
                    coord,
                    rotation,
                    is_skyscraper: true,
                });
            }
        }
    }

    get_legal_placements_for_card(state, card_id, usize::MAX)
        .into_iter()
        .find(|s| s.coord == coord && s.rotation == rotation)
}

#[inline]
pub(super) fn sort_coords_by_explorer_proximity(state: &GameState, coords: &mut [HexCoord]) {
    let mut anchors: [HexCoord; 6] = [HexCoord::ORIGIN; 6];
    let mut n_anchors = 0usize;
    if let Some(actor) = get_acting_player_index(state)
        && let Some(ex) = state.players[actor as usize].explorer
    {
        anchors[n_anchors] = ex.pos.coord;
        n_anchors += 1;
    }
    for p in &state.players {
        if let Some(ex) = p.explorer
            && n_anchors < 6
            && !anchors[..n_anchors].contains(&ex.pos.coord)
        {
            anchors[n_anchors] = ex.pos.coord;
            n_anchors += 1;
        }
    }
    if n_anchors == 0 {
        coords.sort_unstable();
        return;
    }
    if coords.len() <= 128 {
        let mut keyed = [(0i16, HexCoord::ORIGIN); 128];
        let n = coords.len();
        for (dst, &c) in keyed[..n].iter_mut().zip(coords.iter()) {
            let mut best = i16::MAX;
            for &a in &anchors[..n_anchors] {
                let d = hex_distance(c, a);
                if d < best {
                    best = d;
                }
            }
            *dst = (best, c);
        }
        keyed[..n].sort_unstable_by_key(|&(best, c)| (best, c.q, c.r));
        for (dst, &(_, c)) in coords.iter_mut().zip(keyed[..n].iter()) {
            *dst = c;
        }
    } else {
        let mut keyed: Vec<(i16, HexCoord)> = coords
            .iter()
            .map(|&c| {
                let mut best = i16::MAX;
                for &a in &anchors[..n_anchors] {
                    let d = hex_distance(c, a);
                    if d < best {
                        best = d;
                    }
                }
                (best, c)
            })
            .collect();
        keyed.sort_unstable_by_key(|&(best, c)| (best, c.q, c.r));
        for (dst, (_, c)) in coords.iter_mut().zip(keyed) {
            *dst = c;
        }
    }
}

pub(super) struct PlacementFrontier {
    inhabited: InhabitedCoords,
    coords: Vec<HexCoord>,
    neighbor_masks: Vec<u8>,
    is_skyscraper: bool,
    effective_radius: Option<i16>,
}

impl PlacementFrontier {
    pub(super) fn compute(state: &GameState) -> Self {
        let inhabited = InhabitedCoords::from_state(state);
        let effective_radius = state.ruleset.effective_board_radius();
        let (mut coords, is_skyscraper) = get_candidate_placement_coords_unsorted(
            &state.board,
            inhabited.as_slice(),
            effective_radius,
        );
        if is_skyscraper {
            coords.retain(|&c| !is_coord_shielded(state, c));
        }
        sort_coords_by_explorer_proximity(state, &mut coords);
        let playmat_spec = state.effective_playmat_spec();
        let neighbor_masks: Vec<u8> = if state.board.is_empty() {
            vec![0x3F; coords.len()]
        } else {
            coords
                .iter()
                .map(|&c| compute_neighbor_portal_mask(&state.board, &state.cards, c, playmat_spec))
                .collect()
        };
        Self {
            inhabited,
            coords,
            neighbor_masks,
            is_skyscraper,
            effective_radius,
        }
    }
}

pub(super) fn get_legal_placements_for_card_with_frontier(
    state: &GameState,
    frontier: &PlacementFrontier,
    card_id: CardId,
    limit: usize,
) -> Vec<PlacementSlot> {
    let card_mask = card_outer_portal_mask(&state.cards, card_id);
    let board_empty = state.board.is_empty();

    let mut found = Vec::with_capacity(limit.min(frontier.coords.len() * 6));
    for (&coord, &nmask) in frontier.coords.iter().zip(frontier.neighbor_masks.iter()) {
        if !board_empty && nmask == 0 {
            continue;
        }
        for rotation in ALL_EDGES {
            let ok = if board_empty {
                coord == HexCoord::ORIGIN
            } else {
                (rotate_portal_mask(card_mask, rotation) & nmask) != 0
            };
            if ok {
                found.push(PlacementSlot {
                    coord,
                    rotation,
                    is_skyscraper: frontier.is_skyscraper,
                });
                if found.len() >= limit {
                    return found;
                }
            }
        }
    }
    if !found.is_empty() || frontier.is_skyscraper {
        return found;
    }

    if frontier.effective_radius.is_some() {
        for &coord in state.board.keys() {
            if frontier.inhabited.contains(coord) || is_coord_shielded(state, coord) {
                continue;
            }
            for rotation in ALL_EDGES {
                if is_placement_valid_at(state, card_id, coord, rotation) {
                    found.push(PlacementSlot {
                        coord,
                        rotation,
                        is_skyscraper: true,
                    });
                    if found.len() >= limit {
                        return found;
                    }
                }
            }
        }
    }

    found
}

pub(super) fn get_legal_placements_for_card(
    state: &GameState,
    card_id: CardId,
    limit: usize,
) -> Vec<PlacementSlot> {
    let frontier = PlacementFrontier::compute(state);
    get_legal_placements_for_card_with_frontier(state, &frontier, card_id, limit)
}

/// Sound sufficient O(1) lower bound returning `true` only when the board has at least `need`
/// (`<= 4`) pairwise-disjoint `(board_card, empty_hex)` frontier pairs.
#[must_use]
pub fn board_has_k_disjoint_open_frontier_pairs(state: &GameState, need: usize) -> bool {
    debug_assert!(
        need <= 4,
        "board_has_k_disjoint_open_frontier_pairs supports need <= 4"
    );
    if need == 0 {
        return true;
    }
    let target = need.min(4);
    let effective_radius = state.ruleset.effective_board_radius();
    let mut used_empty = [HexCoord::ORIGIN; 4];
    let mut found = 0usize;
    for placed in state.board.values() {
        if effective_radius.is_some_and(|r| hex_distance(HexCoord::ORIGIN, placed.coord) > r) {
            continue;
        }
        for edge in ALL_EDGES {
            if !get_world_tile_type(placed, &state.cards, edge).has_outer_portal() {
                continue;
            }
            let n = neighbor_coord(placed.coord, edge);
            if state.board.contains_key(&n) {
                continue;
            }
            if effective_radius.is_some_and(|r| hex_distance(HexCoord::ORIGIN, n) > r) {
                continue;
            }
            if used_empty[..found].contains(&n) {
                continue;
            }
            used_empty[found] = n;
            found += 1;
            if found >= target {
                return true;
            }
            break;
        }
    }
    false
}

#[must_use]
pub fn has_any_placement_for_hand(state: &GameState, hand: &[CardId]) -> bool {
    if hand.is_empty() {
        return false;
    }
    if state.board.is_empty() {
        return true;
    }
    if hand
        .iter()
        .any(|&cid| card_outer_portal_mask(&state.cards, cid) != 0)
    {
        let effective_radius = state.ruleset.effective_board_radius();
        for placed in state.board.values() {
            if effective_radius.is_some_and(|r| hex_distance(HexCoord::ORIGIN, placed.coord) > r) {
                continue;
            }
            for edge in ALL_EDGES {
                if !get_world_tile_type(placed, &state.cards, edge).has_outer_portal() {
                    continue;
                }
                let n = neighbor_coord(placed.coord, edge);
                if !state.board.contains_key(&n)
                    && effective_radius.is_none_or(|r| hex_distance(HexCoord::ORIGIN, n) <= r)
                {
                    return true;
                }
            }
        }
    }
    let frontier = PlacementFrontier::compute(state);
    hand.iter().any(|&cid| {
        !get_legal_placements_for_card_with_frontier(state, &frontier, cid, 1).is_empty()
    })
}

pub(super) fn is_maze_sealed_deadlock(state: &GameState) -> bool {
    let mut any_with_cards = false;
    for p in &state.players {
        if !p.hand.is_empty() {
            any_with_cards = true;
            if has_any_placement_for_hand(state, &p.hand) {
                return false;
            }
        }
    }
    any_with_cards
}
