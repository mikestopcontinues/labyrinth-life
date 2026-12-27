#![allow(clippy::needless_range_loop)]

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
        // 4-row x 2-token AVX2+FMA micro-kernel (8 YMM accumulators, cuts L1/L2 weight reads 2x).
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

#[cfg(all(target_arch = "aarch64", not(target_os = "macos")))]
#[inline]
unsafe fn matvec_4rows_neon(
    w_t: &[f32],
    b: &[f32],
    x: &[f32],
    out: &mut [f32],
    in_dim: usize,
    out_dim: usize,
) {
    use std::arch::aarch64::{vaddvq_f32, vdupq_n_f32, vfmaq_f32, vld1q_f32};
    unsafe {
        let px = x.as_ptr();
        let pw = w_t.as_ptr();
        let mut o = 0usize;
        while o + 4 <= out_dim {
            let r0 = pw.add(o * in_dim);
            let r1 = pw.add((o + 1) * in_dim);
            let r2 = pw.add((o + 2) * in_dim);
            let r3 = pw.add((o + 3) * in_dim);
            let mut a0 = vdupq_n_f32(0.0);
            let mut a1 = vdupq_n_f32(0.0);
            let mut a2 = vdupq_n_f32(0.0);
            let mut a3 = vdupq_n_f32(0.0);
            let mut i = 0usize;
            while i + 4 <= in_dim {
                let xv0 = vld1q_f32(px.add(i));
                a0 = vfmaq_f32(a0, vld1q_f32(r0.add(i)), xv0);
                a1 = vfmaq_f32(a1, vld1q_f32(r1.add(i)), xv0);
                a2 = vfmaq_f32(a2, vld1q_f32(r2.add(i)), xv0);
                a3 = vfmaq_f32(a3, vld1q_f32(r3.add(i)), xv0);
                i += 4;
            }
            let mut s0 = b[o] + vaddvq_f32(a0);
            let mut s1 = b[o + 1] + vaddvq_f32(a1);
            let mut s2 = b[o + 2] + vaddvq_f32(a2);
            let mut s3 = b[o + 3] + vaddvq_f32(a3);
            while i < in_dim {
                let xi = *px.add(i);
                s0 += *r0.add(i) * xi;
                s1 += *r1.add(i) * xi;
                s2 += *r2.add(i) * xi;
                s3 += *r3.add(i) * xi;
                i += 1;
            }
            out[o] = s0;
            out[o + 1] = s1;
            out[o + 2] = s2;
            out[o + 3] = s3;
            o += 4;
        }
        while o < out_dim {
            out[o] = b[o] + dot_f32_neon(&w_t[o * in_dim..(o + 1) * in_dim], x);
            o += 1;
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

/// 8-wide portable scalar dot product (used on WASM and as reference baseline in tests).
#[inline]
pub fn dot_f32_scalar(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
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

/// Hardware-accelerated `f32` dot product: ARM64 NEON, `x86_64` AVX2+FMA, or 8-wide scalar fallback.
#[inline]
pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is mandatory on all aarch64 targets and lengths match.
        unsafe { dot_f32_neon(a, b) }
    }
    #[cfg(target_arch = "x86_64")]
    {
        if has_avx2_fma() {
            // SAFETY: runtime-checked AVX2+FMA and lengths match.
            return unsafe { dot_f32_avx2_fma(a, b) };
        }
        dot_f32_scalar(a, b)
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        dot_f32_scalar(a, b)
    }
}

/// Hardware-accelerated 32-element fused `dst[i] += w * src[i]` (used in 32-dim attention heads).
#[inline]
pub fn axpy_32(dst: &mut [f32], src: &[f32], w: f32) {
    assert_eq!(dst.len(), 32);
    assert_eq!(src.len(), 32);
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is mandatory on aarch64 and both slices have exact length 32.
        unsafe {
            axpy_32_neon(dst, src, w);
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        if has_avx2_fma() {
            // SAFETY: runtime-checked AVX2+FMA and both slices have exact length 32.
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

/// Hardware-accelerated matrix-vector product `out = w_t * x + b` (`w_t` laid out `[out_dim, in_dim]`).
#[inline]
pub fn matvec(
    w_t: &[f32],
    b: &[f32],
    x: &[f32],
    out: &mut [f32],
    in_dim: usize,
    out_dim: usize,
) {
    assert_eq!(x.len(), in_dim);
    assert_eq!(out.len(), out_dim);
    assert!(b.len() >= out_dim);
    assert!(w_t.len() >= out_dim.saturating_mul(in_dim));
    #[cfg(target_os = "macos")]
    {
        out.copy_from_slice(&b[..out_dim]);
        // SAFETY: Buffer lengths checked above for `[out_dim, in_dim] * [in_dim] + [out_dim]`.
        unsafe {
            cblas_sgemv(
                CBLAS_ROW_MAJOR,
                CBLAS_NO_TRANS,
                out_dim as i32,
                in_dim as i32,
                1.0,
                w_t.as_ptr(),
                in_dim as i32,
                x.as_ptr(),
                1,
                1.0,
                out.as_mut_ptr(),
                1,
            );
        }
    }
    #[cfg(all(target_arch = "aarch64", not(target_os = "macos")))]
    {
        // SAFETY: NEON is mandatory on aarch64 and buffer lengths are validated above.
        unsafe {
            matvec_4rows_neon(w_t, b, x, out, in_dim, out_dim);
        }
    }
    #[cfg(all(not(target_arch = "aarch64"), not(target_os = "macos")))]
    {
        #[cfg(target_arch = "x86_64")]
        if has_avx2_fma() {
            // SAFETY: runtime-checked AVX2+FMA and buffer lengths validated above.
            unsafe {
                matvec_4row_avx2_fma(w_t, b, x, out, in_dim, out_dim);
            }
            return;
        }
        for o in 0..out_dim {
            let row = &w_t[o * in_dim..(o + 1) * in_dim];
            out[o] = b[o] + dot_f32(row, x);
        }
    }
}

/// Hardware-accelerated batched GEMM `outs[k] = w_t * xs[k] + b` across `K` tokens.
#[inline]
pub fn sgemm_batch<const IN: usize, const OUT: usize>(
    w_t: &[f32],
    b: &[f32],
    xs: &[[f32; IN]],
    outs: &mut [[f32; OUT]],
) {
    assert!(b.len() >= OUT);
    assert!(w_t.len() >= OUT.saturating_mul(IN));
    let k = xs.len();
    assert!(outs.len() >= k);
    if k == 0 {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        for row in outs.iter_mut().take(k) {
            row.copy_from_slice(&b[..OUT]);
        }
        // SAFETY: Buffer lengths checked above for `[k, IN] * [OUT, IN]^T + [OUT]`.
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
                w_t.as_ptr(),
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
            // SAFETY: runtime-checked AVX2+FMA and buffer lengths validated above.
            unsafe {
                sgemm_4row_avx2_fma::<IN, OUT>(xs, w_t, b, &mut outs[..k]);
            }
            return;
        }
        for t in 0..k {
            matvec(w_t, b, &xs[t], &mut outs[t], IN, OUT);
        }
    }
}

/// Fast Abramowitz–Stegun `erf` approximation of `GELU(x)`.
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

/// Numerically stable sigmoid `1 / (1 + exp(-x))`.
#[inline]
pub fn fast_sigmoid(x: f32) -> f32 {
    if x >= 0.0 {
        1.0 / (1.0 + (-x).exp())
    } else {
        let e = x.exp();
        e / (1.0 + e)
    }
}

/// Numerically stable in-place softmax over a slice (uniform fallback on non-finite logits).
#[inline]
pub fn softmax_in_place(vals: &mut [f32]) {
    if vals.is_empty() {
        return;
    }
    let max_v = vals.iter().copied().fold(f32::NEG_INFINITY, |a, b| if b > a { b } else { a });
    if !max_v.is_finite() {
        vals.fill(1.0 / (vals.len() as f32));
        return;
    }
    let mut sum = 0.0f32;
    for v in vals.iter_mut() {
        *v = if v.is_finite() { (*v - max_v).exp() } else { 0.0 };
        sum += *v;
    }
    if !sum.is_finite() || sum <= 0.0 {
        vals.fill(1.0 / (vals.len() as f32));
        return;
    }
    let inv = 1.0 / sum;
    for v in vals.iter_mut() { *v *= inv; }
}

/// Numerically stable softmax returning a new `Vec<f32>`.
#[inline]
pub fn softmax_from_logits(logits: &[f32]) -> Vec<f32> {
    let mut out = logits.to_vec();
    softmax_in_place(&mut out);
    out
}
