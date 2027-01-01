use super::CoordSet8;
use crate::config::{PatronMotion, RivalBoardMode, SoloArchetypeConfig};
use crate::types::{ArchetypeState, SoloState};
use lablife_rules::graph::{BoardOverlay2, BoardOverlayEntry, resolve_outer_neighbor};
use lablife_rules::hex::{hex_distance, opposite_edge};
use lablife_rules::types::{BoardMap, EdgeIdx, ExplorerState, Facing, HexCoord, PlaymatSpec};

/// Steps one hex forward along `edge`, respecting optional `playmat` rim U-turn loops.
/// Returns `(next_coord, continue_edge)`: on `OpenTable` (`playmat == None`) or interior hexes,
/// `next_coord == neighbor_coord(coord, edge)` and `continue_edge == edge % 6` (bit-identical);
/// across a Playmat rim loop, bends cleanly inward (`opposite_edge(entry_edge)`).
#[inline]
pub fn step_sightline_hex(
    coord: HexCoord,
    edge: EdgeIdx,
    playmat: Option<PlaymatSpec>,
) -> (HexCoord, EdgeIdx) {
    let (next_coord, entry_edge) = resolve_outer_neighbor(coord, edge % 6, playmat);
    (next_coord, opposite_edge(entry_edge))
}

#[inline]
fn board_contains_with_overlay(board: &BoardMap, overlay: BoardOverlay2, coord: HexCoord) -> bool {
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
/// from `origin` along `edge` (`0..6`), respecting `overlay` and optional `playmat` rim wraps.
/// Empty hexes block the ray; a visited-coord guard ensures rim-wrapped rays never cycle.
/// Returns `Some(distance)` (`1..=16`) if `target` is illuminated, else `None`.
pub fn is_on_sightline_with_overlay(
    board: &BoardMap,
    origin: HexCoord,
    edge: EdgeIdx,
    target: HexCoord,
    overlay: BoardOverlay2,
    playmat: Option<PlaymatSpec>,
) -> Option<u8> {
    let mut visited = [HexCoord::ORIGIN; 17];
    visited[0] = origin;
    let (mut probe, mut cur_edge) = step_sightline_hex(origin, edge, playmat);
    for dist in 1..=16u8 {
        let v_len = usize::from(dist);
        if visited[..v_len].contains(&probe) {
            return None;
        }
        if !board_contains_with_overlay(board, overlay, probe) {
            return None;
        }
        if probe == target {
            return Some(dist);
        }
        visited[v_len] = probe;
        (probe, cur_edge) = step_sightline_hex(probe, cur_edge, playmat);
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
    playmat: Option<PlaymatSpec>,
) -> Option<u8> {
    is_on_sightline_with_overlay(board, origin, edge, target, BoardOverlay2::None, playmat)
}

/// Traces the contiguous occupied-hex Sightline ray from `origin` along `edge`, respecting
/// `overlay` and optional `playmat` rim wraps (with visited-coord cycle guard).
/// Returns `(occupied_ray_coords, first_empty_extension_coord)` (up to 8 coords in `CoordSet8`).
pub fn sightline_ray_with_overlay(
    board: &BoardMap,
    origin: HexCoord,
    edge: EdgeIdx,
    overlay: BoardOverlay2,
    playmat: Option<PlaymatSpec>,
) -> (CoordSet8, Option<HexCoord>) {
    let mut visited = [HexCoord::ORIGIN; 17];
    visited[0] = origin;
    let mut ray = CoordSet8::new();
    let (mut probe, mut cur_edge) = step_sightline_hex(origin, edge, playmat);
    for v_len in 1..=16usize {
        if visited[..v_len].contains(&probe) {
            return (ray, None);
        }
        if !board_contains_with_overlay(board, overlay, probe) {
            let ext = if playmat
                .is_some_and(|spec| hex_distance(HexCoord::ORIGIN, probe) > spec.radius)
            {
                None
            } else {
                Some(probe)
            };
            return (ray, ext);
        }
        ray.push(probe);
        visited[v_len] = probe;
        (probe, cur_edge) = step_sightline_hex(probe, cur_edge, playmat);
    }
    (ray, None)
}

/// Traces the contiguous occupied-hex Sightline ray from `origin` along `edge`.
#[inline]
pub fn sightline_ray(
    board: &BoardMap,
    origin: HexCoord,
    edge: EdgeIdx,
    playmat: Option<PlaymatSpec>,
) -> (CoordSet8, Option<HexCoord>) {
    sightline_ray_with_overlay(board, origin, edge, BoardOverlay2::None, playmat)
}

/// Traces every contiguous occupied hex illuminated by the straight Sightline ray from `origin`
/// along `edge` (up to the engine's full 16-hex sightline range, matching `is_on_sightline`).
#[must_use]
pub fn trace_sightline_coords(
    board: &BoardMap,
    origin: HexCoord,
    edge: EdgeIdx,
    playmat: Option<PlaymatSpec>,
) -> Vec<HexCoord> {
    let mut visited = [HexCoord::ORIGIN; 17];
    visited[0] = origin;
    let mut out = Vec::new();
    let (mut probe, mut cur_edge) = step_sightline_hex(origin, edge, playmat);
    for v_len in 1..=16usize {
        if visited[..v_len].contains(&probe) || !board.contains_key(&probe) {
            break;
        }
        out.push(probe);
        visited[v_len] = probe;
        (probe, cur_edge) = step_sightline_hex(probe, cur_edge, playmat);
    }
    out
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
pub fn pick_vista_cw(
    board: &BoardMap,
    from: HexCoord,
    cur_e: EdgeIdx,
    playmat: Option<PlaymatSpec>,
) -> EdgeIdx {
    (1..=5u8)
        .map(|d| (cur_e + d) % 6)
        .find(|&e| sightline_ray(board, from, e, playmat).0.len() >= 2)
        .or_else(|| {
            (1..=5u8)
                .map(|d| (cur_e + d) % 6)
                .find(|&e| board.contains_key(&resolve_outer_neighbor(from, e, playmat).0))
        })
        .unwrap_or((cur_e + 1) % 6)
}

/// Predicts the next-turn Sightline `(occupied_ray, first_empty_extension)` for touring/clockwork
/// pawns (`PatronTour` & On-Maze `UsurpersWake`) given optional candidate board `overlay`.
pub fn predict_next_sightline_ray_with_overlay(
    state: &SoloState,
    overlay: BoardOverlay2,
) -> Option<(CoordSet8, Option<HexCoord>)> {
    let playmat = state.config.common.board.playmat_spec();
    let pick_vista_ov = |from: HexCoord, cur_e: EdgeIdx| -> EdgeIdx {
        (1..=5u8)
            .map(|d| (cur_e + d) % 6)
            .find(|&e| {
                sightline_ray_with_overlay(&state.board, from, e, overlay, playmat)
                    .0
                    .len()
                    >= 2
            })
            .or_else(|| {
                (1..=5u8).map(|d| (cur_e + d) % 6).find(|&e| {
                    board_contains_with_overlay(
                        &state.board,
                        overlay,
                        resolve_outer_neighbor(from, e, playmat).0,
                    )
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
                    PatronMotion::TurnAwayOnScore => {
                        (pt.patron.pos.coord, (pt.patron_edge + 3) % 6)
                    }
                    PatronMotion::WanderingCelebrity => {
                        let (fwd, fwd_edge) =
                            step_sightline_hex(pt.patron.pos.coord, pt.patron_edge, playmat);
                        if board_contains_with_overlay(&state.board, overlay, fwd)
                            && fwd != exp_coord
                        {
                            let (ahead, _) = resolve_outer_neighbor(fwd, fwd_edge, playmat);
                            let next_e =
                                if board_contains_with_overlay(&state.board, overlay, ahead) {
                                    fwd_edge
                                } else {
                                    pick_vista_ov(fwd, fwd_edge)
                                };
                            (fwd, next_e)
                        } else {
                            (
                                pt.patron.pos.coord,
                                pick_vista_ov(pt.patron.pos.coord, pt.patron_edge),
                            )
                        }
                    }
                }
            };
            Some(sightline_ray_with_overlay(
                &state.board,
                nc,
                ne,
                overlay,
                playmat,
            ))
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
                let (fwd, fwd_edge) = step_sightline_hex(rp.pos.coord, uw.rival_edge, playmat);
                match rival_board_mode {
                    RivalBoardMode::ClockworkAdvance | RivalBoardMode::ClockworkAdvanceGapPause => {
                        if board_contains_with_overlay(&state.board, overlay, fwd)
                            && fwd != exp_coord
                        {
                            let (ahead, _) = resolve_outer_neighbor(fwd, fwd_edge, playmat);
                            let next_e =
                                if board_contains_with_overlay(&state.board, overlay, ahead) {
                                    fwd_edge
                                } else {
                                    pick_vista_ov(fwd, fwd_edge)
                                };
                            (fwd, next_e)
                        } else if uw.rival_edge_locked_this_turn {
                            (rp.pos.coord, uw.rival_edge)
                        } else if *rival_board_mode == RivalBoardMode::ClockworkAdvanceGapPause
                            && !board_contains_with_overlay(&state.board, overlay, fwd)
                        {
                            (rp.pos.coord, pick_vista_ov(rp.pos.coord, uw.rival_edge))
                        } else if let Some((step_c, step_cont_e)) = (1..=5u8)
                            .map(|d| (uw.rival_edge + d) % 6)
                            .map(|e| step_sightline_hex(rp.pos.coord, e, playmat))
                            .find(|&(c, _)| {
                                board_contains_with_overlay(&state.board, overlay, c)
                                    && c != exp_coord
                            })
                        {
                            let (ahead, _) = resolve_outer_neighbor(step_c, step_cont_e, playmat);
                            let next_e =
                                if board_contains_with_overlay(&state.board, overlay, ahead) {
                                    step_cont_e
                                } else {
                                    pick_vista_ov(step_c, step_cont_e)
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
                            (fwd, fwd_edge)
                        } else {
                            (rp.pos.coord, (uw.rival_edge + 1) % 6)
                        }
                    }
                    RivalBoardMode::OffBoardMarket => (rp.pos.coord, uw.rival_edge),
                }
            };
            Some(sightline_ray_with_overlay(
                &state.board,
                nc,
                ne,
                overlay,
                playmat,
            ))
        }
        _ => None,
    }
}
