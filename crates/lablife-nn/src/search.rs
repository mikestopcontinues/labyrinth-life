use core::hash::{BuildHasherDefault, Hasher};
use std::collections::HashMap;

/// Zero-overhead identity hasher for pre-hashed 128-bit `u128` keys (eliminates SipHash-1-3
/// overhead on every hot MCTS transposition lookup).
#[derive(Default)]
struct PrehashedU128Hasher(u64);

impl Hasher for PrehashedU128Hasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        if bytes.len() >= 8 {
            self.0 = u64::from_ne_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]);
        }
    }

    #[inline]
    fn write_u128(&mut self, i: u128) {
        self.0 = i as u64;
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        if self.0 == 0 {
            self.0 = i;
        }
    }
}

/// Transforms a uniform random variate `u` (clamped safely away from `0` and `1`)
/// into a standard `Gumbel(0, 1)` sample `-ln(-ln(u))`.
#[inline]
pub fn sample_gumbel_from_unit(u: f32) -> f32 {
    let clamped = u.clamp(1e-7, 1.0 - 1e-7);
    -(-clamped.ln()).ln()
}

/// Calibrated Danihelka Gumbel-MuZero Q-value transform `(c_visit + max_visit) * c_scale * delta_q`.
#[inline]
pub fn gumbel_sigma_scaled(delta_q: f32, max_visit: f32, c_visit: f32, c_scale: f32) -> f32 {
    (c_visit + max_visit) * c_scale * delta_q
}

/// Bounded 128-bit keyed leaf-evaluation cache shared across MP and Solo MCTS engines.
/// Uses an identity hasher for pre-hashed 128-bit keys to avoid per-lookup `SipHash` overhead.
#[derive(Clone, Debug)]
pub struct LeafCache<V> {
    map: HashMap<u128, V, BuildHasherDefault<PrehashedU128Hasher>>,
    max_entries: usize,
    hits: u64,
    misses: u64,
}

impl<V> LeafCache<V> {
    pub fn new(max_entries: usize) -> Self {
        Self {
            map: HashMap::with_capacity_and_hasher(
                max_entries.min(4096),
                BuildHasherDefault::default(),
            ),
            max_entries: max_entries.max(1),
            hits: 0,
            misses: 0,
        }
    }

    #[inline]
    pub fn get(&mut self, key: u128) -> Option<&V> {
        if let Some(v) = self.map.get(&key) {
            self.hits += 1;
            Some(v)
        } else {
            self.misses += 1;
            None
        }
    }

    #[inline]
    pub fn insert(&mut self, key: u128, value: V) {
        if self.map.len() >= self.max_entries {
            self.map.clear();
        }
        self.map.insert(key, value);
    }

    #[inline]
    pub fn clear(&mut self) {
        self.map.clear();
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    #[inline]
    pub const fn hits(&self) -> u64 {
        self.hits
    }

    #[inline]
    pub const fn misses(&self) -> u64 {
        self.misses
    }
}
