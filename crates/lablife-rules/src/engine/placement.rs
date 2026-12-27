use super::{
    get_acting_player_index, get_inhabited_coords, is_coord_in_scope, is_coord_in_scope_slice,
    is_coord_perimeter_shielded, place_card_in_board, InhabitedCoords,
};
use crate::graph::{
    card_outer_portal_mask, compute_neighbor_portal_mask, get_candidate_placement_coords_unsorted,
    get_world_tile_type, has_any_path_connection_at, is_board_connectivity_valid,
    rotate_portal_mask,
};
use crate::hex::{hex_distance, neighbor_coord, ALL_EDGES};
use crate::types::{
    BoardModifyScope, ConnectivityMode, DeadlockMode, GamePhase, GameState, HexCoord,
};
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
    stack_mode: bool,
) -> bool {
    if state.board.is_empty() {
        return coord == HexCoord::ORIGIN;
    }
    let playmat_radius = state.ruleset.effective_playmat_spec();
    // Adding a new card to an EMPTY hex (`!stack_mode`) on a valid board can never isolate
    // or disconnect any existing card — so TouchedOnly, AllCards, and SingleComponent are
    // mathematically identical to O(1) `has_any_path_connection_at`!
    if !stack_mode || state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly {
        has_any_path_connection_at(
            &state.board,
            &state.cards,
            card_id,
            coord,
            rotation,
            None,
            None,
            playmat_radius,
        )
    } else {
        let mut next_board = state.board.clone();
        place_card_in_board(
            &mut next_board,
            card_id,
            coord,
            rotation,
            stack_mode,
            state.ruleset.placement_overflow_mode,
        );
        is_board_connectivity_valid(
            &next_board,
            &state.cards,
            &[coord],
            state.ruleset.connectivity_mode,
            playmat_radius,
        )
    }
}

/// Fast O(1) single-slot placement validator matching `get_legal_placements_for_card` exactly.
pub(super) fn validate_single_placement(
    state: &GameState,
    card_id: CardId,
    coord: HexCoord,
    rotation: EdgeIdx,
    is_setup: bool,
) -> Option<PlacementSlot> {
    if rotation >= 6 {
        return None;
    }
    if state.board.is_empty() {
        return if coord == HexCoord::ORIGIN {
            Some(PlacementSlot {
                coord,
                rotation,
                is_skyscraper: false,
            })
        } else {
            None
        };
    }

    let scope = if is_setup {
        BoardModifyScope::AnyBoard
    } else {
        state.ruleset.placement_scope
    };
    let effective_radius = state.ruleset.effective_board_radius();

    // Fast path: empty frontier hex within radius & scope!
    if !state.board.contains_key(&coord) {
        let in_radius = effective_radius.is_none_or(|r| hex_distance(HexCoord::ORIGIN, coord) <= r);
        if in_radius {
            let touches_board = ALL_EDGES
                .iter()
                .any(|&e| state.board.contains_key(&neighbor_coord(coord, e)));
            if touches_board {
                let in_scope = if scope == BoardModifyScope::AnyBoard {
                    true
                } else {
                    let inhabited = get_inhabited_coords(state);
                    is_coord_in_scope(state, coord, scope, &inhabited)
                };
                if in_scope && is_placement_valid_at(state, card_id, coord, rotation, false) {
                    return Some(PlacementSlot {
                        coord,
                        rotation,
                        is_skyscraper: false,
                    });
                }
            }
        }
    }

    if state.board.contains_key(&coord) && is_coord_perimeter_shielded(state, coord) {
        return None;
    }

    // Fast path 2: full bounded Playmat skyscraper (all hexes within radius R are occupied ->
    // 0 empty hexes exist, so no empty-frontier scan is needed!)
    if !is_setup
        && scope == BoardModifyScope::AnyBoard
        && let Some(rad) = effective_radius
    {
        let max_hexes = 1usize + 3 * (rad as usize) * (rad as usize + 1);
        if state.board.len() >= max_hexes && state.board.contains_key(&coord) {
            let inhabited = get_inhabited_coords(state);
            if !inhabited.contains(&coord)
                && !is_coord_perimeter_shielded(state, coord)
                && is_placement_valid_at(state, card_id, coord, rotation, true)
            {
                return Some(PlacementSlot {
                    coord,
                    rotation,
                    is_skyscraper: true,
                });
            }
        }
    }

    // Slow path (skyscraper overflow, scoped fallback, or deadlock fallback): exact check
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
    // Precompute `best_dist` ONCE per coord (O(N) instead of O(N log N)) and `sort_unstable`
    // on the strict total order `(best_dist, q, r)` — bit-exact identical to `sort_by_key` with
    // zero driftsort buffer allocation!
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
    /// Precomputed 6-bit neighbor outer-portal mask for each coord in `coords` (18x fewer lookups!).
    neighbor_masks: Vec<u8>,
    is_skyscraper: bool,
    scoped_coords: Option<Vec<(HexCoord, u8)>>,
    effective_radius: Option<i16>,
    scope: BoardModifyScope,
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
            coords.retain(|&c| !is_coord_perimeter_shielded(state, c));
        }
        sort_coords_by_explorer_proximity(state, &mut coords);
        let playmat_spec = state.ruleset.effective_playmat_spec();
        let neighbor_masks: Vec<u8> = if state.board.is_empty() {
            vec![0x3F; coords.len()]
        } else {
            coords
                .iter()
                .map(|&c| compute_neighbor_portal_mask(&state.board, &state.cards, c, playmat_spec))
                .collect()
        };
        let is_setup = matches!(state.phase, GamePhase::SetupPlace { .. });
        let scope = if is_setup {
            BoardModifyScope::AnyBoard
        } else {
            state.ruleset.placement_scope
        };
        let scoped_coords = if scope != BoardModifyScope::AnyBoard && !state.board.is_empty() {
            Some(
                coords
                    .iter()
                    .copied()
                    .zip(neighbor_masks.iter().copied())
                    .filter(|&(c, _)| {
                        is_coord_in_scope_slice(state, c, scope, inhabited.as_slice())
                    })
                    .collect(),
            )
        } else {
            None
        };
        Self {
            inhabited,
            coords,
            neighbor_masks,
            is_skyscraper,
            scoped_coords,
            effective_radius,
            scope,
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
    let touched_only = state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly;

    let evaluate_masked =
        |coords: &[HexCoord], masks: &[u8], stack_mode: bool| -> Vec<PlacementSlot> {
            let mut found = Vec::with_capacity(limit.min(coords.len() * 6));
            let fast_bitmask = !stack_mode || touched_only;
            for (&coord, &nmask) in coords.iter().zip(masks.iter()) {
                if !board_empty && fast_bitmask && nmask == 0 {
                    continue;
                }
                for rotation in ALL_EDGES {
                    let ok = if board_empty {
                        coord == HexCoord::ORIGIN
                    } else if fast_bitmask {
                        (rotate_portal_mask(card_mask, rotation) & nmask) != 0
                    } else {
                        is_placement_valid_at(state, card_id, coord, rotation, stack_mode)
                    };
                    if ok {
                        found.push(PlacementSlot {
                            coord,
                            rotation,
                            is_skyscraper: stack_mode,
                        });
                        if found.len() >= limit {
                            return found;
                        }
                    }
                }
            }
            found
        };

    let evaluate_coords = |candidate_coords: &[HexCoord], stack_mode: bool| -> Vec<PlacementSlot> {
        let mut found = Vec::with_capacity(limit.min(candidate_coords.len() * 6));
        for &coord in candidate_coords {
            for rotation in ALL_EDGES {
                if is_placement_valid_at(state, card_id, coord, rotation, stack_mode) {
                    found.push(PlacementSlot {
                        coord,
                        rotation,
                        is_skyscraper: stack_mode,
                    });
                    if found.len() >= limit {
                        return found;
                    }
                }
            }
        }
        found
    };

    if let Some(scoped_pairs) = &frontier.scoped_coords {
        if !scoped_pairs.is_empty() {
            let sc_coords: Vec<HexCoord> = scoped_pairs.iter().map(|&(c, _)| c).collect();
            let sc_masks: Vec<u8> = scoped_pairs.iter().map(|&(_, m)| m).collect();
            let scoped_primary = evaluate_masked(&sc_coords, &sc_masks, frontier.is_skyscraper);
            if !scoped_primary.is_empty() {
                return scoped_primary;
            }
        }
        let scoped_stackable: Vec<HexCoord> = state
            .board
            .keys()
            .copied()
            .filter(|&c| {
                !frontier.inhabited.contains(c)
                    && !is_coord_perimeter_shielded(state, c)
                    && is_coord_in_scope_slice(
                        state,
                        c,
                        frontier.scope,
                        frontier.inhabited.as_slice(),
                    )
            })
            .collect();
        if !scoped_stackable.is_empty() {
            let scoped_stacked = evaluate_coords(&scoped_stackable, true);
            if !scoped_stacked.is_empty() {
                return scoped_stacked;
            }
        }
    }

    let primary = evaluate_masked(
        &frontier.coords,
        &frontier.neighbor_masks,
        frontier.is_skyscraper,
    );
    if !primary.is_empty() || frontier.is_skyscraper {
        return primary;
    }

    if frontier.effective_radius.is_some() {
        let stackable: Vec<HexCoord> = state
            .board
            .keys()
            .copied()
            .filter(|&c| !frontier.inhabited.contains(c) && !is_coord_perimeter_shielded(state, c))
            .collect();
        let stacked = evaluate_coords(&stackable, true);
        if !stacked.is_empty() {
            return stacked;
        }
    }

    if state.ruleset.deadlock_mode == DeadlockMode::FallbackPlace && !frontier.coords.is_empty() {
        let mut reopen = Vec::new();
        for &coord in &frontier.coords {
            for rotation in ALL_EDGES {
                reopen.push(PlacementSlot {
                    coord,
                    rotation,
                    is_skyscraper: false,
                });
                if reopen.len() >= limit {
                    return reopen;
                }
            }
        }
        return reopen;
    }

    Vec::new()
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
/// (`<= 4`) pairwise-disjoint `(board_card, empty_hex)` frontier pairs where `board_card` is
/// in-radius and has an outer portal facing an in-radius `empty_hex`.
///
/// Greedy assignment has zero false positives (can conservatively return `false` when an earlier
/// card claims a shared empty neighbor), so callers must only rely on `true` as a sufficient proof.
/// Used by action-encoding overlay fast paths: when `need == 3`, any board mutation touching `<= 2`
/// coordinates leaves at least one `(board_card, empty_hex)` open-portal pair untouched, proving
/// `has_any_placement_for_hand(next, next_hand) == true` (and `DeadlockTie` impossible) in O(1)!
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
            // Each `placed.coord` is visited at most once, so breaking ensures all `board_card`s
            // are distinct AND `used_empty` ensures all `empty_hex`s are distinct!
            break;
        }
    }
    false
}

pub fn has_any_placement_for_hand(state: &GameState, hand: &[CardId]) -> bool {
    if hand.is_empty() {
        return false;
    }
    if state.board.is_empty() {
        return true;
    }
    // Zero-allocation O(1) fast path (~15ns vs ~20,000ns full frontier + sort):
    // If any hand card has an outer portal (`card_mask != 0`) and ANY in-radius board card has an
    // outer portal facing an empty in-bounds hex `n`, there ALWAYS exists a rotation `r in 0..6`
    // connecting them (since `n` is an empty hex on a valid board, `!stack_mode` makes all
    // connectivity modes equivalent to `has_any_path_connection_at`).
    let is_setup = matches!(state.phase, GamePhase::SetupPlace { .. });
    let scope = if is_setup {
        BoardModifyScope::AnyBoard
    } else {
        state.ruleset.placement_scope
    };
    if scope == BoardModifyScope::AnyBoard
        && hand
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
    // Rare slow path (full Playmat skyscraper, scoped placement, or sealed maze): exact check
    let frontier = PlacementFrontier::compute(state);
    hand.iter()
        .any(|&cid| !get_legal_placements_for_card_with_frontier(state, &frontier, cid, 1).is_empty())
}

pub(super) fn is_maze_sealed_deadlock(state: &GameState) -> bool {
    if state.ruleset.deadlock_mode != DeadlockMode::DrawTie {
        return false;
    }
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
