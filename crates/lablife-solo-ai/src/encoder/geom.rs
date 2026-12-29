use lablife_rules::graph::{
    BoardOverlay2, card_outer_portal_mask, resolve_outer_neighbor, rotate_portal_mask,
};
use lablife_rules::hex::{ALL_EDGES, hex_distance};
use lablife_rules::types::{CardId, HexCoord, board_grid_slot};
use lablife_solo::config::PatronScoring;
use lablife_solo::types::{PatronTourState, SoloState};

/// Counts outer portals on `coord` (with rotated outer portal mask `wmask`) that face an empty,
/// in-bounds neighbor cell (open expandable maze frontier!).
pub(super) fn open_frontier_portals_on(state: &SoloState, coord: HexCoord, wmask: u8) -> u8 {
    let playmat = state.config.common.board.playmat_spec();
    let radius = state.config.common.board.board_radius_limit();
    let mut open = 0u8;
    for e in ALL_EDGES {
        if (wmask & (1u8 << e)) == 0 {
            continue;
        }
        let (nc, _) = resolve_outer_neighbor(coord, e, playmat);
        if !state.board.contains_key(&nc)
            && radius.is_none_or(|r| hex_distance(HexCoord::ORIGIN, nc) <= r)
        {
            open += 1;
        }
    }
    open
}

/// Computes global maze health across the entire board in ONE pass:
/// `(open_frontier_portals, connected_portal_pairs, goal_matching_cards, poison_matching_cards, min_frontier_dist_to_target)`.
pub(super) fn compute_board_maze_health(
    state: &SoloState,
    pos_mask: u16,
    poison_mask: u16,
    frontier_target: Option<HexCoord>,
) -> (u16, u16, u16, u16, u8) {
    let playmat = state.config.common.board.playmat_spec();
    let radius = state.config.common.board.board_radius_limit();
    let mut open_frontier = 0u16;
    let mut connected_dir_edges = 0u16;
    let mut goal_cards = 0u16;
    let mut poison_cards = 0u16;
    let mut best_fr_dist = 12i16;
    for placed in state.board.values() {
        let cm = state.card(placed.card_id).power_mask();
        if (cm & pos_mask) != 0 {
            goal_cards += 1;
        }
        if (cm & poison_mask) != 0 {
            poison_cards += 1;
        }
        let wmask = rotate_portal_mask(
            card_outer_portal_mask(&state.cards, placed.card_id),
            placed.rotation,
        );
        for e in ALL_EDGES {
            if (wmask & (1u8 << e)) == 0 {
                continue;
            }
            let (nc, opp_e) = resolve_outer_neighbor(placed.coord, e, playmat);
            if let Some(nbr) = state.board.get(&nc) {
                let nmask = rotate_portal_mask(
                    card_outer_portal_mask(&state.cards, nbr.card_id),
                    nbr.rotation,
                );
                if (nmask & (1u8 << opp_e)) != 0 {
                    connected_dir_edges += 1;
                }
            } else if radius.is_none_or(|r| hex_distance(HexCoord::ORIGIN, nc) <= r) {
                open_frontier += 1;
                if let Some(ft) = frontier_target {
                    best_fr_dist = best_fr_dist.min(hex_distance(nc, ft));
                }
            }
        }
    }
    (
        open_frontier,
        connected_dir_edges / 2,
        goal_cards,
        poison_cards,
        best_fr_dist.clamp(0, 12) as u8,
    )
}

/// Zero-alloc O(1)-bitset bounded BFS (`d <= 12`) over placed board cards (with optional
/// `BoardOverlay2`) through matching outer portal pairs.
pub(super) fn board_bfs_portal_dist_with_overlay(
    state: &SoloState,
    overlay: BoardOverlay2,
    src: HexCoord,
    dst: HexCoord,
) -> Option<u8> {
    if src == dst {
        return Some(0);
    }
    if overlay.resolve(&state.board, src).is_none() || overlay.resolve(&state.board, dst).is_none()
    {
        return None;
    }
    let playmat = state.config.common.board.playmat_spec();
    let mut visited_bits = [0u64; 9];
    let mut ov_vis = [HexCoord::ORIGIN; 16];
    let mut ov_vis_len = 0usize;
    if let Some(slot) = board_grid_slot(src) {
        visited_bits[slot >> 6] |= 1u64 << (slot & 63);
    } else {
        ov_vis[0] = src;
        ov_vis_len = 1;
    }
    let mut queue = [(HexCoord::ORIGIN, 0u8); 128];
    let mut head = 0usize;
    let mut tail = 1usize;
    queue[0] = (src, 0);
    while head < tail {
        let (curr, d) = queue[head];
        head += 1;
        if d >= 12 {
            continue;
        }
        let Some((cid, rot)) = overlay.resolve(&state.board, curr) else {
            continue;
        };
        let wmask = rotate_portal_mask(card_outer_portal_mask(&state.cards, cid), rot);
        for e in ALL_EDGES {
            if (wmask & (1u8 << e)) == 0 {
                continue;
            }
            let (nc, opp_e) = resolve_outer_neighbor(curr, e, playmat);
            let already = if let Some(slot) = board_grid_slot(nc) {
                (visited_bits[slot >> 6] & (1u64 << (slot & 63))) != 0
            } else {
                ov_vis[..ov_vis_len].contains(&nc)
            };
            if already {
                continue;
            }
            let Some((ncid, nrot)) = overlay.resolve(&state.board, nc) else {
                continue;
            };
            let nmask = rotate_portal_mask(card_outer_portal_mask(&state.cards, ncid), nrot);
            if (nmask & (1u8 << opp_e)) == 0 {
                continue;
            }
            if nc == dst {
                return Some(d + 1);
            }
            if tail < queue.len() {
                if let Some(slot) = board_grid_slot(nc) {
                    visited_bits[slot >> 6] |= 1u64 << (slot & 63);
                } else if ov_vis_len < ov_vis.len() {
                    ov_vis[ov_vis_len] = nc;
                    ov_vis_len += 1;
                }
                queue[tail] = (nc, d + 1);
                tail += 1;
            }
        }
    }
    None
}

/// Zero-alloc bounded BFS (`d <= 12`) over placed board cards through matching outer portal pairs.
pub(super) fn board_bfs_portal_dist(state: &SoloState, src: HexCoord, dst: HexCoord) -> Option<u8> {
    board_bfs_portal_dist_with_overlay(state, BoardOverlay2::None, src, dst)
}

/// Exact `PatronTour` Commission + Panorama (`DistanceScaled`) + Taste score (`0..=5`) for a card
/// with power mask `card_mask` sitting at Sightline distance `dist >= 1`.
pub(super) fn patron_commission_pts_at_dist(
    state: &SoloState,
    pt: &PatronTourState,
    scoring: PatronScoring,
    taste_bonus_pts: u8,
    patron_mask: u16,
    card_mask: u16,
    dist: u8,
) -> u8 {
    let taste_mask = pt
        .taste_persona
        .map_or(0u16, |tp| state.card(tp).power_mask());
    let mut best = 0u8;
    for &comm_id in pt.commissions.iter().flatten() {
        let c_m = state.card(comm_id).power_mask();
        if (card_mask & c_m) == 0 {
            continue;
        }
        let is_dual = scoring == PatronScoring::DualLens
            && (patron_mask & c_m) != 0
            && ((card_mask | patron_mask) & c_m) == c_m;
        let base = match scoring {
            PatronScoring::StrictSightline => {
                if dist >= 2 {
                    2u8
                } else {
                    1u8
                }
            }
            PatronScoring::DualLens => {
                if is_dual {
                    3u8
                } else if dist >= 2 {
                    2u8
                } else {
                    1u8
                }
            }
            PatronScoring::DistanceScaled { cap } => dist.min(cap).max(1),
        };
        let is_taste = taste_mask != 0 && (c_m & taste_mask) != 0;
        best = best.max(base + if is_taste { taste_bonus_pts } else { 0 });
    }
    best.min(5)
}

/// Evaluates the highest Panorama+Taste Commission score (`0..=5`) on a Patron Sightline ray slice
/// `ray` (`dist = 1..`) plus Explorer's `board_bfs_portal_dist` to that best matching hex,
/// optionally excluding `skip_coord` (e.g. a hex Diva Selfie will eat at end of turn!).
pub(super) fn patron_ray_best_pts_and_bfs(
    state: &SoloState,
    pt: &PatronTourState,
    scoring: PatronScoring,
    taste_bonus_pts: u8,
    pos_mask: u16,
    ray: &[HexCoord],
    skip_coord: Option<HexCoord>,
) -> (u8, Option<u8>) {
    let pc = pt.patron.pos.coord;
    let exp_c = state.explorer.pos.coord;
    let patron_mask = state
        .board
        .get(&pc)
        .map_or(0u16, |p| state.card(p.card_id).power_mask());
    let mut best_pts = 0u8;
    let mut best_bfs: Option<u8> = None;
    for (ri, &c) in ray.iter().enumerate() {
        if skip_coord == Some(c) {
            continue;
        }
        let Some(p) = state.board.get(&c) else {
            continue;
        };
        let cm = state.card(p.card_id).power_mask();
        if (cm & pos_mask) == 0 {
            continue;
        }
        let pts = patron_commission_pts_at_dist(
            state,
            pt,
            scoring,
            taste_bonus_pts,
            patron_mask,
            cm,
            (ri + 1) as u8,
        );
        if pts == 0 {
            continue;
        }
        let bfs = board_bfs_portal_dist(state, exp_c, c);
        let better = pts > best_pts
            || (pts == best_pts
                && match (bfs, best_bfs) {
                    (Some(d), Some(bd)) => d < bd,
                    (Some(_), None) => true,
                    _ => false,
                });
        if better {
            best_pts = pts;
            best_bfs = bfs;
        }
    }
    (best_pts, best_bfs)
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PlacementGeom {
    pub wmask: u8,
    pub edge_scores: [f32; 6],
    pub net_open_frontier_delta: i16,
    pub connected_bridges: u8,
    pub blocked_junctions: u8,
}

/// Computes rotated world outer portals, per-edge junction quality, and exact open-frontier delta
/// for placing `card_id` at `(coord, rotation)` (handles both empty-cell `PlayCard` and in-place
/// `PowerLogic`/`PowerCreativity` replacements).
pub(crate) fn compute_placement_geom(
    state: &SoloState,
    card_id: CardId,
    coord: HexCoord,
    rotation: u8,
) -> PlacementGeom {
    let playmat = state.config.common.board.playmat_spec();
    let radius = state.config.common.board.board_radius_limit();
    let wmask = rotate_portal_mask(card_outer_portal_mask(&state.cards, card_id), rotation);
    let existing_old_open = state.board.get(&coord).map(|old| {
        let old_wmask = rotate_portal_mask(
            card_outer_portal_mask(&state.cards, old.card_id),
            old.rotation,
        );
        open_frontier_portals_on(state, coord, old_wmask)
    });

    let mut edge_scores = [0.0f32; 6];
    let mut connected_bridges = 0u8;
    let mut blocked_junctions = 0u8;
    let mut added_open = 0u8;
    let mut consumed_open = 0u8;

    for e in ALL_EDGES {
        let has_p = (wmask & (1u8 << e)) != 0;
        let (nc, opp_e) = resolve_outer_neighbor(coord, e, playmat);
        if nc != coord
            && let Some(nbr) = state.board.get(&nc)
        {
            let nmask = rotate_portal_mask(
                card_outer_portal_mask(&state.cards, nbr.card_id),
                nbr.rotation,
            );
            let nbr_has_p = (nmask & (1u8 << opp_e)) != 0;
            if has_p && nbr_has_p {
                edge_scores[e as usize] = 1.0;
                connected_bridges += 1;
            } else if has_p != nbr_has_p {
                edge_scores[e as usize] = -0.5;
                blocked_junctions += 1;
            }
            if existing_old_open.is_none() && nbr_has_p {
                consumed_open += 1;
            }
        } else {
            let in_bounds = radius.is_none_or(|r| hex_distance(HexCoord::ORIGIN, nc) <= r);
            if has_p && in_bounds {
                edge_scores[e as usize] = 0.5;
                added_open += 1;
            } else if has_p {
                edge_scores[e as usize] = -0.25;
            }
        }
    }

    let net_open_frontier_delta = match existing_old_open {
        Some(old_open) => i16::from(added_open) - i16::from(old_open),
        None => i16::from(added_open) - i16::from(consumed_open),
    };

    PlacementGeom {
        wmask,
        edge_scores,
        net_open_frontier_delta,
        connected_bridges,
        blocked_junctions,
    }
}
