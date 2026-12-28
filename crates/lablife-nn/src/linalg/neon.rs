#![allow(clippy::needless_range_loop)]

#[inline]
pub(super) unsafe fn dot_f32_neon(a: &[f32], b: &[f32]) -> f32 {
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

#[inline]
pub(super) unsafe fn matvec_4rows_neon(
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

/// 4-row x 2-token register-tiled NEON `sgemm_batch` micro-kernel (`outs[t] = w_t * xs[t] + b`).
/// Halves weight memory reads vs naive per-token `matvec` loops while keeping 8 independent NEON
/// FMA accumulators saturated across `i += 4`.
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
#[inline]
pub(super) unsafe fn sgemm_batch_neon<const IN: usize, const OUT: usize>(
    w_t: &[f32],
    b: &[f32],
    xs: &[[f32; IN]],
    outs: &mut [[f32; OUT]],
) {
    use std::arch::aarch64::{vaddvq_f32, vdupq_n_f32, vfmaq_f32, vld1q_f32};
    debug_assert!(b.len() >= OUT);
    debug_assert!(w_t.len() >= OUT.saturating_mul(IN));
    let k = xs.len();
    debug_assert!(outs.len() >= k);
    unsafe {
        let pw = w_t.as_ptr();
        let zero = vdupq_n_f32(0.0);
        let mut o = 0usize;
        while o + 4 <= OUT {
            let r0 = pw.add(o * IN);
            let r1 = pw.add((o + 1) * IN);
            let r2 = pw.add((o + 2) * IN);
            let r3 = pw.add((o + 3) * IN);
            let (b0, b1, b2, b3) = (b[o], b[o + 1], b[o + 2], b[o + 3]);
            let mut t = 0usize;
            while t + 2 <= k {
                let px0 = xs[t].as_ptr();
                let px1 = xs[t + 1].as_ptr();
                let (mut a00, mut a10, mut a20, mut a30) = (zero, zero, zero, zero);
                let (mut a01, mut a11, mut a21, mut a31) = (zero, zero, zero, zero);
                let mut i = 0usize;
                while i + 4 <= IN {
                    let vx0 = vld1q_f32(px0.add(i));
                    let vx1 = vld1q_f32(px1.add(i));
                    let w0 = vld1q_f32(r0.add(i));
                    let w1 = vld1q_f32(r1.add(i));
                    let w2 = vld1q_f32(r2.add(i));
                    let w3 = vld1q_f32(r3.add(i));
                    a00 = vfmaq_f32(a00, w0, vx0);
                    a10 = vfmaq_f32(a10, w1, vx0);
                    a20 = vfmaq_f32(a20, w2, vx0);
                    a30 = vfmaq_f32(a30, w3, vx0);
                    a01 = vfmaq_f32(a01, w0, vx1);
                    a11 = vfmaq_f32(a11, w1, vx1);
                    a21 = vfmaq_f32(a21, w2, vx1);
                    a31 = vfmaq_f32(a31, w3, vx1);
                    i += 4;
                }
                let (mut s00, mut s10, mut s20, mut s30) = (
                    vaddvq_f32(a00),
                    vaddvq_f32(a10),
                    vaddvq_f32(a20),
                    vaddvq_f32(a30),
                );
                let (mut s01, mut s11, mut s21, mut s31) = (
                    vaddvq_f32(a01),
                    vaddvq_f32(a11),
                    vaddvq_f32(a21),
                    vaddvq_f32(a31),
                );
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
                let (mut a0, mut a1, mut a2, mut a3) = (zero, zero, zero, zero);
                let mut i = 0usize;
                while i + 4 <= IN {
                    let vx = vld1q_f32(px.add(i));
                    a0 = vfmaq_f32(a0, vld1q_f32(r0.add(i)), vx);
                    a1 = vfmaq_f32(a1, vld1q_f32(r1.add(i)), vx);
                    a2 = vfmaq_f32(a2, vld1q_f32(r2.add(i)), vx);
                    a3 = vfmaq_f32(a3, vld1q_f32(r3.add(i)), vx);
                    i += 4;
                }
                let (mut s0, mut s1, mut s2, mut s3) = (
                    vaddvq_f32(a0),
                    vaddvq_f32(a1),
                    vaddvq_f32(a2),
                    vaddvq_f32(a3),
                );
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
                outs[t][o] = bo + dot_f32_neon(row, &xs[t]);
            }
            o += 1;
        }
    }
}

#[inline]
pub(super) unsafe fn axpy_32_neon(dst: &mut [f32], src: &[f32], w: f32) {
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

#[cfg(all(test, target_arch = "aarch64", target_feature = "neon"))]
mod tests {
    use super::{matvec_4rows_neon, sgemm_batch_neon};
    use crate::layers::FastLinear;
    use crate::linalg::{dot_f32_scalar, matvec, sgemm_batch};

    fn verify_sgemm_neon_shape<const IN: usize, const OUT: usize>(k: usize, seed: u64) {
        let mut lin = FastLinear::xavier_deterministic(IN, OUT, seed);
        for (o, b) in lin.b.iter_mut().enumerate().take(OUT) {
            *b = ((o as f32) * 0.21 + (seed as f32) * 0.03).sin() * 0.35;
        }
        let xs: Vec<[f32; IN]> = (0..k)
            .map(|r| core::array::from_fn(|c| (((r * 29 + c * 11 + 5) as f32) * 0.083).sin()))
            .collect();
        let mut neon_out = vec![[0.0f32; OUT]; k];
        // SAFETY: buffer sizes match IN/OUT/k.
        unsafe {
            sgemm_batch_neon::<IN, OUT>(&lin.w_t, &lin.b, &xs, &mut neon_out);
        }

        for (r, x) in xs.iter().enumerate() {
            let mut mv_out = [0.0f32; OUT];
            // SAFETY: buffer sizes match IN/OUT.
            unsafe {
                matvec_4rows_neon(&lin.w_t, &lin.b, x, &mut mv_out, IN, OUT);
            }
            for o in 0..OUT {
                let row = &lin.w_t[o * IN..(o + 1) * IN];
                let expected = lin.b[o] + dot_f32_scalar(row, x);
                assert!(
                    (neon_out[r][o] - expected).abs() < 1e-4,
                    "sgemm_batch_neon parity failed IN={IN} OUT={OUT} k={k} r={r} o={o}: {} vs {expected}",
                    neon_out[r][o]
                );
                assert!(
                    (mv_out[o] - expected).abs() < 1e-4,
                    "matvec_4rows_neon parity failed IN={IN} OUT={OUT} r={r} o={o}: {} vs {expected}",
                    mv_out[o]
                );
            }
        }
    }

    #[test]
    fn sgemm_batch_neon_matches_scalar_across_odd_and_even_shapes() {
        for k in [0usize, 1, 2, 3, 5, 8, 17] {
            verify_sgemm_neon_shape::<19, 1>(k, 101);
            verify_sgemm_neon_shape::<19, 7>(k, 102);
            verify_sgemm_neon_shape::<35, 13>(k, 103);
            verify_sgemm_neon_shape::<64, 6>(k, 104);
            verify_sgemm_neon_shape::<67, 16>(k, 105);
            verify_sgemm_neon_shape::<128, 64>(k, 106);
            verify_sgemm_neon_shape::<128, 128>(k, 107);
        }
    }

    #[test]
    #[ignore = "m3-mp perf benchmark: NEON sgemm_batch vs naive matvec loop and macOS tiny matvec"]
    fn bench_m3_neon_sgemm_and_tiny_matvec() {
        use std::hint::black_box;
        use std::time::Instant;

        fn bench_sgemm<const IN: usize, const OUT: usize>(k: usize, iters: usize) {
            let lin = FastLinear::xavier_deterministic(IN, OUT, 42);
            let xs: Vec<[f32; IN]> = (0..k)
                .map(|r| core::array::from_fn(|c| (((r * 13 + c * 7) as f32) * 0.05).sin()))
                .collect();
            let mut out_neon = vec![[0.0f32; OUT]; k];
            let mut out_naive = vec![[0.0f32; OUT]; k];
            let mut out_blas = vec![[0.0f32; OUT]; k];

            for _ in 0..20 {
                unsafe {
                    sgemm_batch_neon::<IN, OUT>(&lin.w_t, &lin.b, &xs, &mut out_neon);
                    for t in 0..k {
                        matvec_4rows_neon(&lin.w_t, &lin.b, &xs[t], &mut out_naive[t], IN, OUT);
                    }
                }
                sgemm_batch::<IN, OUT>(&lin.w_t, &lin.b, &xs, &mut out_blas);
            }

            let t0 = Instant::now();
            for _ in 0..iters {
                unsafe {
                    sgemm_batch_neon::<IN, OUT>(
                        black_box(&lin.w_t),
                        black_box(&lin.b),
                        black_box(&xs),
                        black_box(&mut out_neon),
                    );
                }
            }
            let us_neon = t0.elapsed().as_secs_f64() * 1e6 / (iters as f64);

            let t1 = Instant::now();
            for _ in 0..iters {
                unsafe {
                    for t in 0..k {
                        matvec_4rows_neon(
                            black_box(&lin.w_t),
                            black_box(&lin.b),
                            black_box(&xs[t]),
                            black_box(&mut out_naive[t]),
                            IN,
                            OUT,
                        );
                    }
                }
            }
            let us_naive = t1.elapsed().as_secs_f64() * 1e6 / (iters as f64);

            let t2 = Instant::now();
            for _ in 0..iters {
                sgemm_batch::<IN, OUT>(
                    black_box(&lin.w_t),
                    black_box(&lin.b),
                    black_box(&xs),
                    black_box(&mut out_blas),
                );
            }
            let us_blas = t2.elapsed().as_secs_f64() * 1e6 / (iters as f64);

            eprintln!(
                "[bench-nn] sgemm ({IN:3}->{OUT:4}, k={k:2}): neon_4x2={us_neon:6.2} us | naive_matvec={us_naive:6.2} us ({:.2}x) | cblas={us_blas:6.2} us",
                us_naive / us_neon
            );
        }

        bench_sgemm::<128, 128>(16, 2000);
        bench_sgemm::<128, 128>(48, 1000);
        bench_sgemm::<128, 384>(16, 1000);
        bench_sgemm::<128, 384>(48, 500);
        bench_sgemm::<128, 64>(48, 1000);
        bench_sgemm::<512, 512>(4, 500);
        bench_sgemm::<512, 512>(8, 500);

        // Empirical tiny matvec benchmark on macOS: NEON vs Accelerate cblas_sgemv
        for &(in_dim, out_dim) in &[
            (64usize, 1usize),
            (112, 1),
            (128, 2),
            (128, 6),
            (128, 8),
            (128, 16),
            (512, 8),
            (512, 16),
            (512, 128),
        ] {
            let lin = FastLinear::xavier_deterministic(in_dim, out_dim, 77);
            let x: Vec<f32> = (0..in_dim).map(|i| ((i as f32) * 0.13).sin()).collect();
            let mut out_a = vec![0.0f32; out_dim];
            let mut out_b = vec![0.0f32; out_dim];
            let iters = 50_000usize;
            for _ in 0..500 {
                unsafe {
                    matvec_4rows_neon(&lin.w_t, &lin.b, &x, &mut out_a, in_dim, out_dim);
                }
                matvec(&lin.w_t, &lin.b, &x, &mut out_b, in_dim, out_dim);
            }
            let t0 = Instant::now();
            for _ in 0..iters {
                unsafe {
                    matvec_4rows_neon(
                        black_box(&lin.w_t),
                        black_box(&lin.b),
                        black_box(&x),
                        black_box(&mut out_a),
                        in_dim,
                        out_dim,
                    );
                }
            }
            let ns_neon = t0.elapsed().as_secs_f64() * 1e9 / (iters as f64);

            let t1 = Instant::now();
            for _ in 0..iters {
                matvec(
                    black_box(&lin.w_t),
                    black_box(&lin.b),
                    black_box(&x),
                    black_box(&mut out_b),
                    in_dim,
                    out_dim,
                );
            }
            let ns_cur = t1.elapsed().as_secs_f64() * 1e9 / (iters as f64);
            eprintln!(
                "[bench-nn] matvec ({in_dim:3}->{out_dim:3}): neon={ns_neon:7.1} ns | current_matvec={ns_cur:7.1} ns ({:.2}x)",
                ns_cur / ns_neon
            );
        }
    }
}
