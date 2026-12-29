#![allow(clippy::needless_range_loop)]

#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
mod wasm_simd;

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

/// Hardware-accelerated `f32` dot product: ARM64 NEON, `x86_64` AVX2+FMA, WASM `simd128`, or 8-wide scalar fallback.
#[inline]
pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is mandatory on all aarch64 targets and lengths match.
        unsafe { neon::dot_f32_neon(a, b) }
    }
    #[cfg(target_arch = "x86_64")]
    {
        if avx2::has_avx2_fma() {
            // SAFETY: runtime-checked AVX2+FMA and lengths match.
            return unsafe { avx2::dot_f32_avx2_fma(a, b) };
        }
        dot_f32_scalar(a, b)
    }
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        // SAFETY: compiled with wasm32 simd128 target feature and lengths match.
        unsafe { wasm_simd::dot_f32_wasm_simd(a, b) }
    }
    #[cfg(not(any(
        target_arch = "aarch64",
        target_arch = "x86_64",
        all(target_arch = "wasm32", target_feature = "simd128")
    )))]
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
            neon::axpy_32_neon(dst, src, w);
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        if avx2::has_avx2_fma() {
            // SAFETY: runtime-checked AVX2+FMA and both slices have exact length 32.
            unsafe {
                avx2::axpy_32_avx2_fma(dst, src, w);
            }
            return;
        }
        for d in 0..32 {
            dst[d] += w * src[d];
        }
    }
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        // SAFETY: compiled with wasm32 simd128 target feature and both slices have exact length 32.
        unsafe {
            wasm_simd::axpy_32_wasm_simd(dst, src, w);
        }
    }
    #[cfg(not(any(
        target_arch = "aarch64",
        target_arch = "x86_64",
        all(target_arch = "wasm32", target_feature = "simd128")
    )))]
    {
        for d in 0..32 {
            dst[d] += w * src[d];
        }
    }
}

/// Hardware-accelerated matrix-vector product `out = w_t * x + b` (`w_t` laid out `[out_dim, in_dim]`).
#[inline]
pub fn matvec(w_t: &[f32], b: &[f32], x: &[f32], out: &mut [f32], in_dim: usize, out_dim: usize) {
    assert_eq!(x.len(), in_dim);
    assert_eq!(out.len(), out_dim);
    assert!(b.len() >= out_dim);
    assert!(w_t.len() >= out_dim.saturating_mul(in_dim));
    #[cfg(target_os = "macos")]
    {
        #[cfg(target_arch = "aarch64")]
        if out_dim <= 8 {
            // Empirical Apple Silicon crossover: inline NEON avoids ~75ns Accelerate FFI/AMX setup
            // (1.4x–8.5x faster for out_dim <= 8 such as val_fc2 and act_out).
            // SAFETY: NEON is mandatory on aarch64 and buffer lengths are validated above.
            unsafe {
                neon::matvec_4rows_neon(w_t, b, x, out, in_dim, out_dim);
            }
            return;
        }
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
            neon::matvec_4rows_neon(w_t, b, x, out, in_dim, out_dim);
        }
    }
    #[cfg(all(not(target_arch = "aarch64"), not(target_os = "macos")))]
    {
        #[cfg(target_arch = "x86_64")]
        if avx2::has_avx2_fma() {
            // SAFETY: runtime-checked AVX2+FMA and buffer lengths validated above.
            unsafe {
                avx2::matvec_4row_avx2_fma(w_t, b, x, out, in_dim, out_dim);
            }
            return;
        }
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            // SAFETY: compiled with wasm32 simd128 target feature and buffer lengths validated above.
            unsafe {
                wasm_simd::matvec_4rows_wasm_simd(w_t, b, x, out, in_dim, out_dim);
            }
        }
        #[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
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
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        {
            // SAFETY: compiled with aarch64 neon and buffer lengths validated above.
            unsafe {
                neon::sgemm_batch_neon::<IN, OUT>(w_t, b, xs, &mut outs[..k]);
            }
        }
        #[cfg(target_arch = "x86_64")]
        if avx2::has_avx2_fma() {
            // SAFETY: runtime-checked AVX2+FMA and buffer lengths validated above.
            unsafe {
                avx2::sgemm_4row_avx2_fma::<IN, OUT>(xs, w_t, b, &mut outs[..k]);
            }
            return;
        }
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            // SAFETY: compiled with wasm32 simd128 target feature and buffer lengths validated above.
            unsafe {
                wasm_simd::sgemm_4row_wasm_simd::<IN, OUT>(xs, w_t, b, &mut outs[..k]);
            }
        }
        #[cfg(not(any(
            all(target_arch = "aarch64", target_feature = "neon"),
            all(target_arch = "wasm32", target_feature = "simd128")
        )))]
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
    let max_v = vals
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, |a, b| if b > a { b } else { a });
    if !max_v.is_finite() {
        vals.fill(1.0 / (vals.len() as f32));
        return;
    }
    let mut sum = 0.0f32;
    for v in vals.iter_mut() {
        *v = if v.is_finite() {
            (*v - max_v).exp()
        } else {
            0.0
        };
        sum += *v;
    }
    if !sum.is_finite() || sum <= 0.0 {
        vals.fill(1.0 / (vals.len() as f32));
        return;
    }
    let inv = 1.0 / sum;
    for v in vals.iter_mut() {
        *v *= inv;
    }
}

/// Numerically stable softmax returning a new `Vec<f32>`.
#[inline]
pub fn softmax_from_logits(logits: &[f32]) -> Vec<f32> {
    let mut out = logits.to_vec();
    softmax_in_place(&mut out);
    out
}
