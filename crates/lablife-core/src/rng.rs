use serde::{Deserialize, Serialize};

pub const FNV1A_64_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
pub const FNV1A_64_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Exact FNV-1a 32-bit hash matching TS `hashSeed` (UTF-16 code units for cross-language parity).
#[inline]
pub fn hash_seed(seed: &str) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for b in seed.encode_utf16() {
        h ^= b as u32;
        h = h.wrapping_mul(16_777_619);
    }
    h
}

/// Deterministic FNV-1a 32-bit hash over UTF-8 bytes.
#[inline]
pub fn fnv1a_32(input: &str) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for &b in input.as_bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(16_777_619);
    }
    h
}

/// Deterministic FNV-1a 64-bit hash over arbitrary bytes.
#[inline]
pub const fn fnv1a_64_bytes(bytes: &[u8]) -> u64 {
    let mut h = FNV1A_64_OFFSET;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(FNV1A_64_PRIME);
        i += 1;
    }
    h
}

/// Deterministic FNV-1a 64-bit hash over UTF-8 string for content/spec/config hashing.
#[inline]
pub const fn hash_seed_64(input: &str) -> u64 {
    fnv1a_64_bytes(input.as_bytes())
}

/// Incremental 64-bit FNV-1a word mix step for structural state hashing.
#[inline]
pub const fn fnv1a_64_mix(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(FNV1A_64_PRIME)
}

/// Exact Mulberry32 PRNG step matching TS `nextRng`.
#[inline]
pub fn next_rng(state: u32) -> (u32, f64) {
    let next = state.wrapping_add(0x6d2b_79f5);
    let mut t = (next ^ (next >> 15)).wrapping_mul(1 | next);
    t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(0x3d | t)) ^ t;
    let value = f64::from(t ^ (t >> 14)) / 4_294_967_296.0;
    (next, value)
}

/// Stateful Mulberry32 PRNG (`wasm32`-safe, zero external RNG dependency).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mulberry32 {
    state: u32,
}

impl Mulberry32 {
    #[inline]
    pub const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    #[inline]
    pub const fn state(&self) -> u32 {
        self.state
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = (self.state ^ (self.state >> 15)).wrapping_mul(1 | self.state);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(0x3d | t)) ^ t;
        t ^ (t >> 14)
    }

    #[inline]
    pub fn next_f64(&mut self) -> f64 {
        f64::from(self.next_u32()) / 4_294_967_296.0
    }

    #[inline]
    pub fn gen_range_usize(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        ((self.next_f64() * (upper as f64)).floor() as usize).min(upper - 1)
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        shuffle_in_place(slice, &mut self.state);
    }
}

/// Pure-Rust `wasm32`-safe `SplitMix64` PRNG (zero `rand`/`getrandom` dependency).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    #[inline]
    pub const fn state(&self) -> u64 {
        self.state
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    #[inline]
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }

    #[inline]
    pub fn gen_range_usize(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        (self.next_u64() as usize) % upper
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = self.gen_range_usize(i + 1);
            slice.swap(i, j);
        }
    }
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
