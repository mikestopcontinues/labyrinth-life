/// Exact FNV-1a 32-bit hash matching TS `hashSeed` (UTF-16 code units for exact cross-language parity).
#[inline]
pub fn hash_seed(seed: &str) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for b in seed.encode_utf16() {
        h ^= b as u32;
        h = h.wrapping_mul(16_777_619);
    }
    h
}

/// Deterministic FNV-1a 64-bit hash over UTF-8 bytes for content/spec hashing.
#[inline]
pub fn hash_seed_64(input: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in input.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Exact mulberry32 PRNG step matching TS `nextRng`.
#[inline]
pub fn next_rng(state: u32) -> (u32, f64) {
    let next = state.wrapping_add(0x6d2b_79f5);
    let mut t = (next ^ (next >> 15)).wrapping_mul(1 | next);
    t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(0x3d | t)) ^ t;
    let value = ((t ^ (t >> 14)) as f64) / 4_294_967_296.0;
    (next, value)
}

pub fn shuffle_with_rng<T: Clone>(items: &[T], mut rng_state: u32) -> (Vec<T>, u32) {
    let mut copy = items.to_vec();
    shuffle_in_place(&mut copy, &mut rng_state);
    (copy, rng_state)
}

pub fn shuffle_in_place<T>(arr: &mut [T], rng_state: &mut u32) {
    for i in (1..arr.len()).rev() {
        let (next_state, r) = next_rng(*rng_state);
        *rng_state = next_state;
        let j = (r * ((i + 1) as f64)).floor() as usize;
        arr.swap(i, j);
    }
}
