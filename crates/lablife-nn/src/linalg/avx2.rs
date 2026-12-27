#![allow(clippy::needless_range_loop)]

#[inline]
pub(super) fn has_avx2_fma() -> bool {
    static DETECTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DETECTED.get_or_init(|| {
        std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
    })
}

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

#[target_feature(enable = "avx2,fma")]
pub(super) unsafe fn dot_f32_avx2_fma(a: &[f32], b: &[f32]) -> f32 {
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

#[target_feature(enable = "avx2,fma")]
pub(super) unsafe fn matvec_4row_avx2_fma(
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

#[target_feature(enable = "avx2,fma")]
pub(super) unsafe fn sgemm_4row_avx2_fma<const IN: usize, const OUT: usize>(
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

#[target_feature(enable = "avx2,fma")]
pub(super) unsafe fn axpy_32_avx2_fma(dst: &mut [f32], src: &[f32], w: f32) {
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
