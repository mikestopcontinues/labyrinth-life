#![allow(clippy::large_stack_arrays, clippy::needless_range_loop, clippy::too_many_arguments)]

use crate::encoder::{ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM};

pub const SOLO_HIDDEN_DIM: usize = 256;
pub const SOLO_RULE_HIDDEN_DIM: usize = 64;
pub const SOLO_ACTION_HIDDEN_DIM: usize = 128;
pub const SOLO_ATTN_HEADS: usize = 4;
pub const SOLO_ATTN_HEAD_DIM: usize = SOLO_ACTION_HIDDEN_DIM / SOLO_ATTN_HEADS; // 32
pub const SOLO_NUM_RES_BLOCKS: usize = 3;

const SLZ2_MAGIC: &[u8; 4] = b"SLZ2";

/// Pure-Rust IEEE-754 binary16 (f16) encoder for compact `SLZ2` weight serialization (~1.65 MB).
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

#[cfg(target_os = "macos")]
#[link(name = "Accelerate", kind = "framework")]
unsafe extern "C" {
    fn cblas_sgemv(
        order: i32,
        trans: i32,
        m: i32,
        n: i32,
        alpha: f32,
        a: *const f32,
        lda: i32,
        x: *const f32,
        incx: i32,
        beta: f32,
        y: *mut f32,
        incy: i32,
    );
    fn cblas_sgemm(
        order: i32,
        transa: i32,
        transb: i32,
        m: i32,
        n: i32,
        k: i32,
        alpha: f32,
        a: *const f32,
        lda: i32,
        b: *const f32,
        ldb: i32,
        beta: f32,
        c: *mut f32,
        ldc: i32,
    );
}

#[cfg(target_os = "macos")]
const CBLAS_ROW_MAJOR: i32 = 101;
#[cfg(target_os = "macos")]
const CBLAS_NO_TRANS: i32 = 111;
#[cfg(target_os = "macos")]
const CBLAS_TRANS: i32 = 112;

#[cfg(target_arch = "x86_64")]
#[inline]
fn has_avx2_fma() -> bool {
    static DETECTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DETECTED.get_or_init(|| {
        std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
    })
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn hsum256(v: std::arch::x86_64::__m256) -> f32 {
    use std::arch::x86_64::{
        _mm256_castps256_ps128, _mm256_extractf128_ps, _mm_add_ps, _mm_add_ss, _mm_cvtss_f32,
        _mm_movehl_ps, _mm_shuffle_ps,
    };
    let lo = _mm256_castps256_ps128(v);
    let hi = _mm256_extractf128_ps::<1>(v);
    let s1 = _mm_add_ps(lo, hi);
    let s2 = _mm_add_ps(s1, _mm_movehl_ps(s1, s1));
    _mm_cvtss_f32(_mm_add_ss(s2, _mm_shuffle_ps::<0x55>(s2, s2)))
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn dot_f32_avx2_fma(a: &[f32], b: &[f32]) -> f32 {
    use std::arch::x86_64::{_mm256_add_ps, _mm256_fmadd_ps, _mm256_loadu_ps, _mm256_setzero_ps};
    unsafe {
        let len = a.len();
        let pa = a.as_ptr();
        let pb = b.as_ptr();
        let mut acc0 = _mm256_setzero_ps();
        let mut acc1 = _mm256_setzero_ps();
        let mut acc2 = _mm256_setzero_ps();
        let mut acc3 = _mm256_setzero_ps();
        let mut i = 0usize;
        while i + 32 <= len {
            acc0 = _mm256_fmadd_ps(_mm256_loadu_ps(pa.add(i)), _mm256_loadu_ps(pb.add(i)), acc0);
            acc1 = _mm256_fmadd_ps(
                _mm256_loadu_ps(pa.add(i + 8)),
                _mm256_loadu_ps(pb.add(i + 8)),
                acc1,
            );
            acc2 = _mm256_fmadd_ps(
                _mm256_loadu_ps(pa.add(i + 16)),
                _mm256_loadu_ps(pb.add(i + 16)),
                acc2,
            );
            acc3 = _mm256_fmadd_ps(
                _mm256_loadu_ps(pa.add(i + 24)),
                _mm256_loadu_ps(pb.add(i + 24)),
                acc3,
            );
            i += 32;
        }
        while i + 8 <= len {
            acc0 = _mm256_fmadd_ps(_mm256_loadu_ps(pa.add(i)), _mm256_loadu_ps(pb.add(i)), acc0);
            i += 8;
        }
        let sum256 = _mm256_add_ps(_mm256_add_ps(acc0, acc1), _mm256_add_ps(acc2, acc3));
        let mut total = hsum256(sum256);
        while i < len {
            total += *pa.add(i) * *pb.add(i);
            i += 1;
        }
        total
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn matvec_4row_avx2_fma(
    w_t: &[f32],
    b: &[f32],
    x: &[f32],
    out: &mut [f32],
    in_dim: usize,
    out_dim: usize,
) {
    use std::arch::x86_64::{_mm256_fmadd_ps, _mm256_loadu_ps, _mm256_setzero_ps};
    unsafe {
        let px = x.as_ptr();
        let pw = w_t.as_ptr();
        let mut o = 0usize;
        while o + 4 <= out_dim {
            let r0 = pw.add(o * in_dim);
            let r1 = pw.add((o + 1) * in_dim);
            let r2 = pw.add((o + 2) * in_dim);
            let r3 = pw.add((o + 3) * in_dim);
            let mut a0 = _mm256_setzero_ps();
            let mut a1 = _mm256_setzero_ps();
            let mut a2 = _mm256_setzero_ps();
            let mut a3 = _mm256_setzero_ps();
            let mut i = 0usize;
            while i + 8 <= in_dim {
                let vx = _mm256_loadu_ps(px.add(i));
                a0 = _mm256_fmadd_ps(_mm256_loadu_ps(r0.add(i)), vx, a0);
                a1 = _mm256_fmadd_ps(_mm256_loadu_ps(r1.add(i)), vx, a1);
                a2 = _mm256_fmadd_ps(_mm256_loadu_ps(r2.add(i)), vx, a2);
                a3 = _mm256_fmadd_ps(_mm256_loadu_ps(r3.add(i)), vx, a3);
                i += 8;
            }
            let mut s0 = hsum256(a0);
            let mut s1 = hsum256(a1);
            let mut s2 = hsum256(a2);
            let mut s3 = hsum256(a3);
            while i < in_dim {
                let xv = *px.add(i);
                s0 += *r0.add(i) * xv;
                s1 += *r1.add(i) * xv;
                s2 += *r2.add(i) * xv;
                s3 += *r3.add(i) * xv;
                i += 1;
            }
            out[o] = b[o] + s0;
            out[o + 1] = b[o + 1] + s1;
            out[o + 2] = b[o + 2] + s2;
            out[o + 3] = b[o + 3] + s3;
            o += 4;
        }
        while o < out_dim {
            let row = &w_t[o * in_dim..(o + 1) * in_dim];
            out[o] = b[o] + dot_f32_avx2_fma(row, x);
            o += 1;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn sgemm_4row_avx2_fma<const IN: usize, const OUT: usize>(
    xs: &[[f32; IN]],
    w_t: &[f32],
    b: &[f32],
    outs: &mut [[f32; OUT]],
) {
    use std::arch::x86_64::{_mm256_fmadd_ps, _mm256_loadu_ps, _mm256_setzero_ps};
    unsafe {
        let k = xs.len();
        let pw = w_t.as_ptr();
        let mut o = 0usize;
        // 4-row x 2-token AVX2+FMA micro-kernel (8 YMM accumulators, cuts L1/L2 weight reads 2x!).
        while o + 4 <= OUT {
            let r0 = pw.add(o * IN);
            let r1 = pw.add((o + 1) * IN);
            let r2 = pw.add((o + 2) * IN);
            let r3 = pw.add((o + 3) * IN);
            let b0 = b[o];
            let b1 = b[o + 1];
            let b2 = b[o + 2];
            let b3 = b[o + 3];
            let mut t = 0usize;
            while t + 2 <= k {
                let px0 = xs[t].as_ptr();
                let px1 = xs[t + 1].as_ptr();
                let mut a00 = _mm256_setzero_ps();
                let mut a10 = _mm256_setzero_ps();
                let mut a20 = _mm256_setzero_ps();
                let mut a30 = _mm256_setzero_ps();
                let mut a01 = _mm256_setzero_ps();
                let mut a11 = _mm256_setzero_ps();
                let mut a21 = _mm256_setzero_ps();
                let mut a31 = _mm256_setzero_ps();
                let mut i = 0usize;
                while i + 8 <= IN {
                    let vx0 = _mm256_loadu_ps(px0.add(i));
                    let vx1 = _mm256_loadu_ps(px1.add(i));
                    let w0 = _mm256_loadu_ps(r0.add(i));
                    let w1 = _mm256_loadu_ps(r1.add(i));
                    let w2 = _mm256_loadu_ps(r2.add(i));
                    let w3 = _mm256_loadu_ps(r3.add(i));
                    a00 = _mm256_fmadd_ps(w0, vx0, a00);
                    a10 = _mm256_fmadd_ps(w1, vx0, a10);
                    a20 = _mm256_fmadd_ps(w2, vx0, a20);
                    a30 = _mm256_fmadd_ps(w3, vx0, a30);
                    a01 = _mm256_fmadd_ps(w0, vx1, a01);
                    a11 = _mm256_fmadd_ps(w1, vx1, a11);
                    a21 = _mm256_fmadd_ps(w2, vx1, a21);
                    a31 = _mm256_fmadd_ps(w3, vx1, a31);
                    i += 8;
                }
                let mut s00 = hsum256(a00);
                let mut s10 = hsum256(a10);
                let mut s20 = hsum256(a20);
                let mut s30 = hsum256(a30);
                let mut s01 = hsum256(a01);
                let mut s11 = hsum256(a11);
                let mut s21 = hsum256(a21);
                let mut s31 = hsum256(a31);
                while i < IN {
                    let x0 = *px0.add(i);
                    let x1 = *px1.add(i);
                    let w0 = *r0.add(i);
                    let w1 = *r1.add(i);
                    let w2 = *r2.add(i);
                    let w3 = *r3.add(i);
                    s00 += w0 * x0;
                    s10 += w1 * x0;
                    s20 += w2 * x0;
                    s30 += w3 * x0;
                    s01 += w0 * x1;
                    s11 += w1 * x1;
                    s21 += w2 * x1;
                    s31 += w3 * x1;
                    i += 1;
                }
                outs[t][o] = b0 + s00;
                outs[t][o + 1] = b1 + s10;
                outs[t][o + 2] = b2 + s20;
                outs[t][o + 3] = b3 + s30;
                outs[t + 1][o] = b0 + s01;
                outs[t + 1][o + 1] = b1 + s11;
                outs[t + 1][o + 2] = b2 + s21;
                outs[t + 1][o + 3] = b3 + s31;
                t += 2;
            }
            if t < k {
                let px = xs[t].as_ptr();
                let mut a0 = _mm256_setzero_ps();
                let mut a1 = _mm256_setzero_ps();
                let mut a2 = _mm256_setzero_ps();
                let mut a3 = _mm256_setzero_ps();
                let mut i = 0usize;
                while i + 8 <= IN {
                    let vx = _mm256_loadu_ps(px.add(i));
                    a0 = _mm256_fmadd_ps(_mm256_loadu_ps(r0.add(i)), vx, a0);
                    a1 = _mm256_fmadd_ps(_mm256_loadu_ps(r1.add(i)), vx, a1);
                    a2 = _mm256_fmadd_ps(_mm256_loadu_ps(r2.add(i)), vx, a2);
                    a3 = _mm256_fmadd_ps(_mm256_loadu_ps(r3.add(i)), vx, a3);
                    i += 8;
                }
                let mut s0 = hsum256(a0);
                let mut s1 = hsum256(a1);
                let mut s2 = hsum256(a2);
                let mut s3 = hsum256(a3);
                while i < IN {
                    let xv = *px.add(i);
                    s0 += *r0.add(i) * xv;
                    s1 += *r1.add(i) * xv;
                    s2 += *r2.add(i) * xv;
                    s3 += *r3.add(i) * xv;
                    i += 1;
                }
                outs[t][o] = b0 + s0;
                outs[t][o + 1] = b1 + s1;
                outs[t][o + 2] = b2 + s2;
                outs[t][o + 3] = b3 + s3;
            }
            o += 4;
        }
        while o < OUT {
            let row = &w_t[o * IN..(o + 1) * IN];
            let bo = b[o];
            for t in 0..k {
                outs[t][o] = bo + dot_f32_avx2_fma(row, &xs[t]);
            }
            o += 1;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn axpy_32_avx2_fma(dst: &mut [f32], src: &[f32], w: f32) {
    use std::arch::x86_64::{_mm256_fmadd_ps, _mm256_loadu_ps, _mm256_set1_ps, _mm256_storeu_ps};
    unsafe {
        let vw = _mm256_set1_ps(w);
        let pd = dst.as_mut_ptr();
        let ps = src.as_ptr();
        for off in [0usize, 8, 16, 24] {
            let d = _mm256_loadu_ps(pd.add(off));
            let s = _mm256_loadu_ps(ps.add(off));
            _mm256_storeu_ps(pd.add(off), _mm256_fmadd_ps(vw, s, d));
        }
    }
}

#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn axpy_32_neon(dst: &mut [f32], src: &[f32], w: f32) {
    use std::arch::aarch64::{vdupq_n_f32, vfmaq_f32, vld1q_f32, vst1q_f32};
    unsafe {
        let vw = vdupq_n_f32(w);
        let pd = dst.as_mut_ptr();
        let ps = src.as_ptr();
        for off in [0usize, 4, 8, 12, 16, 20, 24, 28] {
            let d = vld1q_f32(pd.add(off));
            let s = vld1q_f32(ps.add(off));
            vst1q_f32(pd.add(off), vfmaq_f32(d, s, vw));
        }
    }
}

#[inline]
fn axpy_32(dst: &mut [f32], src: &[f32], w: f32) {
    debug_assert_eq!(dst.len(), 32);
    debug_assert_eq!(src.len(), 32);
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is mandatory on aarch64 and slices are length 32.
        unsafe {
            axpy_32_neon(dst, src, w);
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        if has_avx2_fma() {
            // SAFETY: runtime-checked AVX2+FMA and slices are length 32.
            unsafe {
                axpy_32_avx2_fma(dst, src, w);
            }
            return;
        }
        for d in 0..32 {
            dst[d] += w * src[d];
        }
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        for d in 0..32 {
            dst[d] += w * src[d];
        }
    }
}

#[inline]
fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is mandatory on all aarch64 targets.
        unsafe { dot_f32_neon(a, b) }
    }
    #[cfg(target_arch = "x86_64")]
    {
        if has_avx2_fma() {
            // SAFETY: runtime-checked AVX2 + FMA above.
            return unsafe { dot_f32_avx2_fma(a, b) };
        }
        dot_f32_scalar(a, b)
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        dot_f32_scalar(a, b)
    }
}

#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn dot_f32_neon(a: &[f32], b: &[f32]) -> f32 {
    use std::arch::aarch64::{vaddq_f32, vaddvq_f32, vdupq_n_f32, vfmaq_f32, vld1q_f32};
    unsafe {
        let len = a.len();
        let pa = a.as_ptr();
        let pb = b.as_ptr();
        let mut acc0 = vdupq_n_f32(0.0);
        let mut acc1 = vdupq_n_f32(0.0);
        let mut acc2 = vdupq_n_f32(0.0);
        let mut acc3 = vdupq_n_f32(0.0);
        let mut i = 0usize;
        while i + 16 <= len {
            acc0 = vfmaq_f32(acc0, vld1q_f32(pa.add(i)), vld1q_f32(pb.add(i)));
            acc1 = vfmaq_f32(acc1, vld1q_f32(pa.add(i + 4)), vld1q_f32(pb.add(i + 4)));
            acc2 = vfmaq_f32(acc2, vld1q_f32(pa.add(i + 8)), vld1q_f32(pb.add(i + 8)));
            acc3 = vfmaq_f32(acc3, vld1q_f32(pa.add(i + 12)), vld1q_f32(pb.add(i + 12)));
            i += 16;
        }
        while i + 4 <= len {
            acc0 = vfmaq_f32(acc0, vld1q_f32(pa.add(i)), vld1q_f32(pb.add(i)));
            i += 4;
        }
        let sum_v = vaddq_f32(vaddq_f32(acc0, acc1), vaddq_f32(acc2, acc3));
        let mut sum = vaddvq_f32(sum_v);
        while i < len {
            sum += *pa.add(i) * *pb.add(i);
            i += 1;
        }
        sum
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline]
fn dot_f32_scalar(a: &[f32], b: &[f32]) -> f32 {
    let mut s0 = 0.0f32;
    let mut s1 = 0.0f32;
    let mut s2 = 0.0f32;
    let mut s3 = 0.0f32;
    let mut s4 = 0.0f32;
    let mut s5 = 0.0f32;
    let mut s6 = 0.0f32;
    let mut s7 = 0.0f32;
    let (ca, ra) = a.as_chunks::<8>();
    let (cb, rb) = b.as_chunks::<8>();
    for (xa, xb) in ca.iter().zip(cb.iter()) {
        s0 += xa[0] * xb[0];
        s1 += xa[1] * xb[1];
        s2 += xa[2] * xb[2];
        s3 += xa[3] * xb[3];
        s4 += xa[4] * xb[4];
        s5 += xa[5] * xb[5];
        s6 += xa[6] * xb[6];
        s7 += xa[7] * xb[7];
    }
    let mut sum = ((s0 + s1) + (s2 + s3)) + ((s4 + s5) + (s6 + s7));
    for (&xa, &xb) in ra.iter().zip(rb.iter()) {
        sum += xa * xb;
    }
    sum
}

#[inline]
pub fn fast_gelu(x: f32) -> f32 {
    let z = x * std::f32::consts::FRAC_1_SQRT_2;
    let sign = if z < 0.0 { -1.0 } else { 1.0 };
    let az = z.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * az);
    let poly = t
        * (0.254_829_6
            + t * (-0.284_496_72 + t * (1.421_413_8 + t * (-1.453_152_1 + t * 1.061_405_4))));
    let erf = sign * (1.0 - poly * (-az * az).exp());
    0.5 * x * (1.0 + erf)
}

#[inline]
pub fn gelu_in_place(x: &mut [f32]) {
    for v in x.iter_mut() {
        *v = fast_gelu(*v);
    }
}

#[inline]
pub fn fast_sigmoid(x: f32) -> f32 {
    if x >= 0.0 {
        1.0 / (1.0 + (-x).exp())
    } else {
        let e = x.exp();
        e / (1.0 + e)
    }
}

#[derive(Clone, Debug)]
pub struct SoloFastLinear {
    pub in_dim: usize,
    pub out_dim: usize,
    /// Stored transposed `[out_dim, in_dim]` for contiguous BLAS/SIMD products.
    pub w_t: Vec<f32>,
    pub b: Vec<f32>,
}

impl SoloFastLinear {
    #[inline]
    pub fn forward(&self, x: &[f32], out: &mut [f32]) {
        assert_eq!(x.len(), self.in_dim);
        assert_eq!(out.len(), self.out_dim);
        assert!(self.b.len() >= self.out_dim);
        assert!(self.w_t.len() >= self.out_dim.saturating_mul(self.in_dim));
        #[cfg(target_os = "macos")]
        {
            out.copy_from_slice(&self.b);
            unsafe {
                cblas_sgemv(
                    CBLAS_ROW_MAJOR,
                    CBLAS_NO_TRANS,
                    self.out_dim as i32,
                    self.in_dim as i32,
                    1.0,
                    self.w_t.as_ptr(),
                    self.in_dim as i32,
                    x.as_ptr(),
                    1,
                    1.0,
                    out.as_mut_ptr(),
                    1,
                );
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            #[cfg(target_arch = "x86_64")]
            if has_avx2_fma() {
                // SAFETY: runtime-checked AVX2 + FMA above.
                unsafe {
                    matvec_4row_avx2_fma(&self.w_t, &self.b, x, out, self.in_dim, self.out_dim);
                }
                return;
            }
            let in_dim = self.in_dim;
            for o in 0..self.out_dim {
                let row = &self.w_t[o * in_dim..(o + 1) * in_dim];
                out[o] = self.b[o] + dot_f32(row, x);
            }
        }
    }

    #[inline]
    pub fn forward_batch<const IN: usize, const OUT: usize>(
        &self,
        xs: &[[f32; IN]],
        outs: &mut [[f32; OUT]],
    ) {
        assert_eq!(IN, self.in_dim);
        assert_eq!(OUT, self.out_dim);
        assert!(self.b.len() >= OUT);
        assert!(self.w_t.len() >= OUT.saturating_mul(IN));
        let k = xs.len();
        assert!(outs.len() >= k);
        if k == 0 {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            for row in outs.iter_mut().take(k) {
                row.copy_from_slice(&self.b);
            }
            unsafe {
                cblas_sgemm(
                    CBLAS_ROW_MAJOR,
                    CBLAS_NO_TRANS,
                    CBLAS_TRANS,
                    k as i32,
                    OUT as i32,
                    IN as i32,
                    1.0,
                    xs.as_ptr().cast::<f32>(),
                    IN as i32,
                    self.w_t.as_ptr(),
                    IN as i32,
                    1.0,
                    outs.as_mut_ptr().cast::<f32>(),
                    OUT as i32,
                );
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            #[cfg(target_arch = "x86_64")]
            if has_avx2_fma() {
                // SAFETY: runtime-checked AVX2 + FMA above.
                unsafe {
                    sgemm_4row_avx2_fma::<IN, OUT>(xs, &self.w_t, &self.b, &mut outs[..k]);
                }
                return;
            }
            for t in 0..k {
                self.forward(&xs[t], &mut outs[t]);
            }
        }
    }

    pub fn zeros(in_dim: usize, out_dim: usize) -> Self {
        Self {
            in_dim,
            out_dim,
            w_t: vec![0.0f32; out_dim * in_dim],
            b: vec![0.0f32; out_dim],
        }
    }

    pub fn xavier_deterministic(in_dim: usize, out_dim: usize, seed: u64) -> Self {
        let scale = (2.0 / ((in_dim + out_dim) as f32)).sqrt();
        let mut s = seed ^ 0x9E37_79B9_7F4A_7C15;
        let mut w_t = Vec::with_capacity(out_dim * in_dim);
        for _ in 0..(out_dim * in_dim) {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let u = (((s >> 33) as f32) / (u32::MAX as f32)) * 2.0 - 1.0;
            w_t.push(u * scale);
        }
        Self {
            in_dim,
            out_dim,
            w_t,
            b: vec![0.0f32; out_dim],
        }
    }

    fn write_bytes_f16(&self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(&(self.in_dim as u32).to_le_bytes());
        buf.extend_from_slice(&(self.out_dim as u32).to_le_bytes());
        for &v in &self.w_t {
            buf.extend_from_slice(&f32_to_f16(v).to_le_bytes());
        }
        for &v in &self.b {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn read_bytes_f16(cursor: &mut &[u8]) -> Result<Self, String> {
        let in_dim = read_u32(cursor)? as usize;
        let out_dim = read_u32(cursor)? as usize;
        let len = in_dim
            .checked_mul(out_dim)
            .ok_or_else(|| "SoloFastLinear dim overflow".to_string())?;
        let w_t = read_f16_vec(cursor, len)?;
        let b = read_f32_vec(cursor, out_dim)?;
        Ok(Self {
            in_dim,
            out_dim,
            w_t,
            b,
        })
    }

    fn average(items: &[&Self]) -> Result<Self, String> {
        let first = items.first().ok_or_else(|| "empty linear slice".to_string())?;
        let inv = 1.0 / (items.len() as f32);
        let mut w_t = vec![0.0f32; first.w_t.len()];
        let mut b = vec![0.0f32; first.b.len()];
        for it in items {
            if it.in_dim != first.in_dim || it.out_dim != first.out_dim {
                return Err("SoloFastLinear shape mismatch in SWA average".into());
            }
            for (dst, &src) in w_t.iter_mut().zip(&it.w_t) {
                *dst += src * inv;
            }
            for (dst, &src) in b.iter_mut().zip(&it.b) {
                *dst += src * inv;
            }
        }
        Ok(Self {
            in_dim: first.in_dim,
            out_dim: first.out_dim,
            w_t,
            b,
        })
    }
}

#[derive(Clone, Debug)]
pub struct SoloFastLayerNorm {
    pub gamma: Vec<f32>,
    pub beta: Vec<f32>,
    pub eps: f32,
}

impl SoloFastLayerNorm {
    pub fn identity(dim: usize) -> Self {
        Self {
            gamma: vec![1.0f32; dim],
            beta: vec![0.0f32; dim],
            eps: 1e-5,
        }
    }

    #[inline]
    pub fn forward_in_place(&self, x: &mut [f32]) {
        let n = x.len() as f32;
        let mut sum = 0.0f32;
        let mut sum_sq = 0.0f32;
        for &v in x.iter() {
            sum += v;
            sum_sq += v * v;
        }
        let mean = sum / n;
        let var = (sum_sq / n - mean * mean).max(0.0);
        let inv_std = 1.0 / (var + self.eps).sqrt();
        for i in 0..x.len() {
            x[i] = ((x[i] - mean) * inv_std) * self.gamma[i] + self.beta[i];
        }
    }

    #[inline]
    pub fn forward_to(&self, x: &[f32], out: &mut [f32]) {
        out.copy_from_slice(x);
        self.forward_in_place(out);
    }

    fn write_bytes(&self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(&(self.gamma.len() as u32).to_le_bytes());
        buf.extend_from_slice(&self.eps.to_le_bytes());
        for &v in &self.gamma {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.beta {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn read_bytes(cursor: &mut &[u8]) -> Result<Self, String> {
        let dim = read_u32(cursor)? as usize;
        let eps = read_f32(cursor)?;
        if !eps.is_finite() || eps <= 0.0 {
            return Err(format!("invalid LayerNorm eps: {eps}"));
        }
        let gamma = read_f32_vec(cursor, dim)?;
        let beta = read_f32_vec(cursor, dim)?;
        Ok(Self { gamma, beta, eps })
    }

    fn average(items: &[&Self]) -> Result<Self, String> {
        let first = items.first().ok_or_else(|| "empty ln slice".to_string())?;
        let inv = 1.0 / (items.len() as f32);
        let mut gamma = vec![0.0f32; first.gamma.len()];
        let mut beta = vec![0.0f32; first.beta.len()];
        for it in items {
            if it.gamma.len() != first.gamma.len() {
                return Err("SoloFastLayerNorm dim mismatch in SWA average".into());
            }
            for (dst, &src) in gamma.iter_mut().zip(&it.gamma) {
                *dst += src * inv;
            }
            for (dst, &src) in beta.iter_mut().zip(&it.beta) {
                *dst += src * inv;
            }
        }
        Ok(Self {
            gamma,
            beta,
            eps: first.eps,
        })
    }
}

#[derive(Clone, Debug)]
pub struct SoloFastResBlock {
    pub ln1: SoloFastLayerNorm,
    pub fc1: SoloFastLinear,
    pub ln2: SoloFastLayerNorm,
    pub film_fc: SoloFastLinear,
    pub fc2: SoloFastLinear,
}

impl SoloFastResBlock {
    #[inline]
    pub fn forward_with_film(
        &self,
        x: &[f32; SOLO_HIDDEN_DIM],
        film: &[f32; SOLO_HIDDEN_DIM * 2],
        out: &mut [f32; SOLO_HIDDEN_DIM],
        s1: &mut [f32; SOLO_HIDDEN_DIM],
        s2: &mut [f32; SOLO_HIDDEN_DIM],
    ) {
        self.ln1.forward_to(x, s1);
        self.fc1.forward(s1, s2);
        self.ln2.forward_in_place(s2);
        for i in 0..SOLO_HIDDEN_DIM {
            s2[i] = fast_gelu(s2[i] * (1.0 + film[i]) + film[SOLO_HIDDEN_DIM + i]);
        }
        self.fc2.forward(s2, out);
        for i in 0..SOLO_HIDDEN_DIM {
            out[i] += x[i];
        }
    }

    #[inline]
    pub fn forward(
        &self,
        x: &[f32; SOLO_HIDDEN_DIM],
        rule_emb: &[f32; SOLO_RULE_HIDDEN_DIM],
        out: &mut [f32; SOLO_HIDDEN_DIM],
        s1: &mut [f32; SOLO_HIDDEN_DIM],
        s2: &mut [f32; SOLO_HIDDEN_DIM],
        film: &mut [f32; SOLO_HIDDEN_DIM * 2],
    ) {
        self.film_fc.forward(rule_emb, film);
        self.forward_with_film(x, film, out, s1, s2);
    }

    fn write_bytes_f16(&self, buf: &mut Vec<u8>) {
        self.ln1.write_bytes(buf);
        self.fc1.write_bytes_f16(buf);
        self.ln2.write_bytes(buf);
        self.film_fc.write_bytes_f16(buf);
        self.fc2.write_bytes_f16(buf);
    }

    fn read_bytes_f16(cursor: &mut &[u8]) -> Result<Self, String> {
        Ok(Self {
            ln1: SoloFastLayerNorm::read_bytes(cursor)?,
            fc1: SoloFastLinear::read_bytes_f16(cursor)?,
            ln2: SoloFastLayerNorm::read_bytes(cursor)?,
            film_fc: SoloFastLinear::read_bytes_f16(cursor)?,
            fc2: SoloFastLinear::read_bytes_f16(cursor)?,
        })
    }

    fn average(items: &[&Self]) -> Result<Self, String> {
        let ln1s: Vec<&SoloFastLayerNorm> = items.iter().map(|b| &b.ln1).collect();
        let fc1s: Vec<&SoloFastLinear> = items.iter().map(|b| &b.fc1).collect();
        let ln2s: Vec<&SoloFastLayerNorm> = items.iter().map(|b| &b.ln2).collect();
        let films: Vec<&SoloFastLinear> = items.iter().map(|b| &b.film_fc).collect();
        let fc2s: Vec<&SoloFastLinear> = items.iter().map(|b| &b.fc2).collect();
        Ok(Self {
            ln1: SoloFastLayerNorm::average(&ln1s)?,
            fc1: SoloFastLinear::average(&fc1s)?,
            ln2: SoloFastLayerNorm::average(&ln2s)?,
            film_fc: SoloFastLinear::average(&films)?,
            fc2: SoloFastLinear::average(&fc2s)?,
        })
    }
}

/// Precomputed rule embedding & `FiLM` modulation tensors for a fixed `SoloConfig`.
/// Eliminates ~14% of trunk MACs per evaluation across an entire search tree or game!
#[derive(Clone, Debug)]
pub struct SoloRuleCache {
    pub rule_feat: [f32; RULE_DIM],
    pub block_films: [[f32; SOLO_HIDDEN_DIM * 2]; SOLO_NUM_RES_BLOCKS],
    pub act_film: [f32; SOLO_ACTION_HIDDEN_DIM * 2],
}

/// Reusable heap-backed scratch workspace for `SoloFastNet` evaluations (~7 KB stack footprint so
/// macOS 512 KB worker threads and `wasm32` 1 MB stacks can NEVER overflow!).
#[derive(Clone, Debug)]
pub struct SoloFastWorkspace {
    ha: [f32; SOLO_HIDDEN_DIM],
    hb: [f32; SOLO_HIDDEN_DIM],
    s1: [f32; SOLO_HIDDEN_DIM],
    s2: [f32; SOLO_HIDDEN_DIM],
    vh: [f32; SOLO_ACTION_HIDDEN_DIM],
    s_proj: [f32; SOLO_ACTION_HIDDEN_DIM],
    /// Reusable leaf action-feature scratch buffer for zero-alloc MCTS interior leaf encoding!
    pub leaf_actions: Box<[[f32; ACTION_DIM]]>,
    tokens: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    ln_tokens: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    qkv_buf: Box<[[f32; SOLO_ACTION_HIDDEN_DIM * 3]]>,
    attn_concat: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    attn_proj: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    ffn_h: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    score_h: Box<[[f32; 64]]>,
    skip_logits: [f32; MAX_CANDIDATE_ACTIONS],
    scores: [f32; MAX_CANDIDATE_ACTIONS],
}

impl Default for SoloFastWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl SoloFastWorkspace {
    pub fn new() -> Self {
        Self {
            ha: [0.0; SOLO_HIDDEN_DIM],
            hb: [0.0; SOLO_HIDDEN_DIM],
            s1: [0.0; SOLO_HIDDEN_DIM],
            s2: [0.0; SOLO_HIDDEN_DIM],
            vh: [0.0; SOLO_ACTION_HIDDEN_DIM],
            s_proj: [0.0; SOLO_ACTION_HIDDEN_DIM],
            leaf_actions: vec![[0.0; ACTION_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            tokens: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            ln_tokens: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            qkv_buf: vec![[0.0; SOLO_ACTION_HIDDEN_DIM * 3]; MAX_CANDIDATE_ACTIONS]
                .into_boxed_slice(),
            attn_concat: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS]
                .into_boxed_slice(),
            attn_proj: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            ffn_h: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            score_h: vec![[0.0; 64]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            skip_logits: [0.0; MAX_CANDIDATE_ACTIONS],
            scores: [0.0; MAX_CANDIDATE_ACTIONS],
        }
    }
}

/// Output of a single `SoloFastNet` evaluation.
#[derive(Clone, Debug)]
pub struct SoloNetEval {
    /// Lexicographic value estimate `tanh(z_raw)` in `[-1.0, +1.0]`.
    pub val_z: f32,
    /// Calibrated win probability `sigmoid(pwin_logit)` in `[0.0, 1.0]`.
    pub val_pwin: f32,
    /// Raw policy logits over the `K` candidate actions.
    pub logits: Vec<f32>,
    /// Softmax prior probabilities over the `K` candidate actions.
    pub priors: Vec<f32>,
}

/// Pure-Rust `wasm32`-safe inference mirror of the `3×256` Solo `FiLM`-Conditioned Pre-LN `ResNet`
/// with 2-layer Rule MLP, AdaLN-Zero Action-FiLM (`act_film_fc`), 4-Head Action-Set Self-Attention,
/// Direct Action Residual Skip (`act_skip: 112 -> 1`), and Dual `[val_z, val_pwin]` Value Head
/// (`SLZ2` binary `f16`, ~1.65 MB).
#[derive(Clone, Debug)]
pub struct SoloFastNet {
    pub rule_fc1: SoloFastLinear,
    pub rule_fc2: SoloFastLinear,
    pub in_fc: SoloFastLinear,
    pub in_ln: SoloFastLayerNorm,
    pub res_blocks: Vec<SoloFastResBlock>,
    pub trunk_ln: SoloFastLayerNorm,
    pub val_fc1: SoloFastLinear,
    /// Projects `128 -> 2`: `[z_raw, pwin_logit]`.
    pub val_fc2: SoloFastLinear,
    pub state_to_act: SoloFastLinear,
    pub act_fc1: SoloFastLinear,
    pub act_ln1: SoloFastLayerNorm,
    /// AdaLN-Zero Action-FiLM (`64 -> 256` -> `[gamma_128, beta_128]`, evaluated once per state!).
    pub act_film_fc: SoloFastLinear,
    pub attn_ln: SoloFastLayerNorm,
    pub attn_qkv: SoloFastLinear,
    pub attn_out: SoloFastLinear,
    pub act_ffn_ln: SoloFastLayerNorm,
    pub act_ffn1: SoloFastLinear,
    pub act_ffn2: SoloFastLinear,
    pub act_score: SoloFastLinear,
    pub act_out: SoloFastLinear,
    /// Direct linear residual skip (`112 -> 1`) embedding action-feature ranking cleanly into logits!
    pub act_skip: SoloFastLinear,
}

impl SoloFastNet {
    /// Deterministic small Xavier initialization (useful for unit tests and parity checks).
    pub fn deterministic_random(seed: u64) -> Self {
        let mut res_blocks = Vec::with_capacity(SOLO_NUM_RES_BLOCKS);
        for b in 0..SOLO_NUM_RES_BLOCKS {
            let s = seed.wrapping_add((b as u64 + 1) * 1009);
            res_blocks.push(SoloFastResBlock {
                ln1: SoloFastLayerNorm::identity(SOLO_HIDDEN_DIM),
                fc1: SoloFastLinear::xavier_deterministic(SOLO_HIDDEN_DIM, SOLO_HIDDEN_DIM, s + 1),
                ln2: SoloFastLayerNorm::identity(SOLO_HIDDEN_DIM),
                film_fc: SoloFastLinear::zeros(SOLO_RULE_HIDDEN_DIM, SOLO_HIDDEN_DIM * 2),
                fc2: SoloFastLinear::xavier_deterministic(SOLO_HIDDEN_DIM, SOLO_HIDDEN_DIM, s + 2),
            });
        }
        Self {
            rule_fc1: SoloFastLinear::xavier_deterministic(RULE_DIM, SOLO_RULE_HIDDEN_DIM, seed + 11),
            rule_fc2: SoloFastLinear::xavier_deterministic(
                SOLO_RULE_HIDDEN_DIM,
                SOLO_RULE_HIDDEN_DIM,
                seed + 12,
            ),
            in_fc: SoloFastLinear::xavier_deterministic(INPUT_DIM, SOLO_HIDDEN_DIM, seed + 13),
            in_ln: SoloFastLayerNorm::identity(SOLO_HIDDEN_DIM),
            res_blocks,
            trunk_ln: SoloFastLayerNorm::identity(SOLO_HIDDEN_DIM),
            val_fc1: SoloFastLinear::xavier_deterministic(
                SOLO_HIDDEN_DIM,
                SOLO_ACTION_HIDDEN_DIM,
                seed + 14,
            ),
            val_fc2: SoloFastLinear::xavier_deterministic(SOLO_ACTION_HIDDEN_DIM, 2, seed + 15),
            state_to_act: SoloFastLinear::xavier_deterministic(
                SOLO_HIDDEN_DIM,
                SOLO_ACTION_HIDDEN_DIM,
                seed + 16,
            ),
            act_fc1: SoloFastLinear::xavier_deterministic(
                ACTION_DIM,
                SOLO_ACTION_HIDDEN_DIM,
                seed + 17,
            ),
            act_ln1: SoloFastLayerNorm::identity(SOLO_ACTION_HIDDEN_DIM),
            act_film_fc: SoloFastLinear::zeros(SOLO_RULE_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM * 2),
            attn_ln: SoloFastLayerNorm::identity(SOLO_ACTION_HIDDEN_DIM),
            attn_qkv: SoloFastLinear::xavier_deterministic(
                SOLO_ACTION_HIDDEN_DIM,
                SOLO_ACTION_HIDDEN_DIM * 3,
                seed + 18,
            ),
            attn_out: SoloFastLinear::xavier_deterministic(
                SOLO_ACTION_HIDDEN_DIM,
                SOLO_ACTION_HIDDEN_DIM,
                seed + 19,
            ),
            act_ffn_ln: SoloFastLayerNorm::identity(SOLO_ACTION_HIDDEN_DIM),
            act_ffn1: SoloFastLinear::xavier_deterministic(
                SOLO_ACTION_HIDDEN_DIM,
                SOLO_ACTION_HIDDEN_DIM,
                seed + 20,
            ),
            act_ffn2: SoloFastLinear::xavier_deterministic(
                SOLO_ACTION_HIDDEN_DIM,
                SOLO_ACTION_HIDDEN_DIM,
                seed + 21,
            ),
            act_score: SoloFastLinear::xavier_deterministic(SOLO_ACTION_HIDDEN_DIM, 64, seed + 22),
            act_out: SoloFastLinear::xavier_deterministic(64, 1, seed + 23),
            act_skip: SoloFastLinear::xavier_deterministic(ACTION_DIM, 1, seed + 24),
        }
    }

    /// Precomputes the rule MLP + all 4 `ResBlock` `FiLM` vectors + Action-`FiLM` vector once per config!
    pub fn prepare_rule_cache(&self, rule_feat: &[f32; RULE_DIM]) -> SoloRuleCache {
        let mut r1 = [0.0f32; SOLO_RULE_HIDDEN_DIM];
        let mut rule_emb = [0.0f32; SOLO_RULE_HIDDEN_DIM];
        self.rule_fc1.forward(rule_feat, &mut r1);
        gelu_in_place(&mut r1);
        self.rule_fc2.forward(&r1, &mut rule_emb);
        gelu_in_place(&mut rule_emb);

        let mut block_films = [[0.0f32; SOLO_HIDDEN_DIM * 2]; SOLO_NUM_RES_BLOCKS];
        for (b, blk) in self.res_blocks.iter().enumerate().take(SOLO_NUM_RES_BLOCKS) {
            blk.film_fc.forward(&rule_emb, &mut block_films[b]);
        }
        let mut act_film = [0.0f32; SOLO_ACTION_HIDDEN_DIM * 2];
        self.act_film_fc.forward(&rule_emb, &mut act_film);
        SoloRuleCache {
            rule_feat: *rule_feat,
            block_films,
            act_film,
        }
    }

    /// Evaluates `(val_z, val_pwin, logits, priors)` reading `k` action vectors directly from
    /// `ws.leaf_actions[..k]` (zero per-leaf heap allocations!).
    pub fn evaluate_leaf_in_ws(
        &self,
        input: &[f32; INPUT_DIM],
        k: usize,
        rule_cache: &SoloRuleCache,
        ws: &mut SoloFastWorkspace,
    ) -> SoloNetEval {
        let k = k.min(MAX_CANDIDATE_ACTIONS);
        // 1. FiLM-conditioned Pre-LN Residual Trunk
        self.in_fc.forward(input, &mut ws.ha);
        self.in_ln.forward_in_place(&mut ws.ha);
        gelu_in_place(&mut ws.ha);

        for (b, blk) in self.res_blocks.iter().enumerate().take(SOLO_NUM_RES_BLOCKS) {
            blk.forward_with_film(
                &ws.ha,
                &rule_cache.block_films[b],
                &mut ws.hb,
                &mut ws.s1,
                &mut ws.s2,
            );
            std::mem::swap(&mut ws.ha, &mut ws.hb);
        }
        self.trunk_ln.forward_in_place(&mut ws.ha);

        // 2. Dual 1P Value Head: [z_raw, pwin_logit]
        let mut v_raw = [0.0f32; 2];
        self.val_fc1.forward(&ws.ha, &mut ws.vh);
        gelu_in_place(&mut ws.vh);
        self.val_fc2.forward(&ws.vh, &mut v_raw);
        let val_z = v_raw[0].tanh();
        let val_pwin = fast_sigmoid(v_raw[1]);

        if k == 0 {
            return SoloNetEval {
                val_z,
                val_pwin,
                logits: Vec::new(),
                priors: Vec::new(),
            };
        }

        self.state_to_act.forward(&ws.ha, &mut ws.s_proj);
        self.act_fc1
            .forward_batch::<ACTION_DIM, SOLO_ACTION_HIDDEN_DIM>(
                &ws.leaf_actions[..k],
                &mut ws.tokens[..k],
            );
        let skip_b = self.act_skip.b[0];
        let skip_w = &self.act_skip.w_t;
        for i in 0..k {
            ws.skip_logits[i] = skip_b + dot_f32(skip_w, &ws.leaf_actions[i]);
        }
        self.finish_policy_from_tokens(k, val_z, val_pwin, rule_cache, ws)
    }

    /// Evaluates `(val_z, val_pwin, logits, priors)` using a precomputed `SoloRuleCache` and
    /// reusable `SoloFastWorkspace` (zero redundant `FiLM` projections & zero 272 KB stack clears!).
    pub fn evaluate_with_rule_cache_ws(
        &self,
        input: &[f32; INPUT_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        rule_cache: &SoloRuleCache,
        ws: &mut SoloFastWorkspace,
    ) -> SoloNetEval {
        // 1. FiLM-conditioned Pre-LN Residual Trunk
        self.in_fc.forward(input, &mut ws.ha);
        self.in_ln.forward_in_place(&mut ws.ha);
        gelu_in_place(&mut ws.ha);

        for (b, blk) in self.res_blocks.iter().enumerate().take(SOLO_NUM_RES_BLOCKS) {
            blk.forward_with_film(
                &ws.ha,
                &rule_cache.block_films[b],
                &mut ws.hb,
                &mut ws.s1,
                &mut ws.s2,
            );
            std::mem::swap(&mut ws.ha, &mut ws.hb);
        }
        self.trunk_ln.forward_in_place(&mut ws.ha);

        // 2. Dual 1P Value Head: [z_raw, pwin_logit]
        let mut v_raw = [0.0f32; 2];
        self.val_fc1.forward(&ws.ha, &mut ws.vh);
        gelu_in_place(&mut ws.vh);
        self.val_fc2.forward(&ws.vh, &mut v_raw);
        let val_z = v_raw[0].tanh();
        let val_pwin = fast_sigmoid(v_raw[1]);

        // 3. Action-FiLM + 4-Head Action-Set Self-Attention Policy Head
        let k = action_feats.len().min(MAX_CANDIDATE_ACTIONS);
        if k == 0 {
            return SoloNetEval {
                val_z,
                val_pwin,
                logits: Vec::new(),
                priors: Vec::new(),
            };
        }

        self.state_to_act.forward(&ws.ha, &mut ws.s_proj);
        self.act_fc1
            .forward_batch::<ACTION_DIM, SOLO_ACTION_HIDDEN_DIM>(
                &action_feats[..k],
                &mut ws.tokens[..k],
            );
        let skip_b = self.act_skip.b[0];
        let skip_w = &self.act_skip.w_t;
        for i in 0..k {
            ws.skip_logits[i] = skip_b + dot_f32(skip_w, &action_feats[i]);
        }
        self.finish_policy_from_tokens(k, val_z, val_pwin, rule_cache, ws)
    }

    fn finish_policy_from_tokens(
        &self,
        k: usize,
        val_z: f32,
        val_pwin: f32,
        rule_cache: &SoloRuleCache,
        ws: &mut SoloFastWorkspace,
    ) -> SoloNetEval {
        let act_film = &rule_cache.act_film;
        for i in 0..k {
            self.act_ln1.forward_in_place(&mut ws.tokens[i]);
            for j in 0..SOLO_ACTION_HIDDEN_DIM {
                let a_mod = ws.tokens[i][j] * (1.0 + act_film[j])
                    + act_film[SOLO_ACTION_HIDDEN_DIM + j];
                ws.tokens[i][j] = fast_gelu(ws.s_proj[j] + a_mod);
            }
        }

        for i in 0..k {
            self.attn_ln.forward_to(&ws.tokens[i], &mut ws.ln_tokens[i]);
        }
        self.attn_qkv
            .forward_batch::<SOLO_ACTION_HIDDEN_DIM, { SOLO_ACTION_HIDDEN_DIM * 3 }>(
                &ws.ln_tokens[..k],
                &mut ws.qkv_buf[..k],
            );

        let inv_sqrt_d = 1.0 / (SOLO_ATTN_HEAD_DIM as f32).sqrt();
        for i in 0..k {
            ws.attn_concat[i].fill(0.0);
            for h in 0..SOLO_ATTN_HEADS {
                let h_off = h * SOLO_ATTN_HEAD_DIM;
                let q = &ws.qkv_buf[i][h_off..h_off + SOLO_ATTN_HEAD_DIM];
                let mut smax = f32::NEG_INFINITY;
                for j in 0..k {
                    let k_vec = &ws.qkv_buf[j][SOLO_ACTION_HIDDEN_DIM + h_off
                        ..SOLO_ACTION_HIDDEN_DIM + h_off + SOLO_ATTN_HEAD_DIM];
                    let sc = dot_f32(q, k_vec) * inv_sqrt_d;
                    ws.scores[j] = sc;
                    if sc > smax {
                        smax = sc;
                    }
                }
                let mut ssum = 0.0f32;
                for j in 0..k {
                    let e = (ws.scores[j] - smax).exp();
                    ws.scores[j] = e;
                    ssum += e;
                }
                let inv_s = 1.0 / ssum.max(1e-12);
                let out_slice = &mut ws.attn_concat[i][h_off..h_off + SOLO_ATTN_HEAD_DIM];
                for j in 0..k {
                    let w = ws.scores[j] * inv_s;
                    let v_vec = &ws.qkv_buf[j][2 * SOLO_ACTION_HIDDEN_DIM + h_off
                        ..2 * SOLO_ACTION_HIDDEN_DIM + h_off + SOLO_ATTN_HEAD_DIM];
                    axpy_32(out_slice, v_vec, w);
                }
            }
        }

        self.attn_out
            .forward_batch::<SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM>(
                &ws.attn_concat[..k],
                &mut ws.attn_proj[..k],
            );
        for i in 0..k {
            for d in 0..SOLO_ACTION_HIDDEN_DIM {
                ws.tokens[i][d] += ws.attn_proj[i][d];
            }
            self.act_ffn_ln
                .forward_to(&ws.tokens[i], &mut ws.ln_tokens[i]);
        }

        self.act_ffn1
            .forward_batch::<SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM>(
                &ws.ln_tokens[..k],
                &mut ws.ffn_h[..k],
            );
        for i in 0..k {
            gelu_in_place(&mut ws.ffn_h[i]);
        }
        self.act_ffn2
            .forward_batch::<SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM>(
                &ws.ffn_h[..k],
                &mut ws.attn_proj[..k],
            );
        for i in 0..k {
            for d in 0..SOLO_ACTION_HIDDEN_DIM {
                ws.tokens[i][d] += ws.attn_proj[i][d];
            }
        }

        self.act_score
            .forward_batch::<SOLO_ACTION_HIDDEN_DIM, 64>(&ws.tokens[..k], &mut ws.score_h[..k]);
        let mut logits = Vec::with_capacity(k);
        let mut p_max = f32::NEG_INFINITY;
        let act_out_b = self.act_out.b[0];
        let act_out_w = &self.act_out.w_t;
        for i in 0..k {
            gelu_in_place(&mut ws.score_h[i]);
            let l = ws.skip_logits[i] + act_out_b + dot_f32(act_out_w, &ws.score_h[i]);
            if l > p_max {
                p_max = l;
            }
            logits.push(l);
        }

        let mut priors = Vec::with_capacity(k);
        let mut p_sum = 0.0f32;
        for &l in &logits {
            let e = (l - p_max).exp();
            priors.push(e);
            p_sum += e;
        }
        let inv_p = 1.0 / p_sum.max(1e-12);
        for p in &mut priors {
            *p *= inv_p;
        }

        SoloNetEval {
            val_z,
            val_pwin,
            logits,
            priors,
        }
    }

    /// Evaluates `(val_z, val_pwin, logits, priors)` for a single state and up to `64` actions.
    pub fn evaluate_with_logits(
        &self,
        input: &[f32; INPUT_DIM],
        action_feats: &[[f32; ACTION_DIM]],
    ) -> SoloNetEval {
        let mut rule_feat = [0.0f32; RULE_DIM];
        rule_feat.copy_from_slice(&input[0..RULE_DIM]);
        let rule_cache = self.prepare_rule_cache(&rule_feat);
        let mut ws = SoloFastWorkspace::new();
        self.evaluate_with_rule_cache_ws(input, action_feats, &rule_cache, &mut ws)
    }

    /// Serializes weights to compact `SLZ2` (`f16` matrices + `f32` biases/LayerNorms, ~1.65 MB).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(2 * 1024 * 1024);
        buf.extend_from_slice(SLZ2_MAGIC);
        buf.extend_from_slice(&(self.res_blocks.len() as u32).to_le_bytes());
        self.rule_fc1.write_bytes_f16(&mut buf);
        self.rule_fc2.write_bytes_f16(&mut buf);
        self.in_fc.write_bytes_f16(&mut buf);
        self.in_ln.write_bytes(&mut buf);
        for blk in &self.res_blocks {
            blk.write_bytes_f16(&mut buf);
        }
        self.trunk_ln.write_bytes(&mut buf);
        self.val_fc1.write_bytes_f16(&mut buf);
        self.val_fc2.write_bytes_f16(&mut buf);
        self.state_to_act.write_bytes_f16(&mut buf);
        self.act_fc1.write_bytes_f16(&mut buf);
        self.act_ln1.write_bytes(&mut buf);
        self.act_film_fc.write_bytes_f16(&mut buf);
        self.attn_ln.write_bytes(&mut buf);
        self.attn_qkv.write_bytes_f16(&mut buf);
        self.attn_out.write_bytes_f16(&mut buf);
        self.act_ffn_ln.write_bytes(&mut buf);
        self.act_ffn1.write_bytes_f16(&mut buf);
        self.act_ffn2.write_bytes_f16(&mut buf);
        self.act_score.write_bytes_f16(&mut buf);
        self.act_out.write_bytes_f16(&mut buf);
        self.act_skip.write_bytes_f16(&mut buf);
        buf
    }

    /// Deserializes a compact `SLZ2` checkpoint.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 8 {
            return Err("SLZ2 file too short".into());
        }
        if &bytes[0..4] != SLZ2_MAGIC {
            return Err(format!("invalid SLZ2 magic: {:?}", &bytes[0..4]));
        }
        let mut cursor = &bytes[4..];
        let num_blocks = read_u32(&mut cursor)? as usize;
        if num_blocks != SOLO_NUM_RES_BLOCKS {
            return Err(format!(
                "expected {SOLO_NUM_RES_BLOCKS} res blocks, got {num_blocks}"
            ));
        }
        let rule_fc1 = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let rule_fc2 = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let in_fc = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let in_ln = SoloFastLayerNorm::read_bytes(&mut cursor)?;
        let mut res_blocks = Vec::with_capacity(num_blocks);
        for _ in 0..num_blocks {
            res_blocks.push(SoloFastResBlock::read_bytes_f16(&mut cursor)?);
        }
        let trunk_ln = SoloFastLayerNorm::read_bytes(&mut cursor)?;
        let val_fc1 = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let val_fc2 = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let state_to_act = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let act_fc1 = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let act_ln1 = SoloFastLayerNorm::read_bytes(&mut cursor)?;
        let act_film_fc = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let attn_ln = SoloFastLayerNorm::read_bytes(&mut cursor)?;
        let attn_qkv = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let attn_out = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let act_ffn_ln = SoloFastLayerNorm::read_bytes(&mut cursor)?;
        let act_ffn1 = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let act_ffn2 = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let act_score = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let act_out = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        let act_skip = SoloFastLinear::read_bytes_f16(&mut cursor)?;
        if !cursor.is_empty() {
            return Err(format!("trailing bytes in SLZ2: {}", cursor.len()));
        }
        let check_lin = |name: &str, l: &SoloFastLinear, exp_in: usize, exp_out: usize| -> Result<(), String> {
            if l.in_dim != exp_in || l.out_dim != exp_out {
                return Err(format!(
                    "SLZ2 layer {name} dim mismatch: expected ({exp_in}, {exp_out}), got ({}, {})",
                    l.in_dim, l.out_dim
                ));
            }
            Ok(())
        };
        let check_ln = |name: &str, ln: &SoloFastLayerNorm, exp: usize| -> Result<(), String> {
            if ln.gamma.len() != exp || ln.beta.len() != exp {
                return Err(format!(
                    "SLZ2 layernorm {name} dim mismatch: expected {exp}, got {}",
                    ln.gamma.len()
                ));
            }
            Ok(())
        };
        check_lin("rule_fc1", &rule_fc1, RULE_DIM, SOLO_RULE_HIDDEN_DIM)?;
        check_lin("rule_fc2", &rule_fc2, SOLO_RULE_HIDDEN_DIM, SOLO_RULE_HIDDEN_DIM)?;
        check_lin("in_fc", &in_fc, INPUT_DIM, SOLO_HIDDEN_DIM)?;
        check_ln("in_ln", &in_ln, SOLO_HIDDEN_DIM)?;
        for (i, blk) in res_blocks.iter().enumerate() {
            check_ln(&format!("res[{i}].ln1"), &blk.ln1, SOLO_HIDDEN_DIM)?;
            check_lin(&format!("res[{i}].fc1"), &blk.fc1, SOLO_HIDDEN_DIM, SOLO_HIDDEN_DIM)?;
            check_ln(&format!("res[{i}].ln2"), &blk.ln2, SOLO_HIDDEN_DIM)?;
            check_lin(
                &format!("res[{i}].film_fc"),
                &blk.film_fc,
                SOLO_RULE_HIDDEN_DIM,
                SOLO_HIDDEN_DIM * 2,
            )?;
            check_lin(&format!("res[{i}].fc2"), &blk.fc2, SOLO_HIDDEN_DIM, SOLO_HIDDEN_DIM)?;
        }
        check_ln("trunk_ln", &trunk_ln, SOLO_HIDDEN_DIM)?;
        check_lin("val_fc1", &val_fc1, SOLO_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM)?;
        check_lin("val_fc2", &val_fc2, SOLO_ACTION_HIDDEN_DIM, 2)?;
        check_lin("state_to_act", &state_to_act, SOLO_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM)?;
        check_lin("act_fc1", &act_fc1, ACTION_DIM, SOLO_ACTION_HIDDEN_DIM)?;
        check_ln("act_ln1", &act_ln1, SOLO_ACTION_HIDDEN_DIM)?;
        check_lin(
            "act_film_fc",
            &act_film_fc,
            SOLO_RULE_HIDDEN_DIM,
            SOLO_ACTION_HIDDEN_DIM * 2,
        )?;
        check_ln("attn_ln", &attn_ln, SOLO_ACTION_HIDDEN_DIM)?;
        check_lin(
            "attn_qkv",
            &attn_qkv,
            SOLO_ACTION_HIDDEN_DIM,
            SOLO_ACTION_HIDDEN_DIM * 3,
        )?;
        check_lin("attn_out", &attn_out, SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM)?;
        check_ln("act_ffn_ln", &act_ffn_ln, SOLO_ACTION_HIDDEN_DIM)?;
        check_lin("act_ffn1", &act_ffn1, SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM)?;
        check_lin("act_ffn2", &act_ffn2, SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM)?;
        check_lin("act_score", &act_score, SOLO_ACTION_HIDDEN_DIM, 64)?;
        check_lin("act_out", &act_out, 64, 1)?;
        check_lin("act_skip", &act_skip, ACTION_DIM, 1)?;
        Ok(Self {
            rule_fc1,
            rule_fc2,
            in_fc,
            in_ln,
            res_blocks,
            trunk_ln,
            val_fc1,
            val_fc2,
            state_to_act,
            act_fc1,
            act_ln1,
            act_film_fc,
            attn_ln,
            attn_qkv,
            attn_out,
            act_ffn_ln,
            act_ffn1,
            act_ffn2,
            act_score,
            act_out,
            act_skip,
        })
    }

    /// Computes a Stochastic Weight Average (SWA) in `f32` across checkpoints from the same run.
    pub fn average(nets: &[&Self]) -> Result<Self, String> {
        let first = nets.first().ok_or_else(|| "cannot SWA average 0 nets".to_string())?;
        let n_blocks = first.res_blocks.len();
        for net in nets {
            if net.res_blocks.len() != n_blocks {
                return Err("SoloFastNet res_block count mismatch in SWA average".into());
            }
        }
        let avg_lin = |f: fn(&Self) -> &SoloFastLinear| -> Result<SoloFastLinear, String> {
            let v: Vec<&SoloFastLinear> = nets.iter().map(|n| f(n)).collect();
            SoloFastLinear::average(&v)
        };
        let avg_ln = |f: fn(&Self) -> &SoloFastLayerNorm| -> Result<SoloFastLayerNorm, String> {
            let v: Vec<&SoloFastLayerNorm> = nets.iter().map(|n| f(n)).collect();
            SoloFastLayerNorm::average(&v)
        };
        let mut res_blocks = Vec::with_capacity(n_blocks);
        for b in 0..n_blocks {
            let v: Vec<&SoloFastResBlock> = nets.iter().map(|n| &n.res_blocks[b]).collect();
            res_blocks.push(SoloFastResBlock::average(&v)?);
        }
        Ok(Self {
            rule_fc1: avg_lin(|n| &n.rule_fc1)?,
            rule_fc2: avg_lin(|n| &n.rule_fc2)?,
            in_fc: avg_lin(|n| &n.in_fc)?,
            in_ln: avg_ln(|n| &n.in_ln)?,
            res_blocks,
            trunk_ln: avg_ln(|n| &n.trunk_ln)?,
            val_fc1: avg_lin(|n| &n.val_fc1)?,
            val_fc2: avg_lin(|n| &n.val_fc2)?,
            state_to_act: avg_lin(|n| &n.state_to_act)?,
            act_fc1: avg_lin(|n| &n.act_fc1)?,
            act_ln1: avg_ln(|n| &n.act_ln1)?,
            act_film_fc: avg_lin(|n| &n.act_film_fc)?,
            attn_ln: avg_ln(|n| &n.attn_ln)?,
            attn_qkv: avg_lin(|n| &n.attn_qkv)?,
            attn_out: avg_lin(|n| &n.attn_out)?,
            act_ffn_ln: avg_ln(|n| &n.act_ffn_ln)?,
            act_ffn1: avg_lin(|n| &n.act_ffn1)?,
            act_ffn2: avg_lin(|n| &n.act_ffn2)?,
            act_score: avg_lin(|n| &n.act_score)?,
            act_out: avg_lin(|n| &n.act_out)?,
            act_skip: avg_lin(|n| &n.act_skip)?,
        })
    }
}

fn read_u32(cursor: &mut &[u8]) -> Result<u32, String> {
    if cursor.len() < 4 {
        return Err("unexpected EOF reading u32".into());
    }
    let val = u32::from_le_bytes([cursor[0], cursor[1], cursor[2], cursor[3]]);
    *cursor = &cursor[4..];
    Ok(val)
}

fn read_f32(cursor: &mut &[u8]) -> Result<f32, String> {
    Ok(f32::from_bits(read_u32(cursor)?))
}

fn read_f32_vec(cursor: &mut &[u8], len: usize) -> Result<Vec<f32>, String> {
    let bytes_needed = len
        .checked_mul(4)
        .ok_or_else(|| "f32 vec byte size overflow".to_string())?;
    if cursor.len() < bytes_needed {
        return Err("unexpected EOF reading f32 vec".into());
    }
    let mut out = Vec::with_capacity(len);
    for &chunk in cursor[..bytes_needed].as_chunks::<4>().0 {
        out.push(f32::from_bits(u32::from_le_bytes(chunk)));
    }
    *cursor = &cursor[bytes_needed..];
    Ok(out)
}

fn read_f16_vec(cursor: &mut &[u8], len: usize) -> Result<Vec<f32>, String> {
    let bytes_needed = len
        .checked_mul(2)
        .ok_or_else(|| "f16 vec byte size overflow".to_string())?;
    if cursor.len() < bytes_needed {
        return Err("unexpected EOF reading f16 vec".into());
    }
    let mut out = Vec::with_capacity(len);
    for &chunk in cursor[..bytes_needed].as_chunks::<2>().0 {
        out.push(f16_to_f32(u16::from_le_bytes(chunk)));
    }
    *cursor = &cursor[bytes_needed..];
    Ok(out)
}
