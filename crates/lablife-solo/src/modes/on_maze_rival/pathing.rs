use crate::board::{
    best_connected_explorer_on, connected_occupied_component, flush_pending_wake_collapses,
};
use crate::cards::shares_any_power;
use crate::types::{ArchetypeState, SoloState, UsurpersWakeState};
use lablife_rules::graph::resolve_outer_neighbor;
use lablife_rules::hex::{hex_distance, ALL_EDGES};
use lablife_rules::types::{BoardMap, CardDef, EdgeIdx, HexCoord, PlaymatSpec};

/// Computes shortest 60° rotation step from `curr` toward `desired` (ties -> CW).
#[inline]
pub(super) fn step_edge_toward(curr: EdgeIdx, desired: EdgeIdx) -> EdgeIdx {
    let cw_dist = (desired + 6 - curr) % 6;
    if cw_dist == 0 {
        curr
    } else if cw_dist <= 3 {
        (curr + 1) % 6
    } else {
        (curr + 5) % 6
    }
}

/// Zero-alloc stack BFS over occupied board tiles from `origin` (blocking `exp_coord` on step 1)
/// returning `(first_step_edge_mask_achieving_min_dist, best_first_edge)` to the nearest tile
/// matching `target_mask` (Audit Loop 5 [CRITICAL-1]: eliminates infinite spin-in-place paralysis
/// around `WakeCollapse` holes and concave bays!).
pub(super) fn bfs_best_seek_edges(
    board: &BoardMap,
    cards: &[CardDef],
    origin: HexCoord,
    exp_coord: HexCoord,
    target_mask: u16,
    prefer_edge: EdgeIdx,
    playmat: Option<PlaymatSpec>,
) -> Option<(u8, EdgeIdx)> {
    if target_mask == 0 {
        return None;
    }
    let mut visited = [HexCoord::ORIGIN; 128];
    let mut first_edge_mask = [0u8; 128];
    let mut dists = [0u8; 128];
    visited[0] = origin;
    let mut len = 1usize;

    // Seed depth-1 occupied neighbors (excluding Explorer's hex; merge duplicate rim-wrap coords).
    for e in ALL_EDGES {
        let (nc, _) = resolve_outer_neighbor(origin, e, playmat);
        if board.contains_key(&nc) && nc != exp_coord && nc != origin {
            if let Some(pos) = visited[1..len].iter().position(|&x| x == nc) {
                first_edge_mask[1 + pos] |= 1u8 << e;
            } else if len < visited.len() {
                visited[len] = nc;
                first_edge_mask[len] = 1u8 << e;
                dists[len] = 1;
                len += 1;
            }
        }
    }
    let mut head = 1usize;

    let mut found_dist: Option<u8> = None;
    let mut optimal_edges = 0u8;

    while head < len {
        let cur = visited[head];
        let d = dists[head];
        let em = first_edge_mask[head];
        head += 1;

        if found_dist.is_some_and(|fd| d > fd) {
            break;
        }
        if let Some(placed) = board.get(&cur)
            && (cards[(placed.card_id as usize) - 1].power_mask() & target_mask) != 0
        {
            found_dist = Some(d);
            optimal_edges |= em;
            continue;
        }
        if found_dist.is_some() {
            continue;
        }
        for e in ALL_EDGES {
            let (nc, _) = resolve_outer_neighbor(cur, e, playmat);
            if !board.contains_key(&nc) || nc == origin {
                continue;
            }
            if let Some(pos) = visited[..len].iter().position(|&x| x == nc) {
                if dists[pos] == d + 1 {
                    first_edge_mask[pos] |= em;
                }
            } else if len < visited.len() {
                visited[len] = nc;
                first_edge_mask[len] = em;
                dists[len] = d + 1;
                len += 1;
            }
        }
    }

    if optimal_edges == 0 {
        return None;
    }
    // Pick optimal edge requiring fewest 60° turns from `prefer_edge` (ties -> CW).
    let best_edge = ALL_EDGES
        .iter()
        .copied()
        .filter(|&e| (optimal_edges & (1u8 << e)) != 0)
        .min_by_key(|&e| {
            let cw = (e + 6 - prefer_edge) % 6;
            let turns = cw.min(6 - cw);
            (turns, cw)
        })
        .unwrap_or(prefer_edge);
    Some((optimal_edges, best_edge))
}

/// Picks the open Contract slot matching `hex_card_mask` (or any open slot if `None`),
/// preferring Obsessed contracts first, ties leftmost.
pub(super) fn pick_rival_steal_slot(
    state: &SoloState,
    uw: &UsurpersWakeState,
    hex_card_mask: Option<u16>,
) -> Option<usize> {
    let mut best: Option<((u8, i32), usize)> = None;
    for (i, slot) in uw.slots.iter().enumerate() {
        let Some(cid) = *slot else {
            continue;
        };
        if let Some(hm) = hex_card_mask
            && (hm & state.cards[(cid as usize) - 1].power_mask()) == 0
        {
            continue;
        }
        let obs = uw
            .usurper_persona
            .is_some_and(|p| shares_any_power(&state.cards, cid, p));
        let key = (u8::from(obs), -(i as i32));
        if best.is_none_or(|(bk, _)| key > bk) {
            best = Some((key, i));
        }
    }
    best.map(|(_, idx)| idx)
}

/// Full multi-hex disconnected island moat rescue (Audit Loop 5 [CRITICAL-1]).
/// Whenever `WakeCollapse` maroons Rival on ANY component disconnected from Explorer,
/// relocates Rival to the closest hex (`dist >= 2`, fallback farthest) inside Explorer's component.
pub(super) fn relocate_marooned_rival(
    state: &mut SoloState,
    exp_coord: HexCoord,
    playmat: Option<PlaymatSpec>,
) {
    let (exp_comp, exp_comp_len) = connected_occupied_component(&state.board, exp_coord, playmat);
    let comp_slice = &exp_comp[..exp_comp_len];
    let needs_moat_rescue = if let ArchetypeState::UsurpersWake(uw) = &state.mode
        && let Some(rp) = uw.rival_pawn
    {
        !comp_slice.contains(&rp.pos.coord)
    } else {
        false
    };
    if !needs_moat_rescue {
        return;
    }
    let mut best_ge: Option<((i16, i16, i16), HexCoord)> = None;
    let mut best_far: Option<((i16, i16, i16), HexCoord)> = None;
    for &c in comp_slice {
        if c == exp_coord {
            continue;
        }
        let d = hex_distance(c, exp_coord);
        if d >= 2 {
            let k = (d, c.q, c.r);
            if best_ge.is_none_or(|(bk, _)| k < bk) {
                best_ge = Some((k, c));
            }
        }
        let fk = (-d, c.q, c.r);
        if best_far.is_none_or(|(bk, _)| fk < bk) {
            best_far = Some((fk, c));
        }
    }
    if let Some((_, tc)) = best_ge.or(best_far)
        && let Some(np) = best_connected_explorer_on(&state.board, &state.cards, tc, playmat)
        && let ArchetypeState::UsurpersWake(uw) = &mut state.mode
    {
        uw.rival_pawn = Some(np);
        flush_pending_wake_collapses(state);
    }
}
