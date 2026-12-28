use super::CoordSet8;
use crate::config::{PatronMotion, RivalBoardMode, SoloArchetypeConfig};
use crate::types::{ArchetypeState, SoloState};
use lablife_rules::graph::{BoardOverlay2, BoardOverlayEntry};
use lablife_rules::hex::neighbor_coord;
use lablife_rules::types::{BoardMap, EdgeIdx, ExplorerState, Facing, HexCoord};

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

/// Traces the contiguous occupied-hex Sightline ray from `origin` along `edge`.
#[inline]
pub fn sightline_ray(
    board: &BoardMap,
    origin: HexCoord,
    edge: EdgeIdx,
) -> (CoordSet8, Option<HexCoord>) {
    sightline_ray_with_overlay(board, origin, edge, BoardOverlay2::None)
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
                    .find(|&e| {
                        board_contains_with_overlay(&state.board, overlay, neighbor_coord(from, e))
                    })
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
