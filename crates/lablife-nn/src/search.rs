use std::collections::HashMap;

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

/// Bounded 128-bit keyed leaf-evaluation cache shared across MCTS engines.
#[derive(Clone, Debug)]
pub struct LeafCache<V> {
    map: HashMap<u128, V>,
    max_entries: usize,
    hits: u64,
    misses: u64,
}

impl<V> LeafCache<V> {
    pub fn new(max_entries: usize) -> Self {
        Self {
            map: HashMap::with_capacity(max_entries.min(4096)),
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
