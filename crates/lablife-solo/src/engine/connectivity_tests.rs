use super::BeforeConnectivity;
use crate::board::{card_outer_portal_mask, find_connecting_rotation, rotate_portal_mask};
use crate::types::SplitMix64;
use lablife_core::{DeckGenerationConfig, PlaymatRimMode, default_canonical_deck};
use lablife_rules::graph::{
    get_candidate_placement_coords_unsorted, get_world_tile_type, resolve_outer_neighbor,
};
use lablife_rules::hex::ALL_EDGES;
use lablife_rules::types::{BoardMap, CardDef, HexCoord, PlacedCard, PlaymatSpec, board_grid_slot};

fn oracle_coord_has_path_neighbor(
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
        let (nc, te) = resolve_outer_neighbor(coord, edge, playmat);
        if let Some(nbr) = board.get(&nc)
            && get_world_tile_type(nbr, cards, te).has_outer_portal()
        {
            return true;
        }
    }
    false
}

fn oracle_preserves(
    before: &BoardMap,
    after: &BoardMap,
    cards: &[CardDef],
    newly: &[HexCoord],
    playmat: Option<PlaymatSpec>,
) -> bool {
    if after.len() <= 1 {
        return true;
    }
    for &c in newly {
        if after.contains_key(&c) && !oracle_coord_has_path_neighbor(after, cards, c, playmat) {
            return false;
        }
    }
    let b_coords: Vec<HexCoord> = before.keys().copied().collect();
    let a_coords: Vec<HexCoord> = after.keys().copied().collect();
    let assign = |board: &BoardMap, coords: &[HexCoord]| -> (Vec<u8>, Vec<u8>) {
        let mut comp = vec![0u8; coords.len()];
        let mut deg = vec![0u8; coords.len()];
        let mut next = 1u8;
        let mut q = Vec::with_capacity(coords.len());
        for s in 0..coords.len() {
            if comp[s] != 0 {
                continue;
            }
            let cid = next;
            next = next.saturating_add(1);
            comp[s] = cid;
            q.clear();
            q.push(s);
            let mut qh = 0;
            while qh < q.len() {
                let u = q[qh];
                qh += 1;
                let uc = coords[u];
                let Some(p) = board.get(&uc) else { continue };
                for e in ALL_EDGES {
                    if !get_world_tile_type(p, cards, e).has_outer_portal() {
                        continue;
                    }
                    let (nc, te) = resolve_outer_neighbor(uc, e, playmat);
                    if let Some(n) = board.get(&nc)
                        && get_world_tile_type(n, cards, te).has_outer_portal()
                    {
                        deg[u] = deg[u].saturating_add(1);
                        if let Some(v) = coords.iter().position(|&x| x == nc)
                            && comp[v] == 0
                        {
                            comp[v] = cid;
                            q.push(v);
                        }
                    }
                }
            }
        }
        (comp, deg)
    };
    let (b_comp, b_deg) = assign(before, &b_coords);
    let (a_comp, a_deg) = assign(after, &a_coords);
    let mut map = [0u8; 129];
    for (bi, &c) in b_coords.iter().enumerate() {
        let Some(ai) = a_coords.iter().position(|&x| x == c) else {
            continue;
        };
        if b_deg[bi] > 0 && a_deg[ai] == 0 {
            return false;
        }
        let bc = usize::from(b_comp[bi]);
        let ac = a_comp[ai];
        if map[bc] == 0 {
            map[bc] = ac;
        } else if map[bc] != ac {
            return false;
        }
    }
    true
}

#[test]
fn before_connectivity_matches_clone_oracle_across_240_random_states() {
    let (cards, _) = default_canonical_deck("connectivity-parity", DeckGenerationConfig::default())
        .expect("deck");
    let mut rng = SplitMix64::new(0xC0DE_5010_7777_1234);
    let playmats = [
        None,
        Some(PlaymatSpec {
            radius: 3,
            rim_mode: PlaymatRimMode::Half9Loops,
        }),
        Some(PlaymatSpec {
            radius: 3,
            rim_mode: PlaymatRimMode::Full18Loops,
        }),
    ];

    let mut total_checks = 0usize;
    for case in 0..240usize {
        let playmat = playmats[case % playmats.len()];
        let radius = playmat.map(|p| p.radius);
        let mut board = BoardMap::new();
        let mut pool: Vec<u16> = (1..=120).collect();
        for i in (1..pool.len()).rev() {
            let j = rng.gen_range_usize(i + 1);
            pool.swap(i, j);
        }
        let target_n = 2 + rng.gen_range_usize(18);
        board.insert(
            HexCoord::ORIGIN,
            PlacedCard::new(pool[0], HexCoord::ORIGIN, 0),
        );
        let mut pi = 1usize;
        while board.len() < target_n && pi < 80 {
            let (cands, _) = get_candidate_placement_coords_unsorted(&board, &[], radius);
            if cands.is_empty() {
                break;
            }
            let c = cands[rng.gen_range_usize(cands.len())];
            let cid = pool[pi];
            pi += 1;
            let rot = if rng.gen_range_usize(4) == 0 {
                rng.gen_range_usize(6) as u8
            } else {
                find_connecting_rotation(&board, &cards, cid, c, playmat)
            };
            board.insert(c, PlacedCard::new(cid, c, rot));
        }
        // Occasionally erode 1-2 cards to create multi-island & pre-existing orphan topologies!
        if case % 3 == 0 && board.len() > 4 {
            let keys: Vec<HexCoord> = board.keys().copied().collect();
            let drop_c = keys[rng.gen_range_usize(keys.len())];
            board.remove(&drop_c);
        }

        let before = BeforeConnectivity::new(&board, &cards, playmat);
        let coords: Vec<HexCoord> = board.keys().copied().collect();
        let (frontier, _) = get_candidate_placement_coords_unsorted(&board, &[], radius);
        let hand_cid = pool[pi];

        // 1. Logic (rotation)
        for &c in coords.iter().take(6) {
            for rot in ALL_EDGES {
                let mut tmp = board.clone();
                if let Some(p) = tmp.get_mut(&c) {
                    p.rotation = rot;
                }
                let exp = oracle_preserves(&board, &tmp, &cards, &[c], playmat);
                let got = before.rotation_preserves(&board, &cards, c, rot);
                assert_eq!(got, exp, "Logic mismatch case={case} c={c:?} rot={rot}");
                total_checks += 1;
            }
        }

        // 2. Brawn (move card to empty frontier cell)
        for &from in coords.iter().take(4) {
            for &to in frontier.iter().take(4) {
                if board.contains_key(&to) {
                    continue;
                }
                let rot = rng.gen_range_usize(6) as u8;
                let mut tmp = board.clone();
                let mut mv = tmp.remove(&from).expect("from");
                mv.coord = to;
                mv.rotation = rot;
                tmp.insert(to, mv);
                let exp = oracle_preserves(&board, &tmp, &cards, &[to], playmat);
                let got = before.brawn_preserves(&board, &cards, from, to, rot);
                assert_eq!(
                    got, exp,
                    "Brawn mismatch case={case} from={from:?} to={to:?} rot={rot}"
                );
                total_checks += 1;
            }
        }

        // 3. Deviance (swap pairs)
        for i in 0..coords.len().min(5) {
            for j in (i + 1)..coords.len().min(5) {
                let ca = coords[i];
                let cb = coords[j];
                let ra = rng.gen_range_usize(6) as u8;
                let rb = rng.gen_range_usize(6) as u8;
                let mut tmp = board.clone();
                let mut pa = tmp.remove(&ca).expect("ca");
                let mut pb = tmp.remove(&cb).expect("cb");
                pa.coord = cb;
                pa.rotation = ra;
                pb.coord = ca;
                pb.rotation = rb;
                tmp.insert(cb, pa);
                tmp.insert(ca, pb);
                let exp = oracle_preserves(&board, &tmp, &cards, &[ca, cb], playmat);
                let got = before.deviance_preserves(&board, &cards, ca, cb, ra, rb);
                assert_eq!(
                    got, exp,
                    "Deviance mismatch case={case} ca={ca:?} cb={cb:?}"
                );
                total_checks += 1;
            }
        }

        // 4. Creativity / sky-island PlayCard
        for &t in coords.iter().take(5) {
            let rot = rng.gen_range_usize(6) as u8;
            let mut tmp = board.clone();
            tmp.insert(t, PlacedCard::new(hand_cid, t, rot));
            let exp = oracle_preserves(&board, &tmp, &cards, &[t], playmat);
            let got = before.creativity_preserves(&cards, hand_cid, t, rot);
            assert_eq!(
                got, exp,
                "Creativity mismatch case={case} t={t:?} rot={rot}"
            );
            total_checks += 1;
        }

        // 5. KnowHow (removal)
        for &c in &coords {
            let mut tmp = board.clone();
            tmp.remove(&c);
            let exp = oracle_preserves(&board, &tmp, &cards, &[], playmat);
            let got = before.removal_preserves(&cards, c);
            assert_eq!(got, exp, "KnowHow mismatch case={case} c={c:?}");
            total_checks += 1;
        }
    }
    assert!(
        total_checks > 10_000,
        "expected >10k parity checks, ran {total_checks}"
    );
}

fn find_rotation_with_mask(cards: &[CardDef], card_id: u16, required_edges: u8) -> Option<u8> {
    let base = card_outer_portal_mask(cards, card_id);
    ALL_EDGES
        .into_iter()
        .find(|&rot| (rotate_portal_mask(base, rot) & required_edges) == required_edges)
}

#[test]
fn before_connectivity_matches_oracle_on_drifted_out_of_grid_chains_and_loops() {
    let (cards, _) =
        default_canonical_deck("connectivity-out-of-grid", DeckGenerationConfig::default())
            .expect("deck");

    // Step along edge 0 repeatedly starting far outside the `[-12..=11]` fast grid.
    let e_fwd = 0u8;
    let (_, e_back) = resolve_outer_neighbor(HexCoord::new(20, 0), e_fwd, None);
    let req_line = (1u8 << e_fwd) | (1u8 << e_back);

    // 1. Build a 24-card linear chain strictly outside `[-12..=11]` (exceeds old `ov_vis[16]`).
    let mut chain_board = BoardMap::new();
    let mut chain_coords = Vec::new();
    let mut next_cid = 1u16;
    let mut cur = HexCoord::new(20, 0);
    while chain_coords.len() < 24 {
        let mut chosen = None;
        while next_cid <= 120 {
            let cid = next_cid;
            next_cid += 1;
            if let Some(rot) = find_rotation_with_mask(&cards, cid, req_line) {
                chosen = Some((cid, rot));
                break;
            }
        }
        let (cid, rot) = chosen.expect("enough 2-opposite-portal cards in canonical deck");
        assert!(
            board_grid_slot(cur).is_none(),
            "chain coord {cur:?} must lie strictly outside fast grid"
        );
        chain_board.insert(cur, PlacedCard::new(cid, cur, rot));
        chain_coords.push(cur);
        cur = resolve_outer_neighbor(cur, e_fwd, None).0;
    }

    let before_chain = BeforeConnectivity::new(&chain_board, &cards, None);
    let mut saw_legal_rot = false;
    let mut saw_illegal_rot = false;
    for &c in &chain_coords {
        for rot in ALL_EDGES {
            let mut tmp = chain_board.clone();
            if let Some(p) = tmp.get_mut(&c) {
                p.rotation = rot;
            }
            let exp = oracle_preserves(&chain_board, &tmp, &cards, &[c], None);
            let got = before_chain.rotation_preserves(&chain_board, &cards, c, rot);
            assert_eq!(got, exp, "drifted chain Logic mismatch c={c:?} rot={rot}");
            saw_legal_rot |= got;
            saw_illegal_rot |= !got;
        }
    }
    assert!(
        saw_legal_rot && saw_illegal_rot,
        "expected both legal and illegal rotations on 24-card drifted chain"
    );

    let mut legal_removals = 0usize;
    let mut illegal_removals = 0usize;
    for &c in &chain_coords {
        let mut tmp = chain_board.clone();
        tmp.remove(&c);
        let exp = oracle_preserves(&chain_board, &tmp, &cards, &[], None);
        let got = before_chain.removal_preserves(&cards, c);
        assert_eq!(got, exp, "drifted chain KnowHow mismatch c={c:?}");
        if got {
            legal_removals += 1;
        } else {
            illegal_removals += 1;
        }
    }
    assert_eq!(
        legal_removals, 2,
        "only the 2 chain endpoints can be removed"
    );
    assert_eq!(
        illegal_removals, 22,
        "all 22 interior cards must reject component-splitting removal"
    );

    // Exercise Brawn (leaf extension + illegal interior uproot) and Deviance (swaps) on chain.
    let ext_to = cur;
    assert!(board_grid_slot(ext_to).is_none());
    let mut saw_legal_brawn = false;
    let mut saw_illegal_brawn = false;
    for &from in &[chain_coords[0], chain_coords[12], chain_coords[23]] {
        let to = if from == chain_coords[23] {
            resolve_outer_neighbor(chain_coords[0], e_back, None).0
        } else {
            ext_to
        };
        assert!(board_grid_slot(to).is_none());
        for rot in ALL_EDGES {
            let mut tmp = chain_board.clone();
            let mut mv = tmp.remove(&from).expect("from");
            mv.coord = to;
            mv.rotation = rot;
            tmp.insert(to, mv);
            let exp = oracle_preserves(&chain_board, &tmp, &cards, &[to], None);
            let got = before_chain.brawn_preserves(&chain_board, &cards, from, to, rot);
            assert_eq!(
                got, exp,
                "drifted chain Brawn mismatch from={from:?} to={to:?} rot={rot}"
            );
            saw_legal_brawn |= got;
            saw_illegal_brawn |= !got;
        }
    }
    assert!(
        saw_legal_brawn && saw_illegal_brawn,
        "expected both legal and illegal Brawn moves on drifted chain"
    );

    let mut saw_legal_swap = false;
    let mut saw_illegal_swap = false;
    for &(ca, cb) in &[
        (chain_coords[0], chain_coords[12]),
        (chain_coords[10], chain_coords[18]),
        (chain_coords[11], chain_coords[12]),
    ] {
        for ra in [0u8, 1, 3] {
            for rb in [0u8, 2, 4] {
                let mut tmp = chain_board.clone();
                let mut pa = tmp.remove(&ca).expect("ca");
                let mut pb = tmp.remove(&cb).expect("cb");
                pa.coord = cb;
                pa.rotation = ra;
                pb.coord = ca;
                pb.rotation = rb;
                tmp.insert(cb, pa);
                tmp.insert(ca, pb);
                let exp = oracle_preserves(&chain_board, &tmp, &cards, &[ca, cb], None);
                let got = before_chain.deviance_preserves(&chain_board, &cards, ca, cb, ra, rb);
                assert_eq!(
                    got, exp,
                    "drifted chain Deviance mismatch ca={ca:?} cb={cb:?} ra={ra} rb={rb}"
                );
                saw_legal_swap |= got;
                saw_illegal_swap |= !got;
            }
        }
    }
    assert!(
        saw_legal_swap && saw_illegal_swap,
        "expected both legal and illegal Deviance swaps on drifted chain"
    );

    // 2. Build a 24-card closed out-of-grid ring (12x2 parallel rails bridged at both ends):
    //    removing ANY single card leaves a 23-card connected path strictly outside `[-12..=11]`,
    //    verifying BFS traverses > 16 out-of-grid tiles with zero false rejection!
    let mut ring_coords: Vec<HexCoord> = Vec::with_capacity(24);
    for q in 20..32 {
        ring_coords.push(HexCoord::new(q, 20));
    }
    for q in (20..32).rev() {
        ring_coords.push(HexCoord::new(q, 21));
    }
    assert!(ring_coords.iter().all(|&c| board_grid_slot(c).is_none()));

    let mut ring_board = BoardMap::new();
    let mut pool_cid = 1u16;
    for i in 0..ring_coords.len() {
        let c = ring_coords[i];
        let prev = ring_coords[(i + ring_coords.len() - 1) % ring_coords.len()];
        let next = ring_coords[(i + 1) % ring_coords.len()];
        let mut req = 0u8;
        for e in ALL_EDGES {
            let (nc, _) = resolve_outer_neighbor(c, e, None);
            if nc == prev || nc == next {
                req |= 1u8 << e;
            }
        }
        assert_eq!(req.count_ones(), 2, "ring vertex {i} must have 2 neighbors");
        let mut chosen = None;
        for offset in 0..120u16 {
            let cid = ((pool_cid - 1 + offset) % 120) + 1;
            if ring_board.values().any(|p| p.card_id == cid) {
                continue;
            }
            if let Some(rot) = find_rotation_with_mask(&cards, cid, req) {
                chosen = Some((cid, rot));
                pool_cid = (cid % 120) + 1;
                break;
            }
        }
        let (cid, rot) = chosen.expect("card matching ring turn edges");
        ring_board.insert(c, PlacedCard::new(cid, c, rot));
    }

    let before_ring = BeforeConnectivity::new(&ring_board, &cards, None);
    for &c in &ring_coords {
        let mut tmp = ring_board.clone();
        tmp.remove(&c);
        let exp = oracle_preserves(&ring_board, &tmp, &cards, &[], None);
        let got = before_ring.removal_preserves(&cards, c);
        assert!(
            exp,
            "removing {c:?} from a 24-card out-of-grid ring is legal"
        );
        assert_eq!(
            got, exp,
            "drifted 24-card ring removal falsely rejected at {c:?}"
        );
    }

    // Exercise Brawn bridging a cut in the drifted ring via a newly added out-of-grid overlay card!
    let bridge_from = ring_coords[0];
    let bridge_to = HexCoord::new(19, 20);
    assert!(board_grid_slot(bridge_to).is_none());
    for rot in ALL_EDGES {
        let mut tmp = ring_board.clone();
        let mut mv = tmp.remove(&bridge_from).expect("bridge_from");
        mv.coord = bridge_to;
        mv.rotation = rot;
        tmp.insert(bridge_to, mv);
        let exp = oracle_preserves(&ring_board, &tmp, &cards, &[bridge_to], None);
        let got = before_ring.brawn_preserves(&ring_board, &cards, bridge_from, bridge_to, rot);
        assert_eq!(got, exp, "drifted ring Brawn mismatch rot={rot}");
    }
}
