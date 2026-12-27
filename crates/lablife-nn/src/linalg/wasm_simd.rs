#![allow(clippy::needless_range_loop)]

use core::arch::wasm32::{
    f32x4_add, f32x4_extract_lane, f32x4_mul, f32x4_splat, i32x4_shuffle, v128, v128_load,
    v128_store,
};

#[inline]
#[allow(clippy::cast_ptr_alignment)]
unsafe fn load_f32x4(ptr: *const f32) -> v128 {
    // SAFETY: Caller guarantees at least 4 readable `f32` elements at `ptr`; WebAssembly
    // `v128.load` supports arbitrary byte alignment.
    unsafe { v128_load(ptr.cast::<v128>()) }
}

#[inline]
#[allow(clippy::cast_ptr_alignment)]
unsafe fn store_f32x4(ptr: *mut f32, val: v128) {
    // SAFETY: Caller guarantees at least 4 writable `f32` elements at `ptr`; WebAssembly
    // `v128.store` supports arbitrary byte alignment.
    unsafe { v128_store(ptr.cast::<v128>(), val) }
}

#[inline]
fn hsum_f32x4(v: v128) -> f32 {
    let hi = i32x4_shuffle::<2, 3, 0, 1>(v, v);
    let sum2 = f32x4_add(v, hi);
    let hi2 = i32x4_shuffle::<1, 0, 3, 2>(sum2, sum2);
    f32x4_extract_lane::<0>(f32x4_add(sum2, hi2))
}

#[inline]
pub(super) unsafe fn dot_f32_wasm_simd(a: &[f32], b: &[f32]) -> f32 {
    debug_assert_eq!(a.len(), b.len());
    let len = a.len();
    let pa = a.as_ptr();
    let pb = b.as_ptr();
    let zero = f32x4_splat(0.0);
    let mut acc0 = zero;
    let mut acc1 = zero;
    let mut acc2 = zero;
    let mut acc3 = zero;
    let mut i = 0usize;
    while i + 16 <= len {
        // SAFETY: `i + 16 <= len` guarantees all 4-lane loads from `pa` and `pb` are in bounds.
        unsafe {
            acc0 = f32x4_add(
                acc0,
                f32x4_mul(load_f32x4(pa.add(i)), load_f32x4(pb.add(i))),
            );
            acc1 = f32x4_add(
                acc1,
                f32x4_mul(load_f32x4(pa.add(i + 4)), load_f32x4(pb.add(i + 4))),
            );
            acc2 = f32x4_add(
                acc2,
                f32x4_mul(load_f32x4(pa.add(i + 8)), load_f32x4(pb.add(i + 8))),
            );
            acc3 = f32x4_add(
                acc3,
                f32x4_mul(load_f32x4(pa.add(i + 12)), load_f32x4(pb.add(i + 12))),
            );
        }
        i += 16;
    }
    while i + 4 <= len {
        // SAFETY: `i + 4 <= len` guarantees 4-lane loads from `pa` and `pb` are in bounds.
        unsafe {
            acc0 = f32x4_add(
                acc0,
                f32x4_mul(load_f32x4(pa.add(i)), load_f32x4(pb.add(i))),
            );
        }
        i += 4;
    }
    let sum_v = f32x4_add(f32x4_add(acc0, acc1), f32x4_add(acc2, acc3));
    let mut total = hsum_f32x4(sum_v);
    while i < len {
        // SAFETY: `i < len` guarantees `pa.add(i)` and `pb.add(i)` are in bounds.
        unsafe {
            total += *pa.add(i) * *pb.add(i);
        }
        i += 1;
    }
    total
}

#[inline]
pub(super) unsafe fn axpy_32_wasm_simd(dst: &mut [f32], src: &[f32], w: f32) {
    debug_assert_eq!(dst.len(), 32);
    debug_assert_eq!(src.len(), 32);
    let vw = f32x4_splat(w);
    let pd = dst.as_mut_ptr();
    let ps = src.as_ptr();
    for off in [0usize, 4, 8, 12, 16, 20, 24, 28] {
        // SAFETY: Both slices have length 32 and `off + 4 <= 32`.
        unsafe {
            let d = load_f32x4(pd.add(off));
            let s = load_f32x4(ps.add(off));
            store_f32x4(pd.add(off), f32x4_add(d, f32x4_mul(vw, s)));
        }
    }
}

#[inline]
pub(super) unsafe fn matvec_4rows_wasm_simd(
    w_t: &[f32],
    b: &[f32],
    x: &[f32],
    out: &mut [f32],
    in_dim: usize,
    out_dim: usize,
) {
    debug_assert_eq!(x.len(), in_dim);
    debug_assert_eq!(out.len(), out_dim);
    debug_assert!(b.len() >= out_dim);
    debug_assert!(w_t.len() >= out_dim.saturating_mul(in_dim));
    let px = x.as_ptr();
    let pw = w_t.as_ptr();
    let zero = f32x4_splat(0.0);
    let mut o = 0usize;
    while o + 4 <= out_dim {
        // SAFETY: `o + 4 <= out_dim` and `w_t.len() >= out_dim * in_dim`, so all 4 row starts are in bounds.
        let (r0, r1, r2, r3) = unsafe {
            (
                pw.add(o * in_dim),
                pw.add((o + 1) * in_dim),
                pw.add((o + 2) * in_dim),
                pw.add((o + 3) * in_dim),
            )
        };
        let mut a0 = zero;
        let mut a1 = zero;
        let mut a2 = zero;
        let mut a3 = zero;
        let mut i = 0usize;
        while i + 4 <= in_dim {
            // SAFETY: `i + 4 <= in_dim` guarantees all 4-lane loads from `px` and `r0..r3` are in bounds.
            unsafe {
                let vx = load_f32x4(px.add(i));
                a0 = f32x4_add(a0, f32x4_mul(load_f32x4(r0.add(i)), vx));
                a1 = f32x4_add(a1, f32x4_mul(load_f32x4(r1.add(i)), vx));
                a2 = f32x4_add(a2, f32x4_mul(load_f32x4(r2.add(i)), vx));
                a3 = f32x4_add(a3, f32x4_mul(load_f32x4(r3.add(i)), vx));
            }
            i += 4;
        }
        let mut s0 = b[o] + hsum_f32x4(a0);
        let mut s1 = b[o + 1] + hsum_f32x4(a1);
        let mut s2 = b[o + 2] + hsum_f32x4(a2);
        let mut s3 = b[o + 3] + hsum_f32x4(a3);
        while i < in_dim {
            // SAFETY: `i < in_dim` guarantees all scalar tail reads are in bounds.
            unsafe {
                let xi = *px.add(i);
                s0 += *r0.add(i) * xi;
                s1 += *r1.add(i) * xi;
                s2 += *r2.add(i) * xi;
                s3 += *r3.add(i) * xi;
            }
            i += 1;
        }
        out[o] = s0;
        out[o + 1] = s1;
        out[o + 2] = s2;
        out[o + 3] = s3;
        o += 4;
    }
    while o < out_dim {
        let row = &w_t[o * in_dim..(o + 1) * in_dim];
        // SAFETY: `row.len() == in_dim == x.len()`.
        out[o] = b[o] + unsafe { dot_f32_wasm_simd(row, x) };
        o += 1;
    }
}

#[inline]
pub(super) unsafe fn sgemm_4row_wasm_simd<const IN: usize, const OUT: usize>(
    xs: &[[f32; IN]],
    w_t: &[f32],
    b: &[f32],
    outs: &mut [[f32; OUT]],
) {
    debug_assert!(b.len() >= OUT);
    debug_assert!(w_t.len() >= OUT.saturating_mul(IN));
    let k = xs.len();
    debug_assert!(outs.len() >= k);
    let pw = w_t.as_ptr();
    let zero = f32x4_splat(0.0);
    let mut o = 0usize;
    // 4-row x 2-token micro-kernel: halves weight loads across batched tokens/leaves.
    while o + 4 <= OUT {
        // SAFETY: `o + 4 <= OUT` and `w_t.len() >= OUT * IN`.
        let (r0, r1, r2, r3) = unsafe {
            (
                pw.add(o * IN),
                pw.add((o + 1) * IN),
                pw.add((o + 2) * IN),
                pw.add((o + 3) * IN),
            )
        };
        let (b0, b1, b2, b3) = (b[o], b[o + 1], b[o + 2], b[o + 3]);
        let mut t = 0usize;
        while t + 2 <= k {
            let px0 = xs[t].as_ptr();
            let px1 = xs[t + 1].as_ptr();
            let (mut a00, mut a10, mut a20, mut a30) = (zero, zero, zero, zero);
            let (mut a01, mut a11, mut a21, mut a31) = (zero, zero, zero, zero);
            let mut i = 0usize;
            while i + 4 <= IN {
                // SAFETY: `i + 4 <= IN` guarantees all 4-lane loads from `px0`, `px1`, `r0..r3` are in bounds.
                unsafe {
                    let vx0 = load_f32x4(px0.add(i));
                    let vx1 = load_f32x4(px1.add(i));
                    let w0 = load_f32x4(r0.add(i));
                    let w1 = load_f32x4(r1.add(i));
                    let w2 = load_f32x4(r2.add(i));
                    let w3 = load_f32x4(r3.add(i));
                    a00 = f32x4_add(a00, f32x4_mul(w0, vx0));
                    a10 = f32x4_add(a10, f32x4_mul(w1, vx0));
                    a20 = f32x4_add(a20, f32x4_mul(w2, vx0));
                    a30 = f32x4_add(a30, f32x4_mul(w3, vx0));
                    a01 = f32x4_add(a01, f32x4_mul(w0, vx1));
                    a11 = f32x4_add(a11, f32x4_mul(w1, vx1));
                    a21 = f32x4_add(a21, f32x4_mul(w2, vx1));
                    a31 = f32x4_add(a31, f32x4_mul(w3, vx1));
                }
                i += 4;
            }
            let (mut s00, mut s10, mut s20, mut s30) = (
                hsum_f32x4(a00),
                hsum_f32x4(a10),
                hsum_f32x4(a20),
                hsum_f32x4(a30),
            );
            let (mut s01, mut s11, mut s21, mut s31) = (
                hsum_f32x4(a01),
                hsum_f32x4(a11),
                hsum_f32x4(a21),
                hsum_f32x4(a31),
            );
            while i < IN {
                // SAFETY: `i < IN` guarantees all scalar tail reads are in bounds.
                unsafe {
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
                }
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
                // SAFETY: `i + 4 <= IN` guarantees all 4-lane loads are in bounds.
                unsafe {
                    let vx = load_f32x4(px.add(i));
                    a0 = f32x4_add(a0, f32x4_mul(load_f32x4(r0.add(i)), vx));
                    a1 = f32x4_add(a1, f32x4_mul(load_f32x4(r1.add(i)), vx));
                    a2 = f32x4_add(a2, f32x4_mul(load_f32x4(r2.add(i)), vx));
                    a3 = f32x4_add(a3, f32x4_mul(load_f32x4(r3.add(i)), vx));
                }
                i += 4;
            }
            let (mut s0, mut s1, mut s2, mut s3) = (
                hsum_f32x4(a0),
                hsum_f32x4(a1),
                hsum_f32x4(a2),
                hsum_f32x4(a3),
            );
            while i < IN {
                // SAFETY: `i < IN` guarantees all scalar tail reads are in bounds.
                unsafe {
                    let xv = *px.add(i);
                    s0 += *r0.add(i) * xv;
                    s1 += *r1.add(i) * xv;
                    s2 += *r2.add(i) * xv;
                    s3 += *r3.add(i) * xv;
                }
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
            // SAFETY: `row.len() == IN == xs[t].len()`.
            outs[t][o] = bo + unsafe { dot_f32_wasm_simd(row, &xs[t]) };
        }
        o += 1;
    }
}
