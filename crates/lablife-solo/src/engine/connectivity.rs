use crate::types::SoloState;
use lablife_rules::graph::{get_world_tile_type, resolve_outer_neighbor};
use lablife_rules::hex::ALL_EDGES;
use lablife_rules::types::{BoardMap, CardDef, CardId, EdgeIdx, HexCoord, PlacedCard, PlaymatSpec};

fn coord_has_path_neighbor(
    board: &BoardMap,
    cards: &[CardDef],
    coord: HexCoord,
    playmat: Option<PlaymatSpec>,
) -> bool {
    let Some(placed) = board.get(&coord) else {
        return false;
    };
    for edge in ALL_EDGES {
        if !get_world_tile_type(placed, cards, edge).has_outer_portal() {
            continue;
        }
        let (n_coord, target_edge) = resolve_outer_neighbor(coord, edge, playmat);
        if let Some(neighbor) = board.get(&n_coord)
            && get_world_tile_type(neighbor, cards, target_edge).has_outer_portal()
        {
            return true;
        }
    }
    false
}

/// Monotonic path-connectivity validator (Audit Loop 2 H4):
/// 1. Every `newly_placed_or_rotated` coord present in `after` has >= 1 path-connected neighbor
///    (when `after.len() > 1`).
/// 2. No surviving card that had >= 1 path-connected neighbor in `before` drops to 0 in `after`.
/// 3. No two surviving cards in the same path-connected component in `before` end up in different
///    components in `after` (forbids multi-card island splits while allowing moves next to
///    pre-existing eroded/devoured orphans).
fn preserves_or_improves_connectivity(
    before: &BoardMap,
    after: &BoardMap,
    cards: &[CardDef],
    newly_placed_or_rotated: &[HexCoord],
    playmat: Option<PlaymatSpec>,
) -> bool {
    if after.len() <= 1 {
        return true;
    }
    for &c in newly_placed_or_rotated {
        if after.contains_key(&c) && !coord_has_path_neighbor(after, cards, c, playmat) {
            return false;
        }
    }
    let mut b_coords = [HexCoord::ORIGIN; 128];
    let mut b_len = 0usize;
    for &c in before.keys() {
        if b_len < 128 {
            b_coords[b_len] = c;
            b_len += 1;
        }
    }
    let mut a_coords = [HexCoord::ORIGIN; 128];
    let mut a_len = 0usize;
    for &c in after.keys() {
        if a_len < 128 {
            a_coords[a_len] = c;
            a_len += 1;
        }
    }

    let assign_comps = |board: &BoardMap,
                        coords: &[HexCoord],
                        comp_out: &mut [u8; 128],
                        deg_out: &mut [u8; 128]| {
        let mut next_comp = 1u8;
        let mut queue = [0usize; 128];
        for start in 0..coords.len() {
            if comp_out[start] != 0 {
                continue;
            }
            let cid = next_comp;
            next_comp = next_comp.saturating_add(1);
            comp_out[start] = cid;
            let mut qh = 0usize;
            let mut qt = 0usize;
            queue[qt] = start;
            qt += 1;
            while qh < qt {
                let u = queue[qh];
                qh += 1;
                let uc = coords[u];
                let Some(placed) = board.get(&uc) else {
                    continue;
                };
                for edge in ALL_EDGES {
                    if !get_world_tile_type(placed, cards, edge).has_outer_portal() {
                        continue;
                    }
                    let (nc, target_edge) = resolve_outer_neighbor(uc, edge, playmat);
                    if let Some(neighbor) = board.get(&nc)
                        && get_world_tile_type(neighbor, cards, target_edge).has_outer_portal()
                    {
                        deg_out[u] = deg_out[u].saturating_add(1);
                        if let Some(v) = coords.iter().position(|&x| x == nc)
                            && comp_out[v] == 0
                        {
                            comp_out[v] = cid;
                            queue[qt] = v;
                            qt += 1;
                        }
                    }
                }
            }
        }
    };

    let mut b_comp = [0u8; 128];
    let mut b_deg = [0u8; 128];
    assign_comps(before, &b_coords[..b_len], &mut b_comp, &mut b_deg);

    let mut a_comp = [0u8; 128];
    let mut a_deg = [0u8; 128];
    assign_comps(after, &a_coords[..a_len], &mut a_comp, &mut a_deg);

    let mut b_to_a_comp = [0u8; 129];
    for bi in 0..b_len {
        let c = b_coords[bi];
        let Some(ai) = a_coords[..a_len].iter().position(|&x| x == c) else {
            continue;
        };
        if b_deg[bi] > 0 && a_deg[ai] == 0 {
            return false;
        }
        let bc = usize::from(b_comp[bi]);
        let ac = a_comp[ai];
        if b_to_a_comp[bc] == 0 {
            b_to_a_comp[bc] = ac;
        } else if b_to_a_comp[bc] != ac {
            return false;
        }
    }
    true
}

pub(super) fn rotation_preserves_connectivity(
    state: &SoloState,
    coord: HexCoord,
    rotation: EdgeIdx,
    playmat: Option<PlaymatSpec>,
) -> bool {
    let mut tmp = state.board.clone();
    if let Some(p) = tmp.get_mut(&coord) {
        p.rotation = rotation % 6;
    } else {
        return false;
    }
    preserves_or_improves_connectivity(&state.board, &tmp, &state.cards, &[coord], playmat)
}

pub(super) fn brawn_preserves_connectivity(
    state: &SoloState,
    from: HexCoord,
    to: HexCoord,
    rotation: EdgeIdx,
    playmat: Option<PlaymatSpec>,
) -> bool {
    if state.board.contains_key(&to) {
        return false;
    }
    let mut tmp = state.board.clone();
    let Some(mut moved) = tmp.remove(&from) else {
        return false;
    };
    moved.coord = to;
    moved.rotation = rotation % 6;
    tmp.insert(to, moved);
    preserves_or_improves_connectivity(&state.board, &tmp, &state.cards, &[to], playmat)
}

pub(super) fn deviance_preserves_connectivity(
    state: &SoloState,
    coord_a: HexCoord,
    coord_b: HexCoord,
    rotation_a: EdgeIdx,
    rotation_b: EdgeIdx,
    playmat: Option<PlaymatSpec>,
) -> bool {
    let mut tmp = state.board.clone();
    let (Some(mut pa), Some(mut pb)) = (tmp.remove(&coord_a), tmp.remove(&coord_b)) else {
        return false;
    };
    pa.coord = coord_b;
    pa.rotation = rotation_a % 6;
    pb.coord = coord_a;
    pb.rotation = rotation_b % 6;
    tmp.insert(coord_b, pa);
    tmp.insert(coord_a, pb);
    preserves_or_improves_connectivity(
        &state.board,
        &tmp,
        &state.cards,
        &[coord_a, coord_b],
        playmat,
    )
}

pub(super) fn creativity_preserves_connectivity(
    state: &SoloState,
    hand_card_id: CardId,
    target: HexCoord,
    rotation: EdgeIdx,
    playmat: Option<PlaymatSpec>,
) -> bool {
    let mut tmp = state.board.clone();
    if !tmp.contains_key(&target) {
        return false;
    }
    tmp.insert(target, PlacedCard::new(hand_card_id, target, rotation % 6));
    preserves_or_improves_connectivity(&state.board, &tmp, &state.cards, &[target], playmat)
}

pub(super) fn removal_preserves_connectivity(
    state: &SoloState,
    coord: HexCoord,
    playmat: Option<PlaymatSpec>,
) -> bool {
    let mut tmp = state.board.clone();
    if tmp.remove(&coord).is_none() {
        return false;
    }
    preserves_or_improves_connectivity(&state.board, &tmp, &state.cards, &[], playmat)
}
