use crate::error::NnError;

/// Maximum finite magnitude representable in IEEE-754 binary16 (`f16`).
pub const F16_MAX_FINITE: f32 = 65_504.0;

/// Pure-Rust IEEE-754 binary16 (f16) encoder for compact weight and replay serialization.
#[inline]
pub fn f32_to_f16(val: f32) -> u16 {
    let bits = val.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;

    if exp == 255 {
        return sign | 0x7c00 | if mant != 0 { 0x0200 } else { 0 };
    }
    let new_exp = exp - 127 + 15;
    if new_exp >= 31 {
        return sign | 0x7c00;
    }
    if new_exp <= 0 {
        if new_exp < -10 {
            return sign;
        }
        let shifted = (mant | 0x0080_0000) >> (14 - new_exp);
        return sign | (shifted as u16);
    }
    let rounded = (mant + 0x0000_1000) >> 13;
    if rounded >= 0x0400 {
        let bumped = new_exp + 1;
        if bumped >= 31 {
            return sign | 0x7c00;
        }
        return sign | ((bumped as u16) << 10);
    }
    sign | ((new_exp as u16) << 10) | (rounded as u16)
}

/// Saturating, finite-safe IEEE-754 binary16 (`f16`) encoder.
/// Maps any `NaN` to exact `+0.0` (`0x0000`) and clamps all other inputs to `[-65504.0, 65504.0]`
/// so the returned `f16` bit pattern is guaranteed finite (never `NaN` or `±Inf`).
#[inline]
#[must_use]
pub fn f32_to_f16_sat(x: f32) -> u16 {
    if x.is_nan() {
        return 0;
    }
    f32_to_f16(x.clamp(-F16_MAX_FINITE, F16_MAX_FINITE))
}

/// Pure-Rust IEEE-754 binary16 (f16) decoder.
#[inline]
pub fn f16_to_f32(h: u16) -> f32 {
    let sign = ((h & 0x8000) as u32) << 16;
    let exp = ((h >> 10) & 0x1f) as u32;
    let mant = (h & 0x03ff) as u32;

    if exp == 0 {
        if mant == 0 {
            return f32::from_bits(sign);
        }
        let mut m = mant;
        let mut e = 127i32 - 14;
        while (m & 0x0400) == 0 {
            m <<= 1;
            e -= 1;
        }
        m &= 0x03ff;
        return f32::from_bits(sign | ((e as u32) << 23) | (m << 13));
    }
    if exp == 31 {
        return f32::from_bits(sign | 0x7f80_0000 | (mant << 13));
    }
    f32::from_bits(sign | ((exp + 127 - 15) << 23) | (mant << 13))
}

#[inline]
pub fn write_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
pub fn write_u64(buf: &mut Vec<u8>, v: u64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
pub fn write_f32(buf: &mut Vec<u8>, v: f32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
pub fn write_f32_slice(buf: &mut Vec<u8>, vals: &[f32]) {
    buf.reserve(vals.len() * 4);
    for &v in vals {
        buf.extend_from_slice(&v.to_le_bytes());
    }
}

#[inline]
pub fn write_f16_slice(buf: &mut Vec<u8>, vals: &[f32]) {
    buf.reserve(vals.len() * 2);
    for &v in vals {
        buf.extend_from_slice(&f32_to_f16(v).to_le_bytes());
    }
}

/// Zero-copy little-endian binary reader cursor with overflow-checked bounds checks.
#[derive(Clone, Copy, Debug)]
pub struct BinaryCursor<'a> {
    rest: &'a [u8],
}

impl<'a> BinaryCursor<'a> {
    #[inline]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }

    #[inline]
    pub const fn remaining(&self) -> usize {
        self.rest.len()
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    #[inline]
    pub fn peek_bytes<const N: usize>(&self) -> Result<[u8; N], NnError> {
        if self.rest.len() < N {
            return Err(NnError::ShortBuffer {
                needed: N,
                available: self.rest.len(),
            });
        }
        let mut out = [0u8; N];
        out.copy_from_slice(&self.rest[..N]);
        Ok(out)
    }

    #[inline]
    pub fn read_bytes<const N: usize>(&mut self) -> Result<[u8; N], NnError> {
        let out = self.peek_bytes::<N>()?;
        self.rest = &self.rest[N..];
        Ok(out)
    }

    #[inline]
    pub fn read_u32(&mut self) -> Result<u32, NnError> {
        Ok(u32::from_le_bytes(self.read_bytes::<4>()?))
    }

    #[inline]
    pub fn read_u64(&mut self) -> Result<u64, NnError> {
        Ok(u64::from_le_bytes(self.read_bytes::<8>()?))
    }

    #[inline]
    pub fn read_f32(&mut self) -> Result<f32, NnError> {
        Ok(f32::from_bits(self.read_u32()?))
    }

    pub fn read_f32_vec(&mut self, len: usize) -> Result<Vec<f32>, NnError> {
        let byte_len = len
            .checked_mul(4)
            .ok_or(NnError::Overflow("f32 vector byte length"))?;
        if self.rest.len() < byte_len {
            return Err(NnError::ShortBuffer {
                needed: byte_len,
                available: self.rest.len(),
            });
        }
        let (head, tail) = self.rest.split_at(byte_len);
        let mut out = Vec::with_capacity(len);
        for &chunk in head.as_chunks::<4>().0 {
            out.push(f32::from_le_bytes(chunk));
        }
        self.rest = tail;
        Ok(out)
    }

    pub fn read_f16_vec(&mut self, len: usize) -> Result<Vec<f32>, NnError> {
        let byte_len = len
            .checked_mul(2)
            .ok_or(NnError::Overflow("f16 vector byte length"))?;
        if self.rest.len() < byte_len {
            return Err(NnError::ShortBuffer {
                needed: byte_len,
                available: self.rest.len(),
            });
        }
        let (head, tail) = self.rest.split_at(byte_len);
        let mut out = Vec::with_capacity(len);
        for &chunk in head.as_chunks::<2>().0 {
            out.push(f16_to_f32(u16::from_le_bytes(chunk)));
        }
        self.rest = tail;
        Ok(out)
    }

    #[inline]
    pub fn ensure_eof(&self) -> Result<(), NnError> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(NnError::TrailingBytes(self.rest.len()))
        }
    }
}
