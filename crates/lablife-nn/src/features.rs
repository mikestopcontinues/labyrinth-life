/// Named contiguous slice inside a neural encoder vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatureGroup {
    pub name: &'static str,
    pub len: usize,
}

/// Declarative neural feature schema that derives both total dimension and a deterministic
/// 64-bit FNV-1a `schema_hash()` at compile time (`const fn`), eliminating manual slot drift.
#[derive(Clone, Copy, Debug)]
pub struct FeatureSchema {
    pub version: u32,
    pub groups: &'static [FeatureGroup],
}

impl FeatureSchema {
    pub const fn new(version: u32, groups: &'static [FeatureGroup]) -> Self {
        Self { version, groups }
    }

    /// Total number of `f32` features across all groups.
    pub const fn total_dim(&self) -> usize {
        let mut total = 0usize;
        let mut i = 0usize;
        while i < self.groups.len() {
            total += self.groups[i].len;
            i += 1;
        }
        total
    }

    /// Deterministic 64-bit FNV-1a hash of version + ordered `(name, len)` pairs.
    pub const fn schema_hash(&self) -> u64 {
        const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0000_0100_0000_01b3;

        let mut h = OFFSET;
        let v_bytes = self.version.to_le_bytes();
        let mut b = 0usize;
        while b < 4 {
            h ^= v_bytes[b] as u64;
            h = h.wrapping_mul(PRIME);
            b += 1;
        }

        let mut i = 0usize;
        while i < self.groups.len() {
            let g = self.groups[i];
            let name_bytes = g.name.as_bytes();
            let mut j = 0usize;
            while j < name_bytes.len() {
                h ^= name_bytes[j] as u64;
                h = h.wrapping_mul(PRIME);
                j += 1;
            }
            h ^= 0xff;
            h = h.wrapping_mul(PRIME);
            let len_bytes = (g.len as u64).to_le_bytes();
            let mut k = 0usize;
            while k < 8 {
                h ^= len_bytes[k] as u64;
                h = h.wrapping_mul(PRIME);
                k += 1;
            }
            i += 1;
        }
        h
    }
}

/// Zero-cost sequential cursor for populating a fixed-size feature slice without manual index arithmetic.
pub struct FeatureWriter<'a> {
    buf: &'a mut [f32],
    pos: usize,
}

impl<'a> FeatureWriter<'a> {
    #[inline]
    pub const fn new(buf: &'a mut [f32]) -> Self {
        Self { buf, pos: 0 }
    }

    #[inline]
    pub const fn pos(&self) -> usize {
        self.pos
    }

    #[inline]
    pub const fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    #[inline]
    pub fn push(&mut self, val: f32) {
        self.buf[self.pos] = val;
        self.pos += 1;
    }

    #[inline]
    pub fn push_bool(&mut self, flag: bool) {
        self.push(if flag { 1.0 } else { 0.0 });
    }

    #[inline]
    pub fn push_one_hot(&mut self, idx: usize, len: usize) {
        let start = self.pos;
        let end = start + len;
        self.buf[start..end].fill(0.0);
        if idx < len {
            self.buf[start + idx] = 1.0;
        }
        self.pos = end;
    }

    #[inline]
    pub fn push_slice(&mut self, vals: &[f32]) {
        let end = self.pos + vals.len();
        self.buf[self.pos..end].copy_from_slice(vals);
        self.pos = end;
    }

    #[inline]
    pub fn skip(&mut self, count: usize) {
        self.pos += count;
    }

    #[inline]
    pub fn reserve_slice(&mut self, count: usize) -> &mut [f32] {
        let start = self.pos;
        let end = start + count;
        self.pos = end;
        &mut self.buf[start..end]
    }

    /// Asserts in debug builds that the writer consumed the exact target buffer length.
    #[inline]
    pub fn finish(self) {
        debug_assert_eq!(
            self.pos,
            self.buf.len(),
            "FeatureWriter ended at {}, expected {}",
            self.pos,
            self.buf.len()
        );
    }
}
