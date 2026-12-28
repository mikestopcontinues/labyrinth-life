use super::best_connected_explorer_on;
use crate::types::SoloState;
use lablife_rules::graph::{resolve_outer_neighbor, StepOption};
use lablife_rules::hex::{ccw_edge, cw_edge, hex_distance};
use lablife_rules::types::{BoardMap, ExplorerState, HexCoord, PlaymatSpec, Portal};

/// Computes Hunter `PathFollow` branch choice over the actual `options: [StepOption; 2]` returned
/// by `step_explorer` (fixes C6!).
pub fn choose_hunter_branch(
    board: &BoardMap,
    playmat: Option<PlaymatSpec>,
    hunter_coord: HexCoord,
    explorer_coord: HexCoord,
    options: [StepOption; 2],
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

    // Otherwise options are [Portal::Ccw, Portal::Cw]: `step_explorer` on `Facing::In -> Facing::Out`
    // keeps `(coord, world_edge)` unchanged, so project the actual next edge (`ccw_edge`/`cw_edge`)
    // through `resolve_outer_neighbor(..., playmat)` and compare distances, tie -> Cw.
    let dest_coord = |opt: StepOption| -> HexCoord {
        let target_edge = match opt.branch {
            Portal::Ccw => ccw_edge(opt.next.pos.world_edge),
            Portal::Cw => cw_edge(opt.next.pos.world_edge),
            Portal::Outer => opt.next.pos.world_edge,
        };
        resolve_outer_neighbor(opt.next.pos.coord, target_edge, playmat).0
    };
    let c0 = dest_coord(options[0]);
    let c1 = dest_coord(options[1]);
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
pub fn deterministic_cursed_branch(options: [StepOption; 2]) -> Portal {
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
