use crate::deck::loops::{
    LoopDef, allowed_tile_loops, card_tile_value, pick_extra_loops_without_replacement,
    spin_tile_loop,
};
use crate::deck::types::{
    DeckCard, DeckGenerationConfig, DeckSpec, GeneratedDeck, RoleCandidate, canonical_pair,
};
use crate::id::{CardId, PowerId, SpecHash};
use crate::rng::{hash_seed, hash_seed_64, next_rng, shuffle_in_place};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use thiserror::Error;

/// Typed domain errors for deck pairing, role-pool coverage, and canonical card resolution.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DeckPairError {
    #[error("DeckSpec requires at least 2 distinct powers (got {count})")]
    TooFewPowers { count: usize },

    #[error("Duplicate power ID in DeckSpec: '{power_id}'")]
    DuplicatePower { power_id: String },

    #[error(
        "Deck with {num_powers} powers requires {total_cards} cards, exceeding CardId::MAX ({max_cards})"
    )]
    CardLimitExceeded {
        num_powers: usize,
        total_cards: usize,
        max_cards: CardId,
    },

    #[error("Missing role candidate for power pair ({first}, {second})")]
    MissingRoleCandidate { first: String, second: String },

    #[error("Deck card ids must be contiguous 1..=N; expected {expected}, got {found}")]
    NonContiguousCardId { expected: CardId, found: CardId },

    #[error("Unknown power ID '{power_id}' on card {card_id}")]
    UnknownPowerId { power_id: String, card_id: CardId },

    #[error("internal error: spin bag unexpectedly empty")]
    EmptySpinBag,
}

impl From<DeckPairError> for String {
    fn from(err: DeckPairError) -> Self {
        err.to_string()
    }
}

/// Collapse print line breaks (`\n`) and surrounding whitespace into a clean single-line UI display string.
pub fn normalize_role_display_name(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Deterministic typed `SpecHash` of a `DeckSpec` (powers + balance config + canonicalized role pool).
/// Excludes `seed` so `(seed, spec_hash)` uniquely identifies a deck configuration in caches.
pub fn compute_deck_spec_hash(spec: &DeckSpec) -> SpecHash {
    let mut sorted_powers = spec.powers.clone();
    sorted_powers.sort();

    let mut buf = String::new();
    buf.push_str("v1|powers:");
    for p in &sorted_powers {
        buf.push_str(p);
        buf.push(',');
    }
    let _ = write!(
        buf,
        "|cfg:{:.6},{},{:.6},{:.6}|roles:",
        spec.config.max_delta,
        spec.config.max_tries,
        spec.config.span_value,
        spec.config.exit_value
    );

    let mut roles_norm: Vec<(&str, &str, &str, &str, bool)> = spec
        .role_pool
        .iter()
        .map(|r| {
            let (a, b) = canonical_pair(&r.powers[0], &r.powers[1]);
            (a, b, r.id.as_str(), r.name.as_str(), r.canon)
        })
        .collect();
    roles_norm.sort_unstable();
    for (a, b, id, name, canon) in roles_norm {
        buf.push_str(a);
        buf.push('+');
        buf.push_str(b);
        buf.push(':');
        buf.push_str(id);
        buf.push('=');
        buf.push_str(name);
        buf.push(if canon { '1' } else { '0' });
        buf.push(';');
    }

    SpecHash::from_internal(format!("{:016x}", hash_seed_64(&buf)))
}

/// Deterministic content hash of a `DeckSpec` as a raw 16-hex `String`.
pub fn compute_spec_hash(spec: &DeckSpec) -> String {
    compute_deck_spec_hash(spec).into_inner()
}

/// Compute per-power total card values across an arbitrary deck of `DeckCard`s.
pub fn compute_power_value_totals(
    cards: &[DeckCard],
    cfg: &DeckGenerationConfig,
) -> BTreeMap<PowerId, f64> {
    let mut totals: BTreeMap<PowerId, f64> = BTreeMap::new();
    for c in cards {
        let v = card_tile_value(&c.tiles, cfg);
        *totals.entry(c.powers[0].clone()).or_insert(0.0) += v;
        *totals.entry(c.powers[1].clone()).or_insert(0.0) += v;
    }
    totals
}

/// Compute `max(powerValue) - min(powerValue)` across all powers present in `cards`.
pub fn compute_power_value_delta(cards: &[DeckCard], cfg: &DeckGenerationConfig) -> f64 {
    let totals = compute_power_value_totals(cards, cfg);
    if totals.is_empty() {
        return 0.0;
    }
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for v in totals.values() {
        if *v < min_v {
            min_v = *v;
        }
        if *v > max_v {
            max_v = *v;
        }
    }
    max_v - min_v
}

#[derive(Clone, Copy)]
struct PairSlot {
    idx: usize,
    p1: usize,
    p2: usize,
}

#[derive(Clone, Copy)]
struct PairedEntry {
    slot: PairSlot,
    loop_def: LoopDef,
}

fn try_balanced_pass(
    num_powers: usize,
    base_loops: &[LoopDef],
    slots: &[PairSlot],
    rng_state: &mut u32,
) -> (Vec<PairedEntry>, f64) {
    let total_cards = slots.len();
    let mut shuffled = base_loops.to_vec();
    shuffle_in_place(&mut shuffled, rng_state);

    let full_sets = total_cards / base_loops.len();
    let remainder = total_cards % base_loops.len();

    let mut pack_loops = Vec::with_capacity(total_cards);
    for l in &shuffled {
        for _ in 0..full_sets {
            pack_loops.push(*l);
        }
    }
    pack_loops.extend(pick_extra_loops_without_replacement(
        base_loops, remainder, rng_state,
    ));
    pack_loops.sort_by(|a, b| b.value.total_cmp(&a.value));

    let mut pairs: Vec<PairedEntry> = Vec::new();
    let mut power_loops: Vec<HashSet<usize>> = vec![HashSet::new(); num_powers];
    let mut power_value: Vec<f64> = vec![0.0; num_powers];

    for _attempt in 0..25 {
        if !pairs.is_empty() {
            break;
        }
        for s in &mut power_loops {
            s.clear();
        }
        power_value.fill(0.0);
        let mut unassigned = slots.to_vec();
        shuffle_in_place(&mut unassigned, rng_state);
        let mut cand = Vec::with_capacity(total_cards);
        let mut ok = true;

        for &lp in &pack_loops {
            let mut best_idx: Option<usize> = None;
            let mut best_val = f64::INFINITY;
            for (i, r) in unassigned.iter().enumerate() {
                if power_loops[r.p1].contains(&lp.id) || power_loops[r.p2].contains(&lp.id) {
                    continue;
                }
                let val = power_value[r.p1] + power_value[r.p2];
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
            power_loops[chosen.p1].insert(lp.id);
            power_loops[chosen.p2].insert(lp.id);
            power_value[chosen.p1] += lp.value;
            power_value[chosen.p2] += lp.value;
            cand.push(PairedEntry {
                slot: chosen,
                loop_def: lp,
            });
        }

        if ok {
            pairs = cand;
        }
    }

    if pairs.is_empty() {
        for s in &mut power_loops {
            s.clear();
        }
        power_value.fill(0.0);
        let mut unassigned = slots.to_vec();
        shuffle_in_place(&mut unassigned, rng_state);
        for &lp in &pack_loops {
            let mut best_idx = 0;
            let mut best_val = f64::INFINITY;
            for (i, r) in unassigned.iter().enumerate() {
                let val = power_value[r.p1] + power_value[r.p2];
                if val < best_val {
                    best_val = val;
                    best_idx = i;
                }
            }
            let chosen = unassigned.remove(best_idx);
            power_loops[chosen.p1].insert(lp.id);
            power_loops[chosen.p2].insert(lp.id);
            power_value[chosen.p1] += lp.value;
            power_value[chosen.p2] += lp.value;
            pairs.push(PairedEntry {
                slot: chosen,
                loop_def: lp,
            });
        }
    }

    // 2-opt shared-power swap refinement
    let mut cards_by_power: Vec<Vec<usize>> = vec![Vec::new(); num_powers];
    for (idx, entry) in pairs.iter().enumerate() {
        cards_by_power[entry.slot.p1].push(idx);
        cards_by_power[entry.slot.p2].push(idx);
    }

    let sorted_powers = |pv: &[f64]| -> Vec<usize> {
        let mut arr: Vec<usize> = (0..num_powers).collect();
        arr.sort_by(|&a, &b| pv[a].total_cmp(&pv[b]));
        arr
    };

    let mut sorted = sorted_powers(&power_value);
    let Some(&init_high) = sorted.last() else {
        return (pairs, 0.0);
    };
    let mut delta = power_value[init_high] - power_value[sorted[0]];
    let mut last_key = (usize::MAX, usize::MAX, -1.0f64);

    while delta > 0.0 {
        let low_p = sorted[0];
        let Some(&high_p) = sorted.last() else {
            break;
        };
        let key = (low_p, high_p, delta);
        if key == last_key {
            break;
        }
        last_key = key;

        let mut high_by_other: Vec<Option<usize>> = vec![None; num_powers];
        for &hc_idx in &cards_by_power[high_p] {
            let r = pairs[hc_idx].slot;
            let other = if r.p1 == high_p { r.p2 } else { r.p1 };
            high_by_other[other] = Some(hc_idx);
        }

        let mut swapped = false;
        for &lc_idx in &cards_by_power[low_p] {
            let r = pairs[lc_idx].slot;
            let other = if r.p1 == low_p { r.p2 } else { r.p1 };
            let Some(hc_idx) = high_by_other[other] else {
                continue;
            };
            let low_loop = pairs[lc_idx].loop_def;
            let high_loop = pairs[hc_idx].loop_def;

            if power_loops[low_p].contains(&high_loop.id)
                || power_loops[high_p].contains(&low_loop.id)
            {
                continue;
            }
            let gain = high_loop.value - low_loop.value;
            if gain <= 0.0 || gain >= delta {
                continue;
            }

            pairs[lc_idx].loop_def = high_loop;
            pairs[hc_idx].loop_def = low_loop;
            power_value[low_p] += gain;
            power_value[high_p] -= gain;
            power_loops[low_p].remove(&low_loop.id);
            power_loops[low_p].insert(high_loop.id);
            power_loops[high_p].remove(&high_loop.id);
            power_loops[high_p].insert(low_loop.id);
            swapped = true;
            break;
        }

        if !swapped {
            break;
        }
        sorted = sorted_powers(&power_value);
        let Some(&next_high) = sorted.last() else {
            break;
        };
        delta = power_value[next_high] - power_value[sorted[0]];
    }

    (pairs, delta)
}

/// Generates a value-balanced deck for an arbitrary set of `powers` and candidate `role_pool`
/// using two independent seeded PRNG streams (`"{seed}:roles"` and `"{seed}:loops"`).
pub fn generate_deck(spec: &DeckSpec) -> Result<GeneratedDeck, DeckPairError> {
    if spec.powers.len() < 2 {
        return Err(DeckPairError::TooFewPowers {
            count: spec.powers.len(),
        });
    }

    let mut powers: Vec<PowerId> = spec.powers.clone();
    powers.sort();
    for w in powers.windows(2) {
        if w[0] == w[1] {
            return Err(DeckPairError::DuplicatePower {
                power_id: w[0].clone(),
            });
        }
    }

    let num_powers = powers.len();
    let total_cards = num_powers * (num_powers - 1) / 2;
    if total_cards > CardId::MAX as usize {
        return Err(DeckPairError::CardLimitExceeded {
            num_powers,
            total_cards,
            max_cards: CardId::MAX,
        });
    }

    let mut pool_by_pair: HashMap<(String, String), Vec<&RoleCandidate>> = HashMap::new();
    for candidate in &spec.role_pool {
        let (a, b) = canonical_pair(&candidate.powers[0], &candidate.powers[1]);
        pool_by_pair
            .entry((a.to_string(), b.to_string()))
            .or_default()
            .push(candidate);
    }
    for list in pool_by_pair.values_mut() {
        list.sort_by(|a, b| a.id.cmp(&b.id).then_with(|| a.name.cmp(&b.name)));
    }

    let mut slots: Vec<PairSlot> = Vec::with_capacity(total_cards);
    let mut chosen_roles: Vec<(&RoleCandidate, u8)> = Vec::with_capacity(total_cards);
    let mut role_rng = hash_seed(&format!("{}:roles", spec.seed));

    for i in 0..num_powers {
        for j in (i + 1)..num_powers {
            let idx = slots.len();
            let key = (powers[i].clone(), powers[j].clone());
            let Some(candidates) = pool_by_pair.get(&key) else {
                return Err(DeckPairError::MissingRoleCandidate {
                    first: key.0,
                    second: key.1,
                });
            };
            let (ns, r1) = next_rng(role_rng);
            role_rng = ns;
            let pick = (r1 * (candidates.len() as f64)).floor() as usize;
            let chosen = candidates[pick.min(candidates.len() - 1)];

            let (ns2, r2) = next_rng(role_rng);
            role_rng = ns2;
            let role_spin = u8::from(r2 >= 0.5);

            slots.push(PairSlot { idx, p1: i, p2: j });
            chosen_roles.push((chosen, role_spin));
        }
    }

    let mut loop_rng = hash_seed(&format!("{}:loops", spec.seed));
    let base_loops: Vec<LoopDef> = allowed_tile_loops()
        .iter()
        .enumerate()
        .map(|(id, &tiles)| LoopDef {
            id,
            tiles,
            value: card_tile_value(&tiles, &spec.config),
        })
        .collect();

    let mut best = try_balanced_pass(num_powers, &base_loops, &slots, &mut loop_rng);
    for _ in 0..spec.config.max_tries {
        if best.1 <= spec.config.max_delta {
            break;
        }
        let next = try_balanced_pass(num_powers, &base_loops, &slots, &mut loop_rng);
        if next.1 < best.1 {
            best = next;
        }
    }

    let mut ordered = best.0;
    ordered.sort_by_key(|e| e.slot.idx);

    let mut spin_bag: Vec<usize> = Vec::new();
    let mut cards = Vec::with_capacity(total_cards);
    for entry in ordered {
        if spin_bag.is_empty() {
            spin_bag = vec![0, 1, 2, 3, 4, 5];
            shuffle_in_place(&mut spin_bag, &mut loop_rng);
        }
        let Some(spin) = spin_bag.pop() else {
            return Err(DeckPairError::EmptySpinBag);
        };
        let (role_cand, role_spin) = chosen_roles[entry.slot.idx];
        let spun_tiles = spin_tile_loop(entry.loop_def.tiles, spin);

        cards.push(DeckCard {
            id: (entry.slot.idx + 1) as CardId,
            powers: [powers[entry.slot.p1].clone(), powers[entry.slot.p2].clone()],
            role_id: role_cand.id.clone(),
            role_name: normalize_role_display_name(&role_cand.name),
            role_print_name: role_cand.name.clone(),
            tiles: spun_tiles,
            role_spin,
            value: entry.loop_def.value,
        });
    }

    let delta = compute_power_value_delta(&cards, &spec.config);
    let spec_hash = compute_spec_hash(spec);

    Ok(GeneratedDeck {
        seed: spec.seed.clone(),
        spec_hash,
        powers,
        config: spec.config,
        cards,
        power_value_delta: delta,
    })
}
