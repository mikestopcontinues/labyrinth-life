use super::BeforeConnectivity;
use crate::board::find_connecting_rotation;
use crate::types::SplitMix64;
use lablife_core::{DeckGenerationConfig, PlaymatRimMode, default_canonical_deck};
use lablife_rules::graph::{
    get_candidate_placement_coords_unsorted, get_world_tile_type, resolve_outer_neighbor,
};
use lablife_rules::hex::ALL_EDGES;
use lablife_rules::types::{BoardMap, CardDef, HexCoord, PlacedCard, PlaymatSpec};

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
    let (cards, _) =
        default_canonical_deck("connectivity-parity", DeckGenerationConfig::default())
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
        board.insert(HexCoord::ORIGIN, PlacedCard::new(pool[0], HexCoord::ORIGIN, 0));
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
                assert_eq!(got, exp, "Deviance mismatch case={case} ca={ca:?} cb={cb:?}");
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
            assert_eq!(got, exp, "Creativity mismatch case={case} t={t:?} rot={rot}");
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
