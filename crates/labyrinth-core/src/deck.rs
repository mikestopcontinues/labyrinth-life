use crate::types::{CardDef, CardId, Power, TileLoop, TileType};
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, Copy)]
pub struct DeckGenerationConfig {
    pub max_delta: f64,
    pub max_tries: usize,
    pub span_value: f64,
    pub exit_value: f64,
}

impl Default for DeckGenerationConfig {
    fn default() -> Self {
        Self {
            max_delta: 1.0,
            max_tries: 10,
            span_value: 1.0,
            exit_value: 1.5,
        }
    }
}

/// Exact FNV-1a 32-bit hash matching TS `hashSeed`.
#[inline]
pub fn hash_seed(seed: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for b in seed.encode_utf16() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    h
}

/// Exact mulberry32 PRNG step matching TS `nextRng`.
#[inline]
pub fn next_rng(state: u32) -> (u32, f64) {
    let next = state.wrapping_add(0x6d2b79f5);
    let mut t = (next ^ (next >> 15)).wrapping_mul(1 | next);
    t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
    let value = ((t ^ (t >> 14)) as f64) / 4294967296.0;
    (next, value)
}

pub fn shuffle_with_rng<T: Clone>(items: &[T], mut rng_state: u32) -> (Vec<T>, u32) {
    let mut copy = items.to_vec();
    for i in (1..copy.len()).rev() {
        let (next_state, r) = next_rng(rng_state);
        rng_state = next_state;
        let j = (r * ((i + 1) as f64)).floor() as usize;
        copy.swap(i, j);
    }
    (copy, rng_state)
}

fn shuffle_in_place<T>(arr: &mut [T], rng_state: &mut u32) {
    for i in (1..arr.len()).rev() {
        let (next_state, r) = next_rng(*rng_state);
        *rng_state = next_state;
        let j = (r * ((i + 1) as f64)).floor() as usize;
        arr.swap(i, j);
    }
}

fn valid_next_tiles(t: TileType) -> &'static [TileType] {
    match t {
        TileType::Wall | TileType::West => &[TileType::Wall, TileType::East],
        TileType::Loop | TileType::East | TileType::Fork => {
            &[TileType::Loop, TileType::West, TileType::Fork]
        }
    }
}

fn tile_freq_val(t: TileType) -> u32 {
    match t {
        TileType::Wall => 1,
        TileType::Loop => 10,
        TileType::Fork => 100,
        TileType::East => 1000,
        TileType::West => 10000,
    }
}

fn loop_freq(l: &TileLoop) -> u32 {
    l.iter().map(|&t| tile_freq_val(t)).sum()
}

fn loop_rotation_equal(a: &TileLoop, b: &TileLoop) -> bool {
    for shift in 0..6 {
        let mut ok = true;
        for i in 0..6 {
            if a[(i + shift) % 6] != b[i] {
                ok = false;
                break;
            }
        }
        if ok {
            return true;
        }
    }
    false
}

/// Exact 58 canonical allowed tile loops matching TS `generateAllowedTileLoops`.
pub fn allowed_tile_loops() -> &'static [TileLoop] {
    static LOOPS: OnceLock<Vec<TileLoop>> = OnceLock::new();
    LOOPS.get_or_init(|| {
        let mut stack: Vec<Vec<TileType>> = vec![
            vec![TileType::Wall],
            vec![TileType::Loop],
            vec![TileType::East],
            vec![TileType::West],
            vec![TileType::Fork],
        ];
        let mut by_freq: BTreeMap<u32, Vec<TileLoop>> = BTreeMap::new();

        while let Some(cur_loop) = stack.pop() {
            if cur_loop.len() < 6 {
                let curr = *cur_loop.last().unwrap();
                let first = cur_loop[0];
                for &next in valid_next_tiles(curr) {
                    if cur_loop.len() == 5 && !valid_next_tiles(next).contains(&first) {
                        continue;
                    }
                    let mut next_vec = cur_loop.clone();
                    next_vec.push(next);
                    stack.push(next_vec);
                }
                continue;
            }

            let full: TileLoop = [
                cur_loop[0],
                cur_loop[1],
                cur_loop[2],
                cur_loop[3],
                cur_loop[4],
                cur_loop[5],
            ];
            if full.iter().all(|&t| t == TileType::Wall)
                || full.iter().all(|&t| t == TileType::Loop)
            {
                continue;
            }
            let freq = loop_freq(&full);
            let bucket = by_freq.entry(freq).or_default();
            if !bucket.iter().any(|existing| loop_rotation_equal(existing, &full)) {
                bucket.push(full);
            }
        }

        by_freq.into_values().flatten().collect()
    })
}

pub const CANONICAL_ROLE_PAIRS: [(Power, Power); 120] = [
    (Power::Brawn, Power::Command),
    (Power::Brawn, Power::Philosophy),
    (Power::Creativity, Power::Philosophy),
    (Power::Curiosity, Power::Faith),
    (Power::Curiosity, Power::KnowHow),
    (Power::Faith, Power::Luck),
    (Power::Brawn, Power::KnowHow),
    (Power::Command, Power::Deviance),
    (Power::Curiosity, Power::Wit),
    (Power::Greed, Power::KnowHow),
    (Power::Greed, Power::Lust),
    (Power::KnowHow, Power::Wit),
    (Power::Charm, Power::Creativity),
    (Power::Deviance, Power::Stealth),
    (Power::Greed, Power::Philosophy),
    (Power::Gusto, Power::KnowHow),
    (Power::KnowHow, Power::Stealth),
    (Power::Lust, Power::Philosophy),
    (Power::Command, Power::KnowHow),
    (Power::Curiosity, Power::Deviance),
    (Power::Faith, Power::Philosophy),
    (Power::Greed, Power::Wit),
    (Power::Logic, Power::Stealth),
    (Power::Lust, Power::Wit),
    (Power::Brawn, Power::Lust),
    (Power::Brawn, Power::Stealth),
    (Power::Charm, Power::Deviance),
    (Power::Creativity, Power::KnowHow),
    (Power::Creativity, Power::Lust),
    (Power::Faith, Power::Lust),
    (Power::Command, Power::Philosophy),
    (Power::Creativity, Power::Curiosity),
    (Power::Creativity, Power::Luck),
    (Power::Creativity, Power::Wit),
    (Power::Deviance, Power::Lust),
    (Power::KnowHow, Power::Luck),
    (Power::Charm, Power::Curiosity),
    (Power::Charm, Power::Greed),
    (Power::Command, Power::Creativity),
    (Power::Creativity, Power::Logic),
    (Power::Curiosity, Power::Logic),
    (Power::Faith, Power::Stealth),
    (Power::Brawn, Power::Luck),
    (Power::Charm, Power::Command),
    (Power::Creativity, Power::Faith),
    (Power::Curiosity, Power::Stealth),
    (Power::Gusto, Power::Wit),
    (Power::Logic, Power::Philosophy),
    (Power::Brawn, Power::Charm),
    (Power::Charm, Power::Luck),
    (Power::Creativity, Power::Stealth),
    (Power::Deviance, Power::KnowHow),
    (Power::Logic, Power::Wit),
    (Power::Luck, Power::Stealth),
    (Power::Command, Power::Greed),
    (Power::Command, Power::Wit),
    (Power::Curiosity, Power::Greed),
    (Power::Curiosity, Power::Luck),
    (Power::Curiosity, Power::Philosophy),
    (Power::Faith, Power::Logic),
    (Power::Brawn, Power::Greed),
    (Power::Charm, Power::Gusto),
    (Power::Charm, Power::Stealth),
    (Power::Command, Power::Lust),
    (Power::Curiosity, Power::Gusto),
    (Power::Luck, Power::Philosophy),
    (Power::Charm, Power::Wit),
    (Power::Deviance, Power::Wit),
    (Power::Faith, Power::Greed),
    (Power::Greed, Power::Gusto),
    (Power::Greed, Power::Luck),
    (Power::KnowHow, Power::Lust),
    (Power::Brawn, Power::Logic),
    (Power::Deviance, Power::Greed),
    (Power::Greed, Power::Logic),
    (Power::KnowHow, Power::Logic),
    (Power::Logic, Power::Luck),
    (Power::Logic, Power::Lust),
    (Power::Deviance, Power::Gusto),
    (Power::Deviance, Power::Philosophy),
    (Power::Faith, Power::KnowHow),
    (Power::Gusto, Power::Lust),
    (Power::Philosophy, Power::Stealth),
    (Power::Philosophy, Power::Wit),
    (Power::Brawn, Power::Wit),
    (Power::Charm, Power::Logic),
    (Power::Charm, Power::Lust),
    (Power::Command, Power::Gusto),
    (Power::Deviance, Power::Luck),
    (Power::Greed, Power::Stealth),
    (Power::Brawn, Power::Creativity),
    (Power::Command, Power::Luck),
    (Power::Command, Power::Stealth),
    (Power::Creativity, Power::Greed),
    (Power::Gusto, Power::Philosophy),
    (Power::Lust, Power::Stealth),
    (Power::Brawn, Power::Curiosity),
    (Power::Brawn, Power::Faith),
    (Power::Faith, Power::Wit),
    (Power::Gusto, Power::Stealth),
    (Power::Luck, Power::Lust),
    (Power::Stealth, Power::Wit),
    (Power::Brawn, Power::Deviance),
    (Power::Charm, Power::Faith),
    (Power::Command, Power::Logic),
    (Power::Faith, Power::Gusto),
    (Power::Gusto, Power::Luck),
    (Power::Luck, Power::Wit),
    (Power::Command, Power::Faith),
    (Power::Creativity, Power::Deviance),
    (Power::Creativity, Power::Gusto),
    (Power::Curiosity, Power::Lust),
    (Power::Gusto, Power::Logic),
    (Power::KnowHow, Power::Philosophy),
    (Power::Brawn, Power::Gusto),
    (Power::Charm, Power::KnowHow),
    (Power::Charm, Power::Philosophy),
    (Power::Command, Power::Curiosity),
    (Power::Deviance, Power::Faith),
    (Power::Deviance, Power::Logic),
];

fn tile_value(t: TileType, cfg: &DeckGenerationConfig) -> f64 {
    match t {
        TileType::Wall => 0.0,
        TileType::Loop => 2.0 * cfg.span_value,
        TileType::East | TileType::West => cfg.exit_value + cfg.span_value,
        TileType::Fork => cfg.exit_value + 2.0 * cfg.span_value,
    }
}

pub fn tile_loop_value(loop_tiles: &TileLoop, cfg: &DeckGenerationConfig) -> f64 {
    loop_tiles.iter().map(|&t| tile_value(t, cfg)).sum()
}

pub fn compute_power_value_totals(cards: &[CardDef], cfg: &DeckGenerationConfig) -> [f64; 16] {
    let mut totals = [0.0f64; 16];
    for c in cards {
        let v = tile_loop_value(&c.tiles, cfg);
        totals[c.powers[0].index()] += v;
        totals[c.powers[1].index()] += v;
    }
    totals
}

pub fn compute_power_value_delta(cards: &[CardDef], cfg: &DeckGenerationConfig) -> f64 {
    let totals = compute_power_value_totals(cards, cfg);
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for v in totals {
        if v < min_v {
            min_v = v;
        }
        if v > max_v {
            max_v = v;
        }
    }
    max_v - min_v
}

#[derive(Clone, Copy)]
struct IndexedLoop {
    id: usize,
    tiles: TileLoop,
    value: f64,
}

#[derive(Clone, Copy)]
struct RoleEntry {
    idx: usize,
    power1: Power,
    power2: Power,
}

#[derive(Clone, Copy)]
struct PairedEntry {
    role: RoleEntry,
    loop_def: IndexedLoop,
}

fn pick_extra_loops_gaussian(
    loops: &[IndexedLoop],
    count: usize,
    rng_state: &mut u32,
) -> Vec<IndexedLoop> {
    let n = loops.len() as f64;
    let mu: f64 = loops.iter().map(|l| l.value).sum::<f64>() / n;
    let var: f64 = loops.iter().map(|l| (l.value - mu).powi(2)).sum::<f64>() / n;
    let sigma = var.max(1e-9).sqrt();
    let inv_norm = 1.0 / (sigma * (2.0 * std::f64::consts::PI).sqrt());

    let mut remaining: Vec<(IndexedLoop, f64)> = loops
        .iter()
        .map(|&l| {
            let z = (l.value - mu) / sigma;
            let w = (-0.5 * z * z).exp() * inv_norm;
            (l, w)
        })
        .collect();

    let mut picked = Vec::with_capacity(count);
    while picked.len() < count && !remaining.is_empty() {
        let total: f64 = remaining.iter().map(|(_, w)| *w).sum();
        let (ns, r) = next_rng(*rng_state);
        *rng_state = ns;
        let mut target = r * total;
        let mut chosen_idx = remaining.len() - 1;
        for (i, &(_, w)) in remaining.iter().enumerate() {
            target -= w;
            if target <= 0.0 {
                chosen_idx = i;
                break;
            }
        }
        picked.push(remaining.remove(chosen_idx).0);
    }
    picked
}

fn try_balanced_pass(
    base_loops: &[IndexedLoop],
    roles: &[RoleEntry],
    rng_state: &mut u32,
) -> (Vec<PairedEntry>, f64) {
    let mut shuffled = base_loops.to_vec();
    shuffle_in_place(&mut shuffled, rng_state);

    let mut pack_loops = Vec::with_capacity(120);
    for l in shuffled {
        pack_loops.push(l);
        pack_loops.push(l);
    }
    pack_loops.extend(pick_extra_loops_gaussian(base_loops, 4, rng_state));
    pack_loops.sort_by(|a, b| b.value.total_cmp(&a.value));

    let mut pairs: Vec<PairedEntry> = Vec::new();
    let mut power_loops: [HashSet<usize>; 16] = std::array::from_fn(|_| HashSet::new());
    let mut power_value: [f64; 16] = [0.0; 16];

    for _attempt in 0..25 {
        if !pairs.is_empty() {
            break;
        }
        for s in &mut power_loops {
            s.clear();
        }
        power_value = [0.0; 16];
        let mut unassigned = roles.to_vec();
        shuffle_in_place(&mut unassigned, rng_state);
        let mut cand = Vec::with_capacity(120);
        let mut ok = true;

        for &lp in &pack_loops {
            let mut best_idx: Option<usize> = None;
            let mut best_val = f64::INFINITY;
            for (i, r) in unassigned.iter().enumerate() {
                let p1 = r.power1.index();
                let p2 = r.power2.index();
                if power_loops[p1].contains(&lp.id) || power_loops[p2].contains(&lp.id) {
                    continue;
                }
                let val = power_value[p1] + power_value[p2];
                if val < best_val {
                    best_val = val;
                    best_idx = Some(i);
                }
            }
            let Some(idx) = best_idx else {
                ok = false;
                break;
            };
            let chosen = unassigned.remove(idx);
            let p1 = chosen.power1.index();
            let p2 = chosen.power2.index();
            power_loops[p1].insert(lp.id);
            power_loops[p2].insert(lp.id);
            power_value[p1] += lp.value;
            power_value[p2] += lp.value;
            cand.push(PairedEntry { role: chosen, loop_def: lp });
        }

        if ok {
            pairs = cand;
        }
    }

    if pairs.is_empty() {
        for s in &mut power_loops {
            s.clear();
        }
        power_value = [0.0; 16];
        let mut unassigned = roles.to_vec();
        shuffle_in_place(&mut unassigned, rng_state);
        for &lp in &pack_loops {
            let mut best_idx = 0;
            let mut best_val = f64::INFINITY;
            for (i, r) in unassigned.iter().enumerate() {
                let val = power_value[r.power1.index()] + power_value[r.power2.index()];
                if val < best_val {
                    best_val = val;
                    best_idx = i;
                }
            }
            let chosen = unassigned.remove(best_idx);
            let p1 = chosen.power1.index();
            let p2 = chosen.power2.index();
            power_loops[p1].insert(lp.id);
            power_loops[p2].insert(lp.id);
            power_value[p1] += lp.value;
            power_value[p2] += lp.value;
            pairs.push(PairedEntry { role: chosen, loop_def: lp });
        }
    }

    // 2-opt shared-power swaps matching TS `tryBalancedPass`
    let mut cards_by_power: [Vec<usize>; 16] = std::array::from_fn(|_| Vec::new());
    for (idx, entry) in pairs.iter().enumerate() {
        cards_by_power[entry.role.power1.index()].push(idx);
        cards_by_power[entry.role.power2.index()].push(idx);
    }

    let sorted_powers = |pv: &[f64; 16]| -> [Power; 16] {
        let mut arr = Power::ALL;
        arr.sort_by(|a, b| pv[a.index()].total_cmp(&pv[b.index()]));
        arr
    };

    let mut sorted = sorted_powers(&power_value);
    let mut delta = power_value[sorted[15].index()] - power_value[sorted[0].index()];
    let mut last_key = (255u8, 255u8, -1.0f64);

    while delta > 0.0 {
        let low_p = sorted[0];
        let high_p = sorted[15];
        let key = (low_p as u8, high_p as u8, delta);
        if key == last_key {
            break;
        }
        last_key = key;

        let mut high_by_other: [Option<usize>; 16] = [None; 16];
        for &hc_idx in &cards_by_power[high_p.index()] {
            let r = pairs[hc_idx].role;
            let other = if r.power1 == high_p { r.power2 } else { r.power1 };
            high_by_other[other.index()] = Some(hc_idx);
        }

        let mut swapped = false;
        for &lc_idx in &cards_by_power[low_p.index()] {
            let r = pairs[lc_idx].role;
            let other = if r.power1 == low_p { r.power2 } else { r.power1 };
            let Some(hc_idx) = high_by_other[other.index()] else {
                continue;
            };
            let low_loop = pairs[lc_idx].loop_def;
            let high_loop = pairs[hc_idx].loop_def;

            if power_loops[low_p.index()].contains(&high_loop.id)
                || power_loops[high_p.index()].contains(&low_loop.id)
            {
                continue;
            }
            let gain = high_loop.value - low_loop.value;
            if gain <= 0.0 || gain >= delta {
                continue;
            }

            pairs[lc_idx].loop_def = high_loop;
            pairs[hc_idx].loop_def = low_loop;
            power_value[low_p.index()] += gain;
            power_value[high_p.index()] -= gain;
            power_loops[low_p.index()].remove(&low_loop.id);
            power_loops[low_p.index()].insert(high_loop.id);
            power_loops[high_p.index()].remove(&high_loop.id);
            power_loops[high_p.index()].insert(low_loop.id);
            swapped = true;
            break;
        }

        if !swapped {
            break;
        }
        sorted = sorted_powers(&power_value);
        delta = power_value[sorted[15].index()] - power_value[sorted[0].index()];
    }

    (pairs, delta)
}

fn spin_tile_loop(tiles: TileLoop, spin: usize) -> TileLoop {
    [
        tiles[spin % 6],
        tiles[(1 + spin) % 6],
        tiles[(2 + spin) % 6],
        tiles[(3 + spin) % 6],
        tiles[(4 + spin) % 6],
        tiles[(5 + spin) % 6],
    ]
}

/// Generates a full value-balanced 120-card canonical Labyrinth Life deck (`maxDelta <= 1`,
/// `(power, loop)` unique) with exact bit-for-bit parity with TS `buildBalancedCanonicalDeck`.
pub fn generate_canonical_deck(seed: &str, config: DeckGenerationConfig) -> (Arc<[CardDef; 120]>, f64) {
    let mut rng_state = hash_seed(&format!("deck:{seed}"));
    let base_loops: Vec<IndexedLoop> = allowed_tile_loops()
        .iter()
        .enumerate()
        .map(|(id, &tiles)| IndexedLoop {
            id,
            tiles,
            value: tile_loop_value(&tiles, &config),
        })
        .collect();

    let roles: Vec<RoleEntry> = CANONICAL_ROLE_PAIRS
        .iter()
        .enumerate()
        .map(|(idx, &(power1, power2))| RoleEntry { idx, power1, power2 })
        .collect();

    let mut best = try_balanced_pass(&base_loops, &roles, &mut rng_state);
    for _ in 0..config.max_tries {
        if best.1 <= config.max_delta {
            break;
        }
        let next = try_balanced_pass(&base_loops, &roles, &mut rng_state);
        if next.1 < best.1 {
            best = next;
        }
    }

    let mut ordered = best.0;
    ordered.sort_by_key(|e| e.role.idx);

    let mut spin_bag: Vec<usize> = Vec::new();
    let mut cards_vec = Vec::with_capacity(120);
    for entry in ordered {
        if spin_bag.is_empty() {
            spin_bag = vec![0, 1, 2, 3, 4, 5];
            shuffle_in_place(&mut spin_bag, &mut rng_state);
        }
        let spin = spin_bag.pop().unwrap();
        cards_vec.push(CardDef {
            id: (entry.role.idx + 1) as CardId,
            powers: [entry.role.power1, entry.role.power2],
            tiles: spin_tile_loop(entry.loop_def.tiles, spin),
        });
    }

    let arr: [CardDef; 120] = cards_vec.try_into().expect("exactly 120 cards");
    (Arc::new(arr), best.1)
}
