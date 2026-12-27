use crate::hex::{ALL_EDGES, get_coords_within_radius, hex_distance, neighbor_coord};
use crate::types::{BoardMap, HexCoord, board_grid_slot};
use std::collections::{BTreeSet, HashSet};

/// Stack-friendly, unsorted candidate placement coord finder supporting an optional logically
/// removed `excluded` coordinate (avoids cloning `BoardMap` during `PowerBrawn`).
pub fn get_candidate_placement_coords_unsorted_excluding(
    board: &BoardMap,
    inhabited: &[HexCoord],
    excluded: Option<HexCoord>,
    board_radius_limit: Option<i16>,
) -> (Vec<HexCoord>, bool) {
    let eff_len = board.len() - usize::from(excluded.is_some_and(|ex| board.contains_key(&ex)));
    if eff_len == 0 {
        return (vec![HexCoord::ORIGIN], false);
    }

    let mut seen_grid = [0u64; 9];
    let mut candidates = Vec::with_capacity(eff_len.saturating_mul(2).max(8));
    let mut overflow_seen: Option<BTreeSet<HexCoord>> = None;
    for &coord in board.keys() {
        if excluded == Some(coord) {
            continue;
        }
        for edge in ALL_EDGES {
            let n = neighbor_coord(coord, edge);
            if let Some(lim) = board_radius_limit
                && hex_distance(HexCoord::ORIGIN, n) > lim
            {
                continue;
            }
            if excluded == Some(n) || !board.contains_key(&n) {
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
            .filter(|c| excluded == Some(*c) || !board.contains_key(c))
            .collect();
        if !empty_in_bounds.is_empty() {
            return (empty_in_bounds, false);
        }

        let stackable: Vec<HexCoord> = board
            .keys()
            .copied()
            .filter(|c| excluded != Some(*c) && !inhabited.contains(c))
            .collect();
        return (stackable, true);
    }

    (Vec::new(), false)
}

/// Stack-friendly, unsorted variant of `get_candidate_placement_coords` for `PlacementFrontier`,
/// avoiding both `HashSet<RandomState>` allocation and a redundant sort before proximity sorting.
pub fn get_candidate_placement_coords_unsorted(
    board: &BoardMap,
    inhabited: &[HexCoord],
    board_radius_limit: Option<i16>,
) -> (Vec<HexCoord>, bool) {
    get_candidate_placement_coords_unsorted_excluding(board, inhabited, None, board_radius_limit)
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
