//! Native Apple Silicon Metal FP16 Packed-Token Inference Engine (`objc2-metal`).
//!
//! Replaces Burn/wgpu F32 padded `[B, K_bucket, 128]` inference on macOS with a single-encoder,
//! zero-copy `MTLStorageModeShared` Metal pipeline:
//! - FP16 weights (~8.0 MB total, resident in M2 Max SLC) with FP32-accumulated `simdgroup_matrix<half, 8, 8>` GEMMs
//! - Packed ragged action tokens `[T, 128]` (`T = sum K_b`, ZERO K-bucket padding or K-bucket switching!)
//! - Fused FP32 `LayerNorm` / `FiLM` / GELU / Residual kernels and 1-simdgroup-per-(state, head) `FlashAttention` MHA
//! - Double-buffered ping-pong slots (`Slot 0` / `Slot 1`) so CPU packing overlaps GPU execution 100%.

#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use crate::model::FastNet;
use crate::trainer_guards::{
    f32_to_f16_sat, validate_fast_linear_finite, validate_fast_ln_finite, validate_fast_net_finite,
};
use lablife_ai::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, RULE_DIM, STATE_DIM};
use lablife_ai::fast_net::{
    ACTION_HIDDEN_DIM, ATTN_HEADS, FastLayerNorm, FastLinear, HIDDEN_DIM, NUM_RES_BLOCKS,
    RULE_HIDDEN_DIM,
};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBarrierScope, MTLBlitCommandEncoder, MTLBuffer, MTLCommandBuffer, MTLCommandEncoder,
    MTLCommandQueue, MTLComputeCommandEncoder, MTLComputePipelineState,
    MTLCreateSystemDefaultDevice, MTLDevice, MTLDispatchType, MTLLibrary, MTLResourceOptions,
    MTLSize,
};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Maximum states in one packed Metal batch.
pub const METAL_MAX_B: usize = 2048;
/// Maximum packed action tokens (`sum K_b`) in one Metal batch (supports full `B=1024 @ K=64`).
pub const METAL_MAX_T: usize = 65_536;

const _: () = assert!(
    MAX_CANDIDATE_ACTIONS <= 64,
    "ragged_mha threadgroup Ks/Vs[64][32] requires MAX_CANDIDATE_ACTIONS <= 64"
);
const _: () = assert!(
    METAL_MAX_B.is_multiple_of(64) && METAL_MAX_T.is_multiple_of(64),
    "direct simdgroup_load 64x64 GEMM requires METAL_MAX_B and METAL_MAX_T to be multiples of 64"
);
const _: () = assert!(
    STATE_DIM.is_multiple_of(4)
        && RULE_DIM == 64
        && RULE_K_PAD == 64
        && ACTION_DIM.is_multiple_of(4)
        && HIDDEN_DIM == 512
        && ACTION_HIDDEN_DIM == 128
        && NUM_RES_BLOCKS == 6,
    "Wave 4+ vectorized Metal kernels require exact 4-aligned dims, RULE_DIM=64, HIDDEN=512, ACT=128, 6 ResBlocks"
);

pub const RULE_K_PAD: usize = RULE_DIM.div_ceil(32) * 32;
pub const STATE_K_PAD: usize = STATE_DIM.div_ceil(32) * 32;
pub const ACT_K_PAD: usize = ACTION_DIM.div_ceil(32) * 32;
const ALL_FILM_OUT_DIM: usize = NUM_RES_BLOCKS * HIDDEN_DIM * 2;

/// Fast `ARMv8` `AdvSIMD` saturating `f32 -> f16` (`[-65504.0, 65504.0]`) with zero-padding to `dst.len()`.
/// Matches Metal `to_half_sat(float)` (IEEE-754 round-to-nearest-even) across all lanes `0..src.len()`
/// while mapping any `NaN` cleanly to `+0.0` so no non-finite or `FP16_MAX` spike can ever enter the GPU.
#[inline]
unsafe fn pack_chunks8_f32_to_f16_neon(sp: *const f32, dp: *mut u16, chunks8: usize) {
    debug_assert!(chunks8 > 0);
    let max_bits: u32 = 65_504.0f32.to_bits();
    let min_bits: u32 = (-65_504.0f32).to_bits();
    // SAFETY: Caller guarantees `sp` is valid for `chunks8 * 8` f32 reads and `dp` is valid for
    // `chunks8 * 8` u16 writes. Uses base ARMv8.0-A AdvSIMD (`dup`, `ld1`, `fcmeq`, `and`,
    // `fminnm`, `fmaxnm`, `fcvtn`, `fcvtn2`, `st1`). `fcmeq(v, v)` produces all-ones for non-NaN
    // and all-zeros for NaN, mapping NaNs to `+0.0` before clamping to `[-65504.0, +65504.0]`.
    unsafe {
        core::arch::asm!(
            "dup v2.4s, {maxb:w}",
            "dup v3.4s, {minb:w}",
            "2:",
            "ld1 {{v0.4s, v1.4s}}, [{sp}], #32",
            "fcmeq v4.4s, v0.4s, v0.4s",
            "fcmeq v5.4s, v1.4s, v1.4s",
            "and v0.16b, v0.16b, v4.16b",
            "and v1.16b, v1.16b, v5.16b",
            "fminnm v0.4s, v0.4s, v2.4s",
            "fminnm v1.4s, v1.4s, v2.4s",
            "fmaxnm v0.4s, v0.4s, v3.4s",
            "fmaxnm v1.4s, v1.4s, v3.4s",
            "fcvtn  v0.4h, v0.4s",
            "fcvtn2 v0.8h, v1.4s",
            "st1 {{v0.8h}}, [{dp}], #16",
            "subs {rem}, {rem}, #1",
            "b.ne 2b",
            sp = inout(reg) sp => _,
            dp = inout(reg) dp => _,
            rem = inout(reg) chunks8 => _,
            maxb = in(reg) max_bits,
            minb = in(reg) min_bits,
            out("v0") _,
            out("v1") _,
            out("v2") _,
            out("v3") _,
            out("v4") _,
            out("v5") _,
            options(nostack),
        );
    }
}

/// Fast `ARMv8` `AdvSIMD` saturating `f32 -> f16` (`[-65504.0, 65504.0]`) with zero-padding to `dst.len()`.
/// Panics safely if `dst.len() < src.len()`. Guarantees bit-exact IEEE-754 ties-to-even rounding and
/// `NaN -> +0.0` across both bulk 8-wide lanes and any odd tail (`src.len() % 8 != 0`).
#[inline]
pub fn pack_f32_to_f16_sat_padded(src: &[f32], dst: &mut [u16]) {
    let n = src.len();
    // Structural bounds check: panics unconditionally in release builds if `dst.len() < src.len()`.
    let (dst_body, dst_pad) = dst.split_at_mut(n);
    let chunks8 = n / 8;
    if chunks8 > 0 {
        // SAFETY: `dst_body.len() == src.len() == n >= chunks8 * 8`.
        unsafe {
            pack_chunks8_f32_to_f16_neon(src.as_ptr(), dst_body.as_mut_ptr(), chunks8);
        }
    }
    let tail_start = chunks8 * 8;
    let rem_n = n - tail_start;
    if rem_n > 0 {
        // Route any odd tail through the exact same 1-chunk NEON kernel so rounding & NaN handling
        // are 100% invariant across lane position.
        let mut tail_in = [0.0f32; 8];
        let mut tail_out = [0u16; 8];
        tail_in[..rem_n].copy_from_slice(&src[tail_start..]);
        // SAFETY: `tail_in` and `tail_out` both have length 8 (`1 * 8`).
        unsafe {
            pack_chunks8_f32_to_f16_neon(tail_in.as_ptr(), tail_out.as_mut_ptr(), 1);
        }
        dst_body[tail_start..].copy_from_slice(&tail_out[..rem_n]);
    }
    dst_pad.fill(0);
}

const MSL_SOURCE: &str = r"
#include <metal_stdlib>
#include <metal_simdgroup_matrix>
using namespace metal;

inline float fast_gelu(float x) {
    float z = x * 0.7071067811865475f;
    float s = (z < 0.0f) ? -1.0f : 1.0f;
    float az = fabs(z);
    float t = 1.0f / (1.0f + 0.3275911f * az);
    float poly = t * (0.2548296f + t * (-0.28449672f + t * (1.4214138f + t * (-1.4531521f + t * 1.0614054f))));
    float erf_v = s * (1.0f - poly * exp(-az * az));
    return 0.5f * x * (1.0f + erf_v);
}

inline float4 fast_gelu4(float4 v) {
    return float4(fast_gelu(v.x), fast_gelu(v.y), fast_gelu(v.z), fast_gelu(v.w));
}

// Saturating FP16 stores: prevent unnormalized Pre-LN activations > 65504 from becoming ±Inf -> NaN!
inline half to_half_sat(float x) {
    return half(clamp(x, -65504.0f, 65504.0f));
}

inline half4 to_half4_sat(float4 v) {
    return half4(clamp(v, float4(-65504.0f), float4(65504.0f)));
}

struct GemmParams {
    uint M;
    uint N;
    uint K;
};

struct LnParams {
    uint rows;
    uint blk_idx;
    float eps;
};

struct FusedActLnParams {
    uint rows;
    float eps1;
    float eps2;
};

struct CountParams {
    uint count;
};

// Direct L1-cached 32x64 FP16->FP32 simdgroup_matrix GEMM core (128 threads = 4 simdgroups in 2x2).
// Each simdgroup computes 16x32 (8 accumulators) while sharing A across columns and B across rows in L1!
// ZERO As/Bs threadgroup staging, ZERO threadgroup_barriers, and k+=16 unrolled software pipelining!
// Requires K % 32 == 0, N % 64 == 0, and allocated A buffer rows >= ceil(M/32)*32.
inline void gemm_core_32x64_direct(
    device const half* A,
    device const half* B,
    uint N,
    uint K,
    uint block_m,
    uint block_n,
    uint sg_id,
    threadgroup float (&Cs)[4][16][32]
) {
    uint sg_m = (sg_id >> 1) * 16u;
    uint sg_n = (sg_id & 1u) * 32u;

    simdgroup_matrix<float, 8, 8> c00 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c01 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c02 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c03 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c10 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c11 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c12 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c13 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);

    device const half* a_row0 = A + (block_m + sg_m) * K;
    device const half* a_row1 = a_row0 + 8u * K;
    device const half* b_col0 = B + block_n + sg_n;

    for (uint k = 0; k < K; k += 16u) {
        simdgroup_matrix<half, 8, 8> a0, a1;
        simdgroup_matrix<half, 8, 8> b0, b1, b2, b3;

        simdgroup_load(a0, a_row0 + k, K);
        simdgroup_load(a1, a_row1 + k, K);
        device const half* bk0 = b_col0 + k * N;
        simdgroup_load(b0, bk0 + 0u,  N);
        simdgroup_load(b1, bk0 + 8u,  N);
        simdgroup_load(b2, bk0 + 16u, N);
        simdgroup_load(b3, bk0 + 24u, N);
        simdgroup_multiply_accumulate(c00, a0, b0, c00);
        simdgroup_multiply_accumulate(c01, a0, b1, c01);
        simdgroup_multiply_accumulate(c02, a0, b2, c02);
        simdgroup_multiply_accumulate(c03, a0, b3, c03);
        simdgroup_multiply_accumulate(c10, a1, b0, c10);
        simdgroup_multiply_accumulate(c11, a1, b1, c11);
        simdgroup_multiply_accumulate(c12, a1, b2, c12);
        simdgroup_multiply_accumulate(c13, a1, b3, c13);

        uint k1 = k + 8u;
        simdgroup_load(a0, a_row0 + k1, K);
        simdgroup_load(a1, a_row1 + k1, K);
        device const half* bk1 = b_col0 + k1 * N;
        simdgroup_load(b0, bk1 + 0u,  N);
        simdgroup_load(b1, bk1 + 8u,  N);
        simdgroup_load(b2, bk1 + 16u, N);
        simdgroup_load(b3, bk1 + 24u, N);
        simdgroup_multiply_accumulate(c00, a0, b0, c00);
        simdgroup_multiply_accumulate(c01, a0, b1, c01);
        simdgroup_multiply_accumulate(c02, a0, b2, c02);
        simdgroup_multiply_accumulate(c03, a0, b3, c03);
        simdgroup_multiply_accumulate(c10, a1, b0, c10);
        simdgroup_multiply_accumulate(c11, a1, b1, c11);
        simdgroup_multiply_accumulate(c12, a1, b2, c12);
        simdgroup_multiply_accumulate(c13, a1, b3, c13);
    }

    simdgroup_store(c00, &Cs[sg_id][0][0],  32);
    simdgroup_store(c01, &Cs[sg_id][0][8],  32);
    simdgroup_store(c02, &Cs[sg_id][0][16], 32);
    simdgroup_store(c03, &Cs[sg_id][0][24], 32);
    simdgroup_store(c10, &Cs[sg_id][8][0],  32);
    simdgroup_store(c11, &Cs[sg_id][8][8],  32);
    simdgroup_store(c12, &Cs[sg_id][8][16], 32);
    simdgroup_store(c13, &Cs[sg_id][8][24], 32);
    simdgroup_barrier(mem_flags::mem_threadgroup);
}

// Direct L1-cached 32x32 FP16->FP32 core (64 threads = 2 simdgroups) for N=32 (`val_fc2`).
inline void gemm_core_32x32_direct(
    device const half* A,
    device const half* B,
    uint N,
    uint K,
    uint block_m,
    uint block_n,
    uint sg_id,
    threadgroup float (&Cs)[2][16][32]
) {
    uint sg_m = sg_id * 16u;

    simdgroup_matrix<float, 8, 8> c00 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c01 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c02 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c03 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c10 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c11 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c12 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c13 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);

    device const half* a_row0 = A + (block_m + sg_m) * K;
    device const half* a_row1 = a_row0 + 8u * K;
    device const half* b_col0 = B + block_n;

    for (uint k = 0; k < K; k += 8u) {
        simdgroup_matrix<half, 8, 8> a0, a1;
        simdgroup_matrix<half, 8, 8> b0, b1, b2, b3;
        simdgroup_load(a0, a_row0 + k, K);
        simdgroup_load(a1, a_row1 + k, K);
        device const half* bk = b_col0 + k * N;
        simdgroup_load(b0, bk + 0u,  N);
        simdgroup_load(b1, bk + 8u,  N);
        simdgroup_load(b2, bk + 16u, N);
        simdgroup_load(b3, bk + 24u, N);

        simdgroup_multiply_accumulate(c00, a0, b0, c00);
        simdgroup_multiply_accumulate(c01, a0, b1, c01);
        simdgroup_multiply_accumulate(c02, a0, b2, c02);
        simdgroup_multiply_accumulate(c03, a0, b3, c03);
        simdgroup_multiply_accumulate(c10, a1, b0, c10);
        simdgroup_multiply_accumulate(c11, a1, b1, c11);
        simdgroup_multiply_accumulate(c12, a1, b2, c12);
        simdgroup_multiply_accumulate(c13, a1, b3, c13);
    }

    simdgroup_store(c00, &Cs[sg_id][0][0],  32);
    simdgroup_store(c01, &Cs[sg_id][0][8],  32);
    simdgroup_store(c02, &Cs[sg_id][0][16], 32);
    simdgroup_store(c03, &Cs[sg_id][0][24], 32);
    simdgroup_store(c10, &Cs[sg_id][8][0],  32);
    simdgroup_store(c11, &Cs[sg_id][8][8],  32);
    simdgroup_store(c12, &Cs[sg_id][8][16], 32);
    simdgroup_store(c13, &Cs[sg_id][8][24], 32);
    simdgroup_barrier(mem_flags::mem_threadgroup);
}

// Direct L1-cached 16x32 FP16->FP32 simdgroup_matrix GEMM core (64 threads = 2 simdgroups, 1x2x8x32)
// for small-M dispatches (M <= 256, rule_fc, all_film_fc, wave tails): 4x more threadgroups than 32x64!
inline void gemm_core_16x32_direct(
    device const half* A,
    device const half* B,
    uint N,
    uint K,
    uint block_m,
    uint block_n,
    uint sg_id,
    threadgroup float (&Cs)[2][8][32]
) {
    uint sg_m = sg_id * 8u;

    simdgroup_matrix<float, 8, 8> c00 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c01 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c02 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
    simdgroup_matrix<float, 8, 8> c03 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);

    device const half* a_row0 = A + (block_m + sg_m) * K;
    device const half* b_col0 = B + block_n;

    for (uint k = 0; k < K; k += 16u) {
        simdgroup_matrix<half, 8, 8> a0;
        simdgroup_matrix<half, 8, 8> b0, b1, b2, b3;

        simdgroup_load(a0, a_row0 + k, K);
        device const half* bk0 = b_col0 + k * N;
        simdgroup_load(b0, bk0 + 0u,  N);
        simdgroup_load(b1, bk0 + 8u,  N);
        simdgroup_load(b2, bk0 + 16u, N);
        simdgroup_load(b3, bk0 + 24u, N);
        simdgroup_multiply_accumulate(c00, a0, b0, c00);
        simdgroup_multiply_accumulate(c01, a0, b1, c01);
        simdgroup_multiply_accumulate(c02, a0, b2, c02);
        simdgroup_multiply_accumulate(c03, a0, b3, c03);

        uint k1 = k + 8u;
        simdgroup_load(a0, a_row0 + k1, K);
        device const half* bk1 = b_col0 + k1 * N;
        simdgroup_load(b0, bk1 + 0u,  N);
        simdgroup_load(b1, bk1 + 8u,  N);
        simdgroup_load(b2, bk1 + 16u, N);
        simdgroup_load(b3, bk1 + 24u, N);
        simdgroup_multiply_accumulate(c00, a0, b0, c00);
        simdgroup_multiply_accumulate(c01, a0, b1, c01);
        simdgroup_multiply_accumulate(c02, a0, b2, c02);
        simdgroup_multiply_accumulate(c03, a0, b3, c03);
    }

    simdgroup_store(c00, &Cs[sg_id][0][0],  32);
    simdgroup_store(c01, &Cs[sg_id][0][8],  32);
    simdgroup_store(c02, &Cs[sg_id][0][16], 32);
    simdgroup_store(c03, &Cs[sg_id][0][24], 32);
    simdgroup_barrier(mem_flags::mem_threadgroup);
}

kernel void gemm_f16_plain_16x32(
    device const half* A [[buffer(0)]],
    device const half* B [[buffer(1)]],
    device const float* bias [[buffer(2)]],
    device half* C [[buffer(3)]],
    constant GemmParams& p [[buffer(4)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    alignas(16) threadgroup float Cs[2][8][32];
    uint block_n = tgid.x * 32u;
    uint block_m = tgid.y * 16u;
    gemm_core_16x32_direct(A, B, p.N, p.K, block_m, block_n, sg_id, Cs);
    uint lane = tid & 31u;
    uint row = lane >> 2;
    uint col0 = (lane & 3u) * 8u;
    uint g_m = block_m + sg_id * 8u + row;
    if (g_m < p.M) {
        uint g_n = block_n + col0;
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device const float4* b4 = (device const float4*)(bias + g_n);
        device half4* out4 = (device half4*)(C + g_m * p.N + g_n);
        out4[0] = to_half4_sat(c4[0] + b4[0]);
        out4[1] = to_half4_sat(c4[1] + b4[1]);
    }
}

kernel void gemm_f16_gelu_16x32(
    device const half* A [[buffer(0)]],
    device const half* B [[buffer(1)]],
    device const float* bias [[buffer(2)]],
    device half* C [[buffer(3)]],
    constant GemmParams& p [[buffer(4)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    alignas(16) threadgroup float Cs[2][8][32];
    uint block_n = tgid.x * 32u;
    uint block_m = tgid.y * 16u;
    gemm_core_16x32_direct(A, B, p.N, p.K, block_m, block_n, sg_id, Cs);
    uint lane = tid & 31u;
    uint row = lane >> 2;
    uint col0 = (lane & 3u) * 8u;
    uint g_m = block_m + sg_id * 8u + row;
    if (g_m < p.M) {
        uint g_n = block_n + col0;
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device const float4* b4 = (device const float4*)(bias + g_n);
        device half4* out4 = (device half4*)(C + g_m * p.N + g_n);
        out4[0] = to_half4_sat(fast_gelu4(c4[0] + b4[0]));
        out4[1] = to_half4_sat(fast_gelu4(c4[1] + b4[1]));
    }
}

kernel void gemm_f16_resid_16x32(
    device const half* A [[buffer(0)]],
    device const half* B [[buffer(1)]],
    device const float* bias [[buffer(2)]],
    device const half* resid [[buffer(3)]],
    device half* C [[buffer(4)]],
    constant GemmParams& p [[buffer(5)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    alignas(16) threadgroup float Cs[2][8][32];
    uint block_n = tgid.x * 32u;
    uint block_m = tgid.y * 16u;
    gemm_core_16x32_direct(A, B, p.N, p.K, block_m, block_n, sg_id, Cs);
    uint lane = tid & 31u;
    uint row = lane >> 2;
    uint col0 = (lane & 3u) * 8u;
    uint g_m = block_m + sg_id * 8u + row;
    if (g_m < p.M) {
        uint g_n = block_n + col0;
        uint off = g_m * p.N + g_n;
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device const float4* b4 = (device const float4*)(bias + g_n);
        device const half4* r4 = (device const half4*)(resid + off);
        device half4* out4 = (device half4*)(C + off);
        out4[0] = to_half4_sat(c4[0] + b4[0] + float4(r4[0]));
        out4[1] = to_half4_sat(c4[1] + b4[1] + float4(r4[1]));
    }
}

// Fused val_fc2 ([B, 128] -> [B, 32]) + masked FP32 softmax -> v_probs [B, 6]
// Eliminates intermediate v_logits_f32 buffer, val_softmax kernel launch, and device barrier!
kernel void gemm_val_fc2_softmax_f32(
    device const half* A [[buffer(0)]],
    device const half* B [[buffer(1)]],
    device const float* bias [[buffer(2)]],
    device const uint* player_counts [[buffer(3)]],
    device float* v_probs [[buffer(4)]],
    constant GemmParams& p [[buffer(5)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    alignas(16) threadgroup float Cs[2][16][32];
    uint block_m = tgid.y * 32u;
    gemm_core_32x32_direct(A, B, p.N, p.K, block_m, 0u, sg_id, Cs);
    uint lane = tid & 31u;
    if (lane < 16u) {
        uint g_m = block_m + sg_id * 16u + lane;
        if (g_m < p.M) {
            uint pc = clamp(player_counts[g_m], 1u, 6u);
            float logits[6];
            for (uint i = 0u; i < pc; ++i) {
                logits[i] = Cs[sg_id][lane][i] + bias[i];
            }
            float mx = logits[0];
            for (uint i = 1u; i < pc; ++i) {
                mx = max(mx, logits[i]);
            }
            float sm = 0.0f;
            float ex[6];
            for (uint i = 0u; i < pc; ++i) {
                ex[i] = exp(logits[i] - mx);
                sm += ex[i];
            }
            float inv = 1.0f / max(sm, 1e-12f);
            uint out_base = g_m * 6u;
            for (uint i = 0u; i < 6u; ++i) {
                v_probs[out_base + i] = (i < pc) ? (ex[i] * inv) : 0.0f;
            }
        }
    }
}

// Fused act_score ([T, 128] -> [T, 64] + GELU) + act_out_dot ([T, 64] . w + b -> logits [T])
// Uses 4 threads/row across all 128 threads with zero score_h_f16 buffer traffic or device barrier!
kernel void gemm_act_score_out_f32(
    device const half* A [[buffer(0)]],
    device const half* B [[buffer(1)]],
    device const float* score_bias [[buffer(2)]],
    device const float* out_w [[buffer(3)]],
    device const float* out_b [[buffer(4)]],
    device float* logits_out [[buffer(5)]],
    constant GemmParams& p [[buffer(6)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    alignas(16) threadgroup float Cs[4][16][32];
    uint block_m = tgid.y * 32u;
    gemm_core_32x64_direct(A, B, p.N, p.K, block_m, 0u, sg_id, Cs);
    threadgroup_barrier(mem_flags::mem_threadgroup);

    uint row_local = tid >> 2;
    uint quarter = tid & 3u;
    uint g_m = block_m + row_local;
    uint sg_row = row_local >> 4;
    uint rr = row_local & 15u;
    uint cs_sg = sg_row * 2u + (quarter >> 1);
    uint col_in_sg = (quarter & 1u) * 16u;
    uint g_n = (quarter >> 1) * 32u + col_in_sg;

    threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[cs_sg][rr][col_in_sg]);
    device const float4* b4 = (device const float4*)(score_bias + g_n);
    device const float4* w4 = (device const float4*)(out_w + g_n);
    float partial =
          dot(fast_gelu4(c4[0] + b4[0]), w4[0])
        + dot(fast_gelu4(c4[1] + b4[1]), w4[1])
        + dot(fast_gelu4(c4[2] + b4[2]), w4[2])
        + dot(fast_gelu4(c4[3] + b4[3]), w4[3]);

    partial += simd_shuffle_xor(partial, 1u);
    partial += simd_shuffle_xor(partial, 2u);
    if (quarter == 0u && g_m < p.M) {
        logits_out[g_m] = partial + out_b[0];
    }
}

// High-intensity 64x64 FP16->FP32 simdgroup_matrix GEMM (128 threads = 4 simdgroups in 2x2).
// Each simdgroup computes 32x32 (16 accumulators -> 8.0 FMAs/byte, half the B-weight traffic of 32x64!)
// while reusing a compact 8 KB Cs[4][16][32] epilogue buffer in two 16-row halves for high occupancy.
#define GEMM_64X64_LOOP_AND_SETUP \
    uint block_n = tgid.x * 64u; \
    uint block_m = tgid.y * 64u; \
    uint sg_m = (sg_id >> 1) * 32u; \
    uint sg_n = (sg_id & 1u) * 32u; \
    simdgroup_matrix<float, 8, 8> c00 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c01 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c02 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c03 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c10 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c11 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c12 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c13 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c20 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c21 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c22 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c23 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c30 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c31 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c32 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    simdgroup_matrix<float, 8, 8> c33 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f); \
    device const half* a_row0 = A + (block_m + sg_m) * p.K; \
    device const half* a_row1 = a_row0 + 8u * p.K; \
    device const half* a_row2 = a_row0 + 16u * p.K; \
    device const half* a_row3 = a_row0 + 24u * p.K; \
    device const half* b_col0 = B + block_n + sg_n; \
    for (uint k = 0; k < p.K; k += 8u) { \
        simdgroup_matrix<half, 8, 8> a0, a1, a2, a3; \
        simdgroup_matrix<half, 8, 8> b0, b1, b2, b3; \
        simdgroup_load(a0, a_row0 + k, p.K); \
        simdgroup_load(a1, a_row1 + k, p.K); \
        simdgroup_load(a2, a_row2 + k, p.K); \
        simdgroup_load(a3, a_row3 + k, p.K); \
        device const half* bk = b_col0 + k * p.N; \
        simdgroup_load(b0, bk + 0u,  p.N); \
        simdgroup_load(b1, bk + 8u,  p.N); \
        simdgroup_load(b2, bk + 16u, p.N); \
        simdgroup_load(b3, bk + 24u, p.N); \
        simdgroup_multiply_accumulate(c00, a0, b0, c00); \
        simdgroup_multiply_accumulate(c01, a0, b1, c01); \
        simdgroup_multiply_accumulate(c02, a0, b2, c02); \
        simdgroup_multiply_accumulate(c03, a0, b3, c03); \
        simdgroup_multiply_accumulate(c10, a1, b0, c10); \
        simdgroup_multiply_accumulate(c11, a1, b1, c11); \
        simdgroup_multiply_accumulate(c12, a1, b2, c12); \
        simdgroup_multiply_accumulate(c13, a1, b3, c13); \
        simdgroup_multiply_accumulate(c20, a2, b0, c20); \
        simdgroup_multiply_accumulate(c21, a2, b1, c21); \
        simdgroup_multiply_accumulate(c22, a2, b2, c22); \
        simdgroup_multiply_accumulate(c23, a2, b3, c23); \
        simdgroup_multiply_accumulate(c30, a3, b0, c30); \
        simdgroup_multiply_accumulate(c31, a3, b1, c31); \
        simdgroup_multiply_accumulate(c32, a3, b2, c32); \
        simdgroup_multiply_accumulate(c33, a3, b3, c33); \
    } \
    alignas(16) threadgroup float Cs[4][16][32]; \
    uint lane = tid & 31u; \
    uint row = lane >> 1; \
    uint col0 = (lane & 1u) * 16u; \
    uint g_n = block_n + sg_n + col0; \
    device const float4* b4 = (device const float4*)(bias + g_n);

kernel void gemm_f16_plain_64x64(
    device const half* A [[buffer(0)]],
    device const half* B [[buffer(1)]],
    device const float* bias [[buffer(2)]],
    device half* C [[buffer(3)]],
    constant GemmParams& p [[buffer(4)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    GEMM_64X64_LOOP_AND_SETUP
    simdgroup_store(c00, &Cs[sg_id][0][0],  32);
    simdgroup_store(c01, &Cs[sg_id][0][8],  32);
    simdgroup_store(c02, &Cs[sg_id][0][16], 32);
    simdgroup_store(c03, &Cs[sg_id][0][24], 32);
    simdgroup_store(c10, &Cs[sg_id][8][0],  32);
    simdgroup_store(c11, &Cs[sg_id][8][8],  32);
    simdgroup_store(c12, &Cs[sg_id][8][16], 32);
    simdgroup_store(c13, &Cs[sg_id][8][24], 32);
    simdgroup_barrier(mem_flags::mem_threadgroup);
    uint g_m0 = block_m + sg_m + row;
    if (g_m0 < p.M) {
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device half4* out4 = (device half4*)(C + g_m0 * p.N + g_n);
        out4[0] = to_half4_sat(c4[0] + b4[0]);
        out4[1] = to_half4_sat(c4[1] + b4[1]);
        out4[2] = to_half4_sat(c4[2] + b4[2]);
        out4[3] = to_half4_sat(c4[3] + b4[3]);
    }
    simdgroup_barrier(mem_flags::mem_threadgroup);
    simdgroup_store(c20, &Cs[sg_id][0][0],  32);
    simdgroup_store(c21, &Cs[sg_id][0][8],  32);
    simdgroup_store(c22, &Cs[sg_id][0][16], 32);
    simdgroup_store(c23, &Cs[sg_id][0][24], 32);
    simdgroup_store(c30, &Cs[sg_id][8][0],  32);
    simdgroup_store(c31, &Cs[sg_id][8][8],  32);
    simdgroup_store(c32, &Cs[sg_id][8][16], 32);
    simdgroup_store(c33, &Cs[sg_id][8][24], 32);
    simdgroup_barrier(mem_flags::mem_threadgroup);
    uint g_m1 = block_m + sg_m + 16u + row;
    if (g_m1 < p.M) {
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device half4* out4 = (device half4*)(C + g_m1 * p.N + g_n);
        out4[0] = to_half4_sat(c4[0] + b4[0]);
        out4[1] = to_half4_sat(c4[1] + b4[1]);
        out4[2] = to_half4_sat(c4[2] + b4[2]);
        out4[3] = to_half4_sat(c4[3] + b4[3]);
    }
}

kernel void gemm_f16_gelu_64x64(
    device const half* A [[buffer(0)]],
    device const half* B [[buffer(1)]],
    device const float* bias [[buffer(2)]],
    device half* C [[buffer(3)]],
    constant GemmParams& p [[buffer(4)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    GEMM_64X64_LOOP_AND_SETUP
    simdgroup_store(c00, &Cs[sg_id][0][0],  32);
    simdgroup_store(c01, &Cs[sg_id][0][8],  32);
    simdgroup_store(c02, &Cs[sg_id][0][16], 32);
    simdgroup_store(c03, &Cs[sg_id][0][24], 32);
    simdgroup_store(c10, &Cs[sg_id][8][0],  32);
    simdgroup_store(c11, &Cs[sg_id][8][8],  32);
    simdgroup_store(c12, &Cs[sg_id][8][16], 32);
    simdgroup_store(c13, &Cs[sg_id][8][24], 32);
    simdgroup_barrier(mem_flags::mem_threadgroup);
    uint g_m0 = block_m + sg_m + row;
    if (g_m0 < p.M) {
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device half4* out4 = (device half4*)(C + g_m0 * p.N + g_n);
        out4[0] = to_half4_sat(fast_gelu4(c4[0] + b4[0]));
        out4[1] = to_half4_sat(fast_gelu4(c4[1] + b4[1]));
        out4[2] = to_half4_sat(fast_gelu4(c4[2] + b4[2]));
        out4[3] = to_half4_sat(fast_gelu4(c4[3] + b4[3]));
    }
    simdgroup_barrier(mem_flags::mem_threadgroup);
    simdgroup_store(c20, &Cs[sg_id][0][0],  32);
    simdgroup_store(c21, &Cs[sg_id][0][8],  32);
    simdgroup_store(c22, &Cs[sg_id][0][16], 32);
    simdgroup_store(c23, &Cs[sg_id][0][24], 32);
    simdgroup_store(c30, &Cs[sg_id][8][0],  32);
    simdgroup_store(c31, &Cs[sg_id][8][8],  32);
    simdgroup_store(c32, &Cs[sg_id][8][16], 32);
    simdgroup_store(c33, &Cs[sg_id][8][24], 32);
    simdgroup_barrier(mem_flags::mem_threadgroup);
    uint g_m1 = block_m + sg_m + 16u + row;
    if (g_m1 < p.M) {
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device half4* out4 = (device half4*)(C + g_m1 * p.N + g_n);
        out4[0] = to_half4_sat(fast_gelu4(c4[0] + b4[0]));
        out4[1] = to_half4_sat(fast_gelu4(c4[1] + b4[1]));
        out4[2] = to_half4_sat(fast_gelu4(c4[2] + b4[2]));
        out4[3] = to_half4_sat(fast_gelu4(c4[3] + b4[3]));
    }
}

kernel void gemm_f16_resid_64x64(
    device const half* A [[buffer(0)]],
    device const half* B [[buffer(1)]],
    device const float* bias [[buffer(2)]],
    device const half* resid [[buffer(3)]],
    device half* C [[buffer(4)]],
    constant GemmParams& p [[buffer(5)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    GEMM_64X64_LOOP_AND_SETUP
    simdgroup_store(c00, &Cs[sg_id][0][0],  32);
    simdgroup_store(c01, &Cs[sg_id][0][8],  32);
    simdgroup_store(c02, &Cs[sg_id][0][16], 32);
    simdgroup_store(c03, &Cs[sg_id][0][24], 32);
    simdgroup_store(c10, &Cs[sg_id][8][0],  32);
    simdgroup_store(c11, &Cs[sg_id][8][8],  32);
    simdgroup_store(c12, &Cs[sg_id][8][16], 32);
    simdgroup_store(c13, &Cs[sg_id][8][24], 32);
    simdgroup_barrier(mem_flags::mem_threadgroup);
    uint g_m0 = block_m + sg_m + row;
    if (g_m0 < p.M) {
        uint off = g_m0 * p.N + g_n;
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device const half4* r4 = (device const half4*)(resid + off);
        device half4* out4 = (device half4*)(C + off);
        out4[0] = to_half4_sat(c4[0] + b4[0] + float4(r4[0]));
        out4[1] = to_half4_sat(c4[1] + b4[1] + float4(r4[1]));
        out4[2] = to_half4_sat(c4[2] + b4[2] + float4(r4[2]));
        out4[3] = to_half4_sat(c4[3] + b4[3] + float4(r4[3]));
    }
    simdgroup_barrier(mem_flags::mem_threadgroup);
    simdgroup_store(c20, &Cs[sg_id][0][0],  32);
    simdgroup_store(c21, &Cs[sg_id][0][8],  32);
    simdgroup_store(c22, &Cs[sg_id][0][16], 32);
    simdgroup_store(c23, &Cs[sg_id][0][24], 32);
    simdgroup_store(c30, &Cs[sg_id][8][0],  32);
    simdgroup_store(c31, &Cs[sg_id][8][8],  32);
    simdgroup_store(c32, &Cs[sg_id][8][16], 32);
    simdgroup_store(c33, &Cs[sg_id][8][24], 32);
    simdgroup_barrier(mem_flags::mem_threadgroup);
    uint g_m1 = block_m + sg_m + 16u + row;
    if (g_m1 < p.M) {
        uint off = g_m1 * p.N + g_n;
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device const half4* r4 = (device const half4*)(resid + off);
        device half4* out4 = (device half4*)(C + off);
        out4[0] = to_half4_sat(c4[0] + b4[0] + float4(r4[0]));
        out4[1] = to_half4_sat(c4[1] + b4[1] + float4(r4[1]));
        out4[2] = to_half4_sat(c4[2] + b4[2] + float4(r4[2]));
        out4[3] = to_half4_sat(c4[3] + b4[3] + float4(r4[3]));
    }
}

kernel void gemm_f16_plain(
    device const half* A [[buffer(0)]],
    device const half* B [[buffer(1)]],
    device const float* bias [[buffer(2)]],
    device half* C [[buffer(3)]],
    constant GemmParams& p [[buffer(4)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    alignas(16) threadgroup float Cs[4][16][32];
    uint block_n = tgid.x * 64u;
    uint block_m = tgid.y * 32u;
    gemm_core_32x64_direct(A, B, p.N, p.K, block_m, block_n, sg_id, Cs);
    uint lane = tid & 31u;
    uint sg_m = (sg_id >> 1) * 16u;
    uint sg_n = (sg_id & 1u) * 32u;
    uint row = lane >> 1;
    uint col0 = (lane & 1u) * 16u;
    uint g_m = block_m + sg_m + row;
    if (g_m < p.M) {
        uint g_n = block_n + sg_n + col0;
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device const float4* b4 = (device const float4*)(bias + g_n);
        device half4* out4 = (device half4*)(C + g_m * p.N + g_n);
        out4[0] = to_half4_sat(c4[0] + b4[0]);
        out4[1] = to_half4_sat(c4[1] + b4[1]);
        out4[2] = to_half4_sat(c4[2] + b4[2]);
        out4[3] = to_half4_sat(c4[3] + b4[3]);
    }
}

kernel void gemm_f16_gelu(
    device const half* A [[buffer(0)]],
    device const half* B [[buffer(1)]],
    device const float* bias [[buffer(2)]],
    device half* C [[buffer(3)]],
    constant GemmParams& p [[buffer(4)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    alignas(16) threadgroup float Cs[4][16][32];
    uint block_n = tgid.x * 64u;
    uint block_m = tgid.y * 32u;
    gemm_core_32x64_direct(A, B, p.N, p.K, block_m, block_n, sg_id, Cs);
    uint lane = tid & 31u;
    uint sg_m = (sg_id >> 1) * 16u;
    uint sg_n = (sg_id & 1u) * 32u;
    uint row = lane >> 1;
    uint col0 = (lane & 1u) * 16u;
    uint g_m = block_m + sg_m + row;
    if (g_m < p.M) {
        uint g_n = block_n + sg_n + col0;
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device const float4* b4 = (device const float4*)(bias + g_n);
        device half4* out4 = (device half4*)(C + g_m * p.N + g_n);
        out4[0] = to_half4_sat(fast_gelu4(c4[0] + b4[0]));
        out4[1] = to_half4_sat(fast_gelu4(c4[1] + b4[1]));
        out4[2] = to_half4_sat(fast_gelu4(c4[2] + b4[2]));
        out4[3] = to_half4_sat(fast_gelu4(c4[3] + b4[3]));
    }
}

kernel void gemm_f16_resid(
    device const half* A [[buffer(0)]],
    device const half* B [[buffer(1)]],
    device const float* bias [[buffer(2)]],
    device const half* resid [[buffer(3)]],
    device half* C [[buffer(4)]],
    constant GemmParams& p [[buffer(5)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    alignas(16) threadgroup float Cs[4][16][32];
    uint block_n = tgid.x * 64u;
    uint block_m = tgid.y * 32u;
    gemm_core_32x64_direct(A, B, p.N, p.K, block_m, block_n, sg_id, Cs);
    uint lane = tid & 31u;
    uint sg_m = (sg_id >> 1) * 16u;
    uint sg_n = (sg_id & 1u) * 32u;
    uint row = lane >> 1;
    uint col0 = (lane & 1u) * 16u;
    uint g_m = block_m + sg_m + row;
    if (g_m < p.M) {
        uint g_n = block_n + sg_n + col0;
        uint off = g_m * p.N + g_n;
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device const float4* b4 = (device const float4*)(bias + g_n);
        device const half4* r4 = (device const half4*)(resid + off);
        device half4* out4 = (device half4*)(C + off);
        out4[0] = to_half4_sat(c4[0] + b4[0] + float4(r4[0]));
        out4[1] = to_half4_sat(c4[1] + b4[1] + float4(r4[1]));
        out4[2] = to_half4_sat(c4[2] + b4[2] + float4(r4[2]));
        out4[3] = to_half4_sat(c4[3] + b4[3] + float4(r4[3]));
    }
}

kernel void gemm_f16_to_f32(
    device const half* A [[buffer(0)]],
    device const half* B [[buffer(1)]],
    device const float* bias [[buffer(2)]],
    device float* C [[buffer(3)]],
    constant GemmParams& p [[buffer(4)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    alignas(16) threadgroup float Cs[2][16][32];
    uint block_n = tgid.x * 32u;
    uint block_m = tgid.y * 32u;
    gemm_core_32x32_direct(A, B, p.N, p.K, block_m, block_n, sg_id, Cs);
    uint lane = tid & 31u;
    uint row = lane >> 1;
    uint col0 = (lane & 1u) * 16u;
    uint g_m = block_m + sg_id * 16u + row;
    if (g_m < p.M) {
        threadgroup const float4* c4 = (threadgroup const float4*)(&Cs[sg_id][row][col0]);
        device const float4* b4 = (device const float4*)(bias + block_n + col0);
        device float4* out4 = (device float4*)(C + g_m * p.N + block_n + col0);
        out4[0] = c4[0] + b4[0];
        out4[1] = c4[1] + b4[1];
        out4[2] = c4[2] + b4[2];
        out4[3] = c4[3] + b4[3];
    }
}

// 4-simdgroup (128-thread, 4 rows/TG) register-resident LayerNorm on dim=128 (ZERO TG memory, ZERO barriers!)
kernel void layernorm_128_f16_plain(
    device const half* x [[buffer(0)]],
    device const float* gamma [[buffer(1)]],
    device const float* beta [[buffer(2)]],
    device half* out [[buffer(3)]],
    constant LnParams& p [[buffer(4)]],
    uint tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    uint row = tgid * 4u + sg_id;
    if (row >= p.rows) return;
    uint lane = tid & 31u;
    uint base4 = row * 32u + lane;
    float4 v = float4(((device const half4*)x)[base4]);
    float mean = simd_sum(v.x + v.y + v.z + v.w) * (1.0f / 128.0f);
    float4 d = v - mean;
    float inv_std = rsqrt(simd_sum(dot(d, d)) * (1.0f / 128.0f) + p.eps);
    float4 g = ((device const float4*)gamma)[lane];
    float4 b = ((device const float4*)beta)[lane];
    ((device half4*)out)[base4] = to_half4_sat(d * inv_std * g + b);
}

// 4-simdgroup (128-thread, 4 rows/TG) register-resident LayerNorm on dim=512 (4x float4/lane, ZERO TG memory!)
kernel void layernorm_512_f16_plain(
    device const half* x [[buffer(0)]],
    device const float* gamma [[buffer(1)]],
    device const float* beta [[buffer(2)]],
    device half* out [[buffer(3)]],
    constant LnParams& p [[buffer(4)]],
    uint tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    uint row = tgid * 4u + sg_id;
    if (row >= p.rows) return;
    uint lane = tid & 31u;
    device const half4* x4 = (device const half4*)(x + row * 512u);
    device half4* o4 = (device half4*)(out + row * 512u);
    device const float4* g4 = (device const float4*)gamma;
    device const float4* b4 = (device const float4*)beta;

    float4 v0 = float4(x4[lane + 0u]);
    float4 v1 = float4(x4[lane + 32u]);
    float4 v2 = float4(x4[lane + 64u]);
    float4 v3 = float4(x4[lane + 96u]);
    float4 s = v0 + v1 + v2 + v3;
    float mean = simd_sum(s.x + s.y + s.z + s.w) * (1.0f / 512.0f);
    float4 d0 = v0 - mean;
    float4 d1 = v1 - mean;
    float4 d2 = v2 - mean;
    float4 d3 = v3 - mean;
    float vs = dot(d0, d0) + dot(d1, d1) + dot(d2, d2) + dot(d3, d3);
    float inv_std = rsqrt(simd_sum(vs) * (1.0f / 512.0f) + p.eps);

    o4[lane + 0u]  = to_half4_sat(d0 * inv_std * g4[lane + 0u]  + b4[lane + 0u]);
    o4[lane + 32u] = to_half4_sat(d1 * inv_std * g4[lane + 32u] + b4[lane + 32u]);
    o4[lane + 64u] = to_half4_sat(d2 * inv_std * g4[lane + 64u] + b4[lane + 64u]);
    o4[lane + 96u] = to_half4_sat(d3 * inv_std * g4[lane + 96u] + b4[lane + 96u]);
}

kernel void layernorm_512_f16_gelu(
    device const half* x [[buffer(0)]],
    device const float* gamma [[buffer(1)]],
    device const float* beta [[buffer(2)]],
    device half* out [[buffer(3)]],
    constant LnParams& p [[buffer(4)]],
    uint tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    uint row = tgid * 4u + sg_id;
    if (row >= p.rows) return;
    uint lane = tid & 31u;
    device const half4* x4 = (device const half4*)(x + row * 512u);
    device half4* o4 = (device half4*)(out + row * 512u);
    device const float4* g4 = (device const float4*)gamma;
    device const float4* b4 = (device const float4*)beta;

    float4 v0 = float4(x4[lane + 0u]);
    float4 v1 = float4(x4[lane + 32u]);
    float4 v2 = float4(x4[lane + 64u]);
    float4 v3 = float4(x4[lane + 96u]);
    float4 s = v0 + v1 + v2 + v3;
    float mean = simd_sum(s.x + s.y + s.z + s.w) * (1.0f / 512.0f);
    float4 d0 = v0 - mean;
    float4 d1 = v1 - mean;
    float4 d2 = v2 - mean;
    float4 d3 = v3 - mean;
    float vs = dot(d0, d0) + dot(d1, d1) + dot(d2, d2) + dot(d3, d3);
    float inv_std = rsqrt(simd_sum(vs) * (1.0f / 512.0f) + p.eps);

    o4[lane + 0u]  = to_half4_sat(fast_gelu4(d0 * inv_std * g4[lane + 0u]  + b4[lane + 0u]));
    o4[lane + 32u] = to_half4_sat(fast_gelu4(d1 * inv_std * g4[lane + 32u] + b4[lane + 32u]));
    o4[lane + 64u] = to_half4_sat(fast_gelu4(d2 * inv_std * g4[lane + 64u] + b4[lane + 64u]));
    o4[lane + 96u] = to_half4_sat(fast_gelu4(d3 * inv_std * g4[lane + 96u] + b4[lane + 96u]));
}

// 4-simdgroup fused ResBlock ln2 + FiLM(1 + gamma, beta) + GELU in-place on [B, 512]
// Reads deduplicated `all_film` [U, 6144] at `rule_owner[row] * 6144 + blk_idx * 1024` (L1/L2 cached!).
kernel void layernorm_512_film_gelu_f16(
    device half* s2 [[buffer(0)]],
    device const float* gamma [[buffer(1)]],
    device const float* beta [[buffer(2)]],
    device const half* all_film [[buffer(3)]],
    device const uint* rule_owner [[buffer(4)]],
    constant LnParams& p [[buffer(5)]],
    uint tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    uint row = tgid * 4u + sg_id;
    if (row >= p.rows) return;
    uint lane = tid & 31u;
    device half4* s4 = (device half4*)(s2 + row * 512u);
    uint fbase = rule_owner[row] * 6144u + p.blk_idx * 1024u;
    device const half4* fg4 = (device const half4*)(all_film + fbase);
    device const half4* fb4 = (device const half4*)(all_film + fbase + 512u);
    device const float4* g4 = (device const float4*)gamma;
    device const float4* b4 = (device const float4*)beta;

    float4 v0 = float4(s4[lane + 0u]);
    float4 v1 = float4(s4[lane + 32u]);
    float4 v2 = float4(s4[lane + 64u]);
    float4 v3 = float4(s4[lane + 96u]);
    float4 s = v0 + v1 + v2 + v3;
    float mean = simd_sum(s.x + s.y + s.z + s.w) * (1.0f / 512.0f);
    float4 d0 = v0 - mean;
    float4 d1 = v1 - mean;
    float4 d2 = v2 - mean;
    float4 d3 = v3 - mean;
    float vs = dot(d0, d0) + dot(d1, d1) + dot(d2, d2) + dot(d3, d3);
    float inv_std = rsqrt(simd_sum(vs) * (1.0f / 512.0f) + p.eps);

    float4 y0 = d0 * inv_std * g4[lane + 0u]  + b4[lane + 0u];
    float4 y1 = d1 * inv_std * g4[lane + 32u] + b4[lane + 32u];
    float4 y2 = d2 * inv_std * g4[lane + 64u] + b4[lane + 64u];
    float4 y3 = d3 * inv_std * g4[lane + 96u] + b4[lane + 96u];

    s4[lane + 0u]  = to_half4_sat(fast_gelu4(y0 * (1.0f + float4(fg4[lane + 0u]))  + float4(fb4[lane + 0u])));
    s4[lane + 32u] = to_half4_sat(fast_gelu4(y1 * (1.0f + float4(fg4[lane + 32u])) + float4(fb4[lane + 32u])));
    s4[lane + 64u] = to_half4_sat(fast_gelu4(y2 * (1.0f + float4(fg4[lane + 64u])) + float4(fb4[lane + 64u])));
    s4[lane + 96u] = to_half4_sat(fast_gelu4(y3 * (1.0f + float4(fg4[lane + 96u])) + float4(fb4[lane + 96u])));
}

// 4-simdgroup (128-thread, 4 rows/TG) 2-in-1 fused kernel on packed tokens [T, 128]:
//   1. tokens[t]    = GELU(act_ln1(tokens[t]) + s_proj[owner[t]])
//   2. ln_tokens[t] = attn_ln(tokens[t])   (directly from FP32 registers, skipping a full [T,128] read + launch!)
kernel void act_ln1_add_state_gelu_and_attn_ln_f16(
    device half* tokens [[buffer(0)]],
    device half* ln_tokens [[buffer(1)]],
    device const float* g1 [[buffer(2)]],
    device const float* b1 [[buffer(3)]],
    device const float* g2 [[buffer(4)]],
    device const float* b2 [[buffer(5)]],
    device const half* s_proj [[buffer(6)]],
    device const uint* tok_owner [[buffer(7)]],
    constant FusedActLnParams& p [[buffer(8)]],
    uint tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    uint row = tgid * 4u + sg_id;
    if (row >= p.rows) return;
    uint lane = tid & 31u;
    uint base4 = row * 32u + lane;
    float4 v = float4(((device const half4*)tokens)[base4]);
    float mean1 = simd_sum(v.x + v.y + v.z + v.w) * (1.0f / 128.0f);
    float4 d1 = v - mean1;
    float inv_std1 = rsqrt(simd_sum(dot(d1, d1)) * (1.0f / 128.0f) + p.eps1);

    uint owner = tok_owner[row];
    float4 sp = float4(((device const half4*)s_proj)[owner * 32u + lane]);
    float4 y1 = d1 * inv_std1 * ((device const float4*)g1)[lane] + ((device const float4*)b1)[lane];
    float4 tok = fast_gelu4(y1 + sp);
    ((device half4*)tokens)[base4] = to_half4_sat(tok);

    float mean2 = simd_sum(tok.x + tok.y + tok.z + tok.w) * (1.0f / 128.0f);
    float4 d2 = tok - mean2;
    float inv_std2 = rsqrt(simd_sum(dot(d2, d2)) * (1.0f / 128.0f) + p.eps2);
    float4 y2 = d2 * inv_std2 * ((device const float4*)g2)[lane] + ((device const float4*)b2)[lane];
    ((device half4*)ln_tokens)[base4] = to_half4_sat(y2);
}

// Hardware simdgroup_matrix FlashAttention for ragged 4-head (hd=32) self-attention over packed tokens!
// Grid: (B, 4, 1) threadgroups, 64 threads/threadgroup (2 simdgroups, 15 KB TG memory < 16 KB).
// - Small K <= 8: 1-simdgroup fast path (zero threadgroup_barrier, zero matrix-tile overhead)
// - Large K = 9..=64: cooperative 64-thread K/V load + 1 barrier, then per-simdgroup 8x32 Q tiles
//   with hardware 8x8 FP16->FP32 simdgroup_multiply_accumulate for both Q*K^T and P*V, and a
//   single-pass 2-key-per-lane FP32 softmax (1 simd_max + 1 simd_sum + <=2 exp() per query row!).
kernel void ragged_mha_4h_32d_f16(
    device const half* qkv [[buffer(0)]],
    device const uint* tok_offset [[buffer(1)]],
    device const uint* tok_len [[buffer(2)]],
    device half* attn_concat [[buffer(3)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]],
    uint sg_id [[simdgroup_index_in_threadgroup]]
) {
    uint b = tgid.x;
    uint h = tgid.y;
    uint start = tok_offset[b];
    uint k_len = tok_len[b];
    if (k_len == 0u) return;

    uint lane = tid & 31u;
    uint h_off = h * 32u;

    alignas(16) threadgroup half Ks[64][32];
    alignas(16) threadgroup half Vs[64][32];
    alignas(16) threadgroup half Qs[2][8][32];
    alignas(16) threadgroup float Ss[2][8][64];
    alignas(16) threadgroup half Ps[2][8][64];

    if (k_len <= 8u) {
        if (sg_id != 0u) return;
        for (uint j = 0u; j < k_len; ++j) {
            uint row_base = (start + j) * 384u;
            Ks[j][lane] = qkv[row_base + 128u + h_off + lane];
            Vs[j][lane] = qkv[row_base + 256u + h_off + lane];
        }
        simdgroup_barrier(mem_flags::mem_threadgroup);

        for (uint i = 0u; i < k_len; ++i) {
            float q_d = float(qkv[(start + i) * 384u + h_off + lane]) * 0.17677669529663689f;
            float m_val = 0.0f;
            float l_val = 0.0f;
            float acc = 0.0f;
            for (uint j = 0u; j < k_len; ++j) {
                float sc = simd_sum(q_d * float(Ks[j][lane]));
                float v_d = float(Vs[j][lane]);
                if (j == 0u) {
                    m_val = sc;
                    l_val = 1.0f;
                    acc = v_d;
                } else {
                    float m_new = max(m_val, sc);
                    float alpha = exp(m_val - m_new);
                    float pw = exp(sc - m_new);
                    acc = acc * alpha + pw * v_d;
                    l_val = l_val * alpha + pw;
                    m_val = m_new;
                }
            }
            attn_concat[(start + i) * 128u + h_off + lane] = to_half_sat(acc / max(l_val, 1e-12f));
        }
        return;
    }

    uint k_pad = (k_len + 7u) & ~7u;
    uint num_k_tiles = k_pad >> 3;

    for (uint j = sg_id; j < k_pad; j += 2u) {
        if (j < k_len) {
            uint row_base = (start + j) * 384u;
            Ks[j][lane] = qkv[row_base + 128u + h_off + lane];
            Vs[j][lane] = qkv[row_base + 256u + h_off + lane];
        } else {
            Ks[j][lane] = half(0.0h);
            Vs[j][lane] = half(0.0h);
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);

    for (uint i0 = sg_id * 8u; i0 < k_len; i0 += 16u) {
        for (uint r = 0u; r < 8u; ++r) {
            uint gi = i0 + r;
            Qs[sg_id][r][lane] = (gi < k_len) ? qkv[(start + gi) * 384u + h_off + lane] : half(0.0h);
        }
        simdgroup_barrier(mem_flags::mem_threadgroup);

        simdgroup_matrix<half, 8, 8> q0, q1, q2, q3;
        simdgroup_load(q0, &Qs[sg_id][0][0],  32);
        simdgroup_load(q1, &Qs[sg_id][0][8],  32);
        simdgroup_load(q2, &Qs[sg_id][0][16], 32);
        simdgroup_load(q3, &Qs[sg_id][0][24], 32);

        for (uint jt = 0u; jt < num_k_tiles; ++jt) {
            simdgroup_matrix<float, 8, 8> s_acc = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
            simdgroup_matrix<half, 8, 8> kt0, kt1, kt2, kt3;
            simdgroup_load(kt0, &Ks[jt * 8u][0],  32, ulong2(0), true);
            simdgroup_load(kt1, &Ks[jt * 8u][8],  32, ulong2(0), true);
            simdgroup_load(kt2, &Ks[jt * 8u][16], 32, ulong2(0), true);
            simdgroup_load(kt3, &Ks[jt * 8u][24], 32, ulong2(0), true);
            simdgroup_multiply_accumulate(s_acc, q0, kt0, s_acc);
            simdgroup_multiply_accumulate(s_acc, q1, kt1, s_acc);
            simdgroup_multiply_accumulate(s_acc, q2, kt2, s_acc);
            simdgroup_multiply_accumulate(s_acc, q3, kt3, s_acc);
            simdgroup_store(s_acc, &Ss[sg_id][0][jt * 8u], 64);
        }
        simdgroup_barrier(mem_flags::mem_threadgroup);

        for (uint r = 0u; r < 8u; ++r) {
            if (i0 + r >= k_len) {
                Ps[sg_id][r][lane] = half(0.0h);
                if (lane + 32u < k_pad) {
                    Ps[sg_id][r][lane + 32u] = half(0.0h);
                }
                continue;
            }
            float s0 = (lane < k_len) ? (Ss[sg_id][r][lane] * 0.17677669529663689f) : -INFINITY;
            float s1 = ((lane + 32u) < k_len) ? (Ss[sg_id][r][lane + 32u] * 0.17677669529663689f) : -INFINITY;
            float row_max = simd_max(max(s0, s1));
            float e0 = (lane < k_len) ? exp(s0 - row_max) : 0.0f;
            float e1 = ((lane + 32u) < k_len) ? exp(s1 - row_max) : 0.0f;
            float inv_sum = 1.0f / max(simd_sum(e0 + e1), 1e-12f);
            Ps[sg_id][r][lane] = half(e0 * inv_sum);
            if (lane + 32u < k_pad) {
                Ps[sg_id][r][lane + 32u] = half(e1 * inv_sum);
            }
        }
        simdgroup_barrier(mem_flags::mem_threadgroup);

        simdgroup_matrix<float, 8, 8> o0 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
        simdgroup_matrix<float, 8, 8> o1 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
        simdgroup_matrix<float, 8, 8> o2 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
        simdgroup_matrix<float, 8, 8> o3 = make_filled_simdgroup_matrix<float, 8, 8>(0.0f);
        for (uint jt = 0u; jt < num_k_tiles; ++jt) {
            simdgroup_matrix<half, 8, 8> p_tile;
            simdgroup_load(p_tile, &Ps[sg_id][0][jt * 8u], 64);
            simdgroup_matrix<half, 8, 8> v0, v1, v2, v3;
            simdgroup_load(v0, &Vs[jt * 8u][0],  32);
            simdgroup_load(v1, &Vs[jt * 8u][8],  32);
            simdgroup_load(v2, &Vs[jt * 8u][16], 32);
            simdgroup_load(v3, &Vs[jt * 8u][24], 32);
            simdgroup_multiply_accumulate(o0, p_tile, v0, o0);
            simdgroup_multiply_accumulate(o1, p_tile, v1, o1);
            simdgroup_multiply_accumulate(o2, p_tile, v2, o2);
            simdgroup_multiply_accumulate(o3, p_tile, v3, o3);
        }
        simdgroup_store(o0, &Ss[sg_id][0][0],  64);
        simdgroup_store(o1, &Ss[sg_id][0][8],  64);
        simdgroup_store(o2, &Ss[sg_id][0][16], 64);
        simdgroup_store(o3, &Ss[sg_id][0][24], 64);
        simdgroup_barrier(mem_flags::mem_threadgroup);

        for (uint r = 0u; r < 8u; ++r) {
            uint gi = i0 + r;
            if (gi < k_len) {
                attn_concat[(start + gi) * 128u + h_off + lane] = to_half_sat(Ss[sg_id][r][lane]);
            }
        }
        simdgroup_barrier(mem_flags::mem_threadgroup);
    }
}

";

#[repr(C)]
#[derive(Clone, Copy)]
struct GemmParams {
    m: u32,
    n: u32,
    k: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LnParams {
    rows: u32,
    blk_idx: u32,
    eps: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FusedActLnParams {
    rows: u32,
    eps1: f32,
    eps2: f32,
}

struct MetalLinear {
    w_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    b_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    k_pad: usize,
    n_pad: usize,
}

struct MetalLayerNorm {
    gamma_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    beta_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    dim: usize,
    eps: f32,
}

struct MetalResBlock {
    ln1: MetalLayerNorm,
    fc1: MetalLinear,
    ln2: MetalLayerNorm,
    fc2: MetalLinear,
}

struct MetalWeights {
    rule_fc: MetalLinear,
    all_film_fc: MetalLinear,
    in_fc: MetalLinear,
    in_ln: MetalLayerNorm,
    res_blocks: Vec<MetalResBlock>,
    trunk_ln: MetalLayerNorm,
    val_fc1: MetalLinear,
    val_fc2: MetalLinear,
    state_to_act: MetalLinear,
    act_fc1: MetalLinear,
    act_ln1: MetalLayerNorm,
    attn_ln: MetalLayerNorm,
    attn_qkv: MetalLinear,
    attn_out: MetalLinear,
    act_ffn_ln: MetalLayerNorm,
    act_ffn1: MetalLinear,
    act_ffn2: MetalLinear,
    act_score: MetalLinear,
    act_out_w_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    act_out_b_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
}

struct MetalPipelines {
    gemm_plain: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_gelu: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_resid: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_plain_64x64: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_gelu_64x64: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_resid_64x64: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_plain_16x32: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_gelu_16x32: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_resid_16x32: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_val_fc2_softmax: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_act_score_out: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    ln128_plain: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    ln512_plain: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    ln512_gelu: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    ln512_film_gelu: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    act_ln1_add_state_gelu_and_attn_ln: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    ragged_mha: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
}

struct MetalSlot {
    // Host-written FP16 padded inputs & metadata (`MTLStorageModeShared` zero-copy unified memory)
    states_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    rule_in_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    rule_owner_u32: Retained<ProtocolObject<dyn MTLBuffer>>,
    actions_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    tok_offset_u32: Retained<ProtocolObject<dyn MTLBuffer>>,
    tok_len_u32: Retained<ProtocolObject<dyn MTLBuffer>>,
    tok_owner_u32: Retained<ProtocolObject<dyn MTLBuffer>>,
    player_counts_u32: Retained<ProtocolObject<dyn MTLBuffer>>,

    // Intermediate GPU-only FP16/FP32 activations (`MTLStorageModePrivate` — zero CPU coherency overhead!)
    rule_emb_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    ha_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    hb_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    s1_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    s2_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    all_film_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    vh_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    s_proj_f16: Retained<ProtocolObject<dyn MTLBuffer>>,

    tokens_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    ln_tokens_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    qkv_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    attn_concat_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    ffn_h_f16: Retained<ProtocolObject<dyn MTLBuffer>>,

    // Host-read outputs (`MTLStorageModeShared` zero-copy unified memory)
    v_probs_out_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    logits_out_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
}

/// Flat zero-fragmentation GPU batch output (`1` contiguous `logits_flat` buffer instead of `B` Vecs).
pub struct MetalFlatOutputs {
    pub v_probs: Vec<[f32; MAX_PLAYERS]>,
    pub logits_flat: Vec<f32>,
    pub tok_lens: Vec<u16>,
}

/// Non-blocking RAII handle for an in-flight Metal FP16 command buffer executing on one ping-pong slot.
/// Enforces exclusive slot ownership: if dropped early (e.g. during panic unwind), waits for GPU
/// completion before releasing `slot_busy[slot_idx]`, preventing any CPU/GPU `StorageModeShared` race!
pub struct MetalInFlight {
    slot_idx: usize,
    b_count: usize,
    t_count: usize,
    tok_lens: Vec<usize>,
    cmd_buf: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
    slot_busy: Arc<[AtomicBool; 2]>,
    completed: bool,
}

impl Drop for MetalInFlight {
    fn drop(&mut self) {
        if !self.completed {
            autoreleasepool(|_| {
                self.cmd_buf.waitUntilCompleted();
            });
            self.slot_busy[self.slot_idx].store(false, Ordering::Release);
            self.completed = true;
        }
    }
}

/// Packed leaf input slice for `MetalFastNetEngine::submit_slot`.
#[derive(Clone, Copy)]
pub struct MetalLeafInput<'a> {
    pub state: &'a [f32; STATE_DIM],
    pub actions: &'a [[f32; ACTION_DIM]],
    pub player_count: usize,
}

/// Pre-packed contiguous FP16 slab slice produced on worker CPU cores for zero-conversion bulk copy.
#[derive(Clone, Copy)]
pub struct MetalF16SlabSlice<'a> {
    pub states_f16: &'a [u16],
    pub actions_f16: &'a [u16],
    pub tok_lens: &'a [u16],
    pub player_counts: &'a [u8],
}

fn alloc_shared_buf(
    device: &ProtocolObject<dyn MTLDevice>,
    bytes: usize,
) -> Retained<ProtocolObject<dyn MTLBuffer>> {
    let aligned = bytes.max(64);
    device
        .newBufferWithLength_options(
            aligned,
            MTLResourceOptions::StorageModeShared | MTLResourceOptions::HazardTrackingModeUntracked,
        )
        .expect("allocate Metal shared buffer")
}

fn alloc_private_buf(
    device: &ProtocolObject<dyn MTLDevice>,
    bytes: usize,
) -> Retained<ProtocolObject<dyn MTLBuffer>> {
    let aligned = bytes.max(64);
    device
        .newBufferWithLength_options(
            aligned,
            MTLResourceOptions::StorageModePrivate | MTLResourceOptions::HazardTrackingModeUntracked,
        )
        .expect("allocate Metal private buffer")
}

/// Uploads a read-only weight/norm slice into a GPU-private (`StorageModePrivate`) buffer via
/// a one-shot blit encoder, keeping staging buffers alive until `cmd_buf.waitUntilCompleted()`.
fn upload_slice_private<T: Copy>(
    device: &ProtocolObject<dyn MTLDevice>,
    blit: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    staging_keepalive: &mut Vec<Retained<ProtocolObject<dyn MTLBuffer>>>,
    data: &[T],
) -> Retained<ProtocolObject<dyn MTLBuffer>> {
    let byte_len = std::mem::size_of_val(data).max(64);
    let src = alloc_shared_buf(device, byte_len);
    if !data.is_empty() {
        // SAFETY: `src` is freshly allocated with at least `size_of_val(data)` bytes in Shared mode.
        unsafe {
            let dst = src.contents().as_ptr().cast::<T>();
            std::ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
        }
    }
    let dst_priv = alloc_private_buf(device, byte_len);
    // SAFETY: both `src` and `dst_priv` have length >= `byte_len`, and `src` is held in `staging_keepalive`
    // until the blit command buffer finishes.
    unsafe {
        blit.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
            &src, 0, &dst_priv, 0, byte_len,
        );
    }
    staging_keepalive.push(src);
    dst_priv
}

fn upload_linear_f16(
    device: &ProtocolObject<dyn MTLDevice>,
    blit: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    staging_keepalive: &mut Vec<Retained<ProtocolObject<dyn MTLBuffer>>>,
    lin: &FastLinear,
) -> MetalLinear {
    validate_fast_linear_finite("upload_linear_f16", lin)
        .unwrap_or_else(|e| panic!("MetalFastNetEngine: {e}"));
    let k_pad = lin.in_dim.div_ceil(32) * 32;
    let n_pad = lin.out_dim.div_ceil(32) * 32;
    // FastLinear stores w_t as `[out_dim, in_dim]`. Transpose to `[k_pad, n_pad]` FP16 once on upload!
    let mut w_f16 = vec![0u16; k_pad * n_pad];
    for n in 0..lin.out_dim {
        let row = &lin.w_t[n * lin.in_dim..(n + 1) * lin.in_dim];
        for (k, &v) in row.iter().enumerate() {
            w_f16[k * n_pad + n] = f32_to_f16_sat(v);
        }
    }
    let mut b_f32 = vec![0.0f32; n_pad];
    b_f32[..lin.out_dim].copy_from_slice(&lin.b);
    MetalLinear {
        w_f16: upload_slice_private(device, blit, staging_keepalive, &w_f16),
        b_f32: upload_slice_private(device, blit, staging_keepalive, &b_f32),
        k_pad,
        n_pad,
    }
}

/// Concatenates all 6 `res_blocks[0..6].film_fc` layers along `N` into ONE `[64, 6144]` FP16 GEMM.
fn upload_all_film_f16(
    device: &ProtocolObject<dyn MTLDevice>,
    blit: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    staging_keepalive: &mut Vec<Retained<ProtocolObject<dyn MTLBuffer>>>,
    net: &FastNet,
) -> MetalLinear {
    let k_pad = RULE_HIDDEN_DIM.div_ceil(32) * 32;
    let per_blk_n = HIDDEN_DIM * 2;
    let n_pad = ALL_FILM_OUT_DIM;
    let mut w_f16 = vec![0u16; k_pad * n_pad];
    let mut b_f32 = vec![0.0f32; n_pad];
    for (bi, rb) in net.res_blocks.iter().enumerate() {
        validate_fast_linear_finite("all_film_fc", &rb.film_fc)
            .unwrap_or_else(|e| panic!("MetalFastNetEngine: {e}"));
        let n_off = bi * per_blk_n;
        for n_local in 0..per_blk_n {
            let row = &rb.film_fc.w_t[n_local * RULE_HIDDEN_DIM..(n_local + 1) * RULE_HIDDEN_DIM];
            let n_glob = n_off + n_local;
            for (k, &v) in row.iter().enumerate() {
                w_f16[k * n_pad + n_glob] = f32_to_f16_sat(v);
            }
            b_f32[n_glob] = rb.film_fc.b[n_local];
        }
    }
    MetalLinear {
        w_f16: upload_slice_private(device, blit, staging_keepalive, &w_f16),
        b_f32: upload_slice_private(device, blit, staging_keepalive, &b_f32),
        k_pad,
        n_pad,
    }
}

fn upload_layernorm(
    device: &ProtocolObject<dyn MTLDevice>,
    blit: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    staging_keepalive: &mut Vec<Retained<ProtocolObject<dyn MTLBuffer>>>,
    ln: &FastLayerNorm,
) -> MetalLayerNorm {
    validate_fast_ln_finite("upload_layernorm", ln)
        .unwrap_or_else(|e| panic!("MetalFastNetEngine: {e}"));
    MetalLayerNorm {
        gamma_f32: upload_slice_private(device, blit, staging_keepalive, &ln.gamma),
        beta_f32: upload_slice_private(device, blit, staging_keepalive, &ln.beta),
        dim: ln.gamma.len(),
        eps: ln.eps,
    }
}

fn build_pipeline(
    device: &ProtocolObject<dyn MTLDevice>,
    lib: &ProtocolObject<dyn MTLLibrary>,
    name: &str,
) -> Retained<ProtocolObject<dyn MTLComputePipelineState>> {
    let ns = NSString::from_str(name);
    let func = lib
        .newFunctionWithName(&ns)
        .unwrap_or_else(|| panic!("MSL function `{name}` not found"));
    device
        .newComputePipelineStateWithFunction_error(&func)
        .unwrap_or_else(|e| panic!("build Metal pipeline `{name}` failed: {e:?}"))
}

fn set_params<T: Copy>(
    enc: &ProtocolObject<dyn MTLComputeCommandEncoder>,
    val: &T,
    idx: usize,
) {
    // SAFETY: `val` is a plain `#[repr(C)] Copy` struct valid for the duration of `setBytes`.
    unsafe {
        let ptr = NonNull::from(val).cast::<c_void>();
        enc.setBytes_length_atIndex(ptr, std::mem::size_of::<T>(), idx);
    }
}

fn set_buf(
    enc: &ProtocolObject<dyn MTLComputeCommandEncoder>,
    buf: &ProtocolObject<dyn MTLBuffer>,
    idx: usize,
) {
    // SAFETY: buffer lifetime is guaranteed until `waitUntilCompleted` on the owning command buffer.
    unsafe {
        enc.setBuffer_offset_atIndex(Some(buf), 0, idx);
    }
}

impl MetalSlot {
    fn new(device: &ProtocolObject<dyn MTLDevice>) -> Self {
        Self {
            states_f16: alloc_shared_buf(device, METAL_MAX_B * STATE_K_PAD * 2),
            rule_in_f16: alloc_shared_buf(device, METAL_MAX_B * RULE_K_PAD * 2),
            rule_owner_u32: alloc_shared_buf(device, METAL_MAX_B * 4),
            actions_f16: alloc_shared_buf(device, METAL_MAX_T * ACT_K_PAD * 2),
            tok_offset_u32: alloc_shared_buf(device, METAL_MAX_B * 4),
            tok_len_u32: alloc_shared_buf(device, METAL_MAX_B * 4),
            tok_owner_u32: alloc_shared_buf(device, METAL_MAX_T * 4),
            player_counts_u32: alloc_shared_buf(device, METAL_MAX_B * 4),

            rule_emb_f16: alloc_private_buf(device, METAL_MAX_B * RULE_HIDDEN_DIM * 2),
            ha_f16: alloc_private_buf(device, METAL_MAX_B * HIDDEN_DIM * 2),
            hb_f16: alloc_private_buf(device, METAL_MAX_B * HIDDEN_DIM * 2),
            s1_f16: alloc_private_buf(device, METAL_MAX_B * HIDDEN_DIM * 2),
            s2_f16: alloc_private_buf(device, METAL_MAX_B * HIDDEN_DIM * 2),
            all_film_f16: alloc_private_buf(device, METAL_MAX_B * ALL_FILM_OUT_DIM * 2),
            vh_f16: alloc_private_buf(device, METAL_MAX_B * ACTION_HIDDEN_DIM * 2),
            s_proj_f16: alloc_private_buf(device, METAL_MAX_B * ACTION_HIDDEN_DIM * 2),

            tokens_f16: alloc_private_buf(device, METAL_MAX_T * ACTION_HIDDEN_DIM * 2),
            ln_tokens_f16: alloc_private_buf(device, METAL_MAX_T * ACTION_HIDDEN_DIM * 2),
            qkv_f16: alloc_private_buf(device, METAL_MAX_T * (ACTION_HIDDEN_DIM * 3) * 2),
            attn_concat_f16: alloc_private_buf(device, METAL_MAX_T * ACTION_HIDDEN_DIM * 2),
            ffn_h_f16: alloc_private_buf(device, METAL_MAX_T * ACTION_HIDDEN_DIM * 2),

            v_probs_out_f32: alloc_shared_buf(device, METAL_MAX_B * MAX_PLAYERS * 4),
            logits_out_f32: alloc_shared_buf(device, METAL_MAX_T * 4),
        }
    }
}

fn validate_linear(name: &str, lin: &FastLinear, expected_in: usize, expected_out: usize) {
    assert_eq!(lin.in_dim, expected_in, "MetalFastNetEngine: {name}.in_dim mismatch");
    assert_eq!(lin.out_dim, expected_out, "MetalFastNetEngine: {name}.out_dim mismatch");
    assert_eq!(lin.w_t.len(), expected_in * expected_out, "MetalFastNetEngine: {name}.w_t len");
    assert_eq!(lin.b.len(), expected_out, "MetalFastNetEngine: {name}.b len");
}

fn validate_ln(name: &str, ln: &FastLayerNorm, expected_dim: usize) {
    assert_eq!(ln.gamma.len(), expected_dim, "MetalFastNetEngine: {name}.gamma len");
    assert_eq!(ln.beta.len(), expected_dim, "MetalFastNetEngine: {name}.beta len");
}

/// Native Apple Silicon Metal FP16 Packed-Token Inference Engine with 2 RAII-guarded ping-pong slots.
pub struct MetalFastNetEngine {
    queues: [Retained<ProtocolObject<dyn MTLCommandQueue>>; 2],
    pipelines: MetalPipelines,
    weights: MetalWeights,
    slots: [MetalSlot; 2],
    slot_busy: Arc<[AtomicBool; 2]>,
}

const SMALL_M_GEMM_THRESH: usize = 256;
const LARGE_M_GEMM_THRESH: usize = 512;

#[inline]
fn hash_rule_f16(rule: &[u16]) -> u64 {
    debug_assert_eq!(rule.len(), RULE_K_PAD);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for chunk in rule.as_chunks::<4>().0 {
        let word = u64::from(chunk[0])
            | (u64::from(chunk[1]) << 16)
            | (u64::from(chunk[2]) << 32)
            | (u64::from(chunk[3]) << 48);
        h = (h ^ word).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^= h >> 33;
    h | 1
}

/// Stack-resident zero-allocation rule deduplicator for a single Metal batch.
/// Guarantees `u_count <= b <= METAL_MAX_B` and exact 128-byte equality (collision-proof!).
struct BatchRuleDedup {
    rules_dst: *mut u16,
    u_count: usize,
    last_uid: u32,
    table: [(u64, u32); 256],
}

impl BatchRuleDedup {
    #[inline]
    fn new(rules_dst: *mut u16) -> Self {
        Self {
            rules_dst,
            u_count: 0,
            last_uid: 0,
            table: [(0, u32::MAX); 256],
        }
    }

    #[inline]
    unsafe fn intern(&mut self, rule: &[u16]) -> u32 {
        debug_assert_eq!(rule.len(), RULE_K_PAD);
        if self.u_count > 0 {
            // SAFETY: `last_uid < u_count <= METAL_MAX_B` and `rules_dst` holds `METAL_MAX_B * RULE_K_PAD`.
            let prev = unsafe {
                std::slice::from_raw_parts(
                    self.rules_dst.add(self.last_uid as usize * RULE_K_PAD),
                    RULE_K_PAD,
                )
            };
            if prev == rule {
                return self.last_uid;
            }
        }
        let h = hash_rule_f16(rule);
        let base = (h as usize) & 255;
        let mut empty_slot: Option<usize> = None;
        for probe in 0..8 {
            let idx = (base + probe) & 255;
            let (sh, suid) = self.table[idx];
            if suid == u32::MAX {
                empty_slot = Some(idx);
                break;
            }
            if sh == h {
                // SAFETY: `suid < u_count <= METAL_MAX_B`.
                let existing = unsafe {
                    std::slice::from_raw_parts(
                        self.rules_dst.add(suid as usize * RULE_K_PAD),
                        RULE_K_PAD,
                    )
                };
                if existing == rule {
                    self.last_uid = suid;
                    return suid;
                }
            }
        }
        let uid = self.u_count as u32;
        // SAFETY: `u_count < b <= METAL_MAX_B`.
        unsafe {
            std::ptr::copy_nonoverlapping(
                rule.as_ptr(),
                self.rules_dst.add(self.u_count * RULE_K_PAD),
                RULE_K_PAD,
            );
        }
        self.u_count += 1;
        if let Some(slot_idx) = empty_slot {
            self.table[slot_idx] = (h, uid);
        }
        self.last_uid = uid;
        uid
    }
}

impl MetalFastNetEngine {
    #[must_use]
    pub fn try_new(net: &FastNet) -> Option<Self> {
        // Exhaustively validate EVERY tensor dimension against hardcoded MSL kernel & buffer strides
        // so mismatched custom networks fail cleanly at startup instead of causing GPU OOB writes!
        assert_eq!(net.res_blocks.len(), NUM_RES_BLOCKS);
        validate_linear("rule_fc", &net.rule_fc, RULE_DIM, RULE_HIDDEN_DIM);
        validate_linear("in_fc", &net.in_fc, STATE_DIM, HIDDEN_DIM);
        validate_ln("in_ln", &net.in_ln, HIDDEN_DIM);
        for (i, rb) in net.res_blocks.iter().enumerate() {
            validate_ln(&format!("res[{i}].ln1"), &rb.ln1, HIDDEN_DIM);
            validate_linear(&format!("res[{i}].fc1"), &rb.fc1, HIDDEN_DIM, HIDDEN_DIM);
            validate_ln(&format!("res[{i}].ln2"), &rb.ln2, HIDDEN_DIM);
            validate_linear(
                &format!("res[{i}].film_fc"),
                &rb.film_fc,
                RULE_HIDDEN_DIM,
                HIDDEN_DIM * 2,
            );
            validate_linear(&format!("res[{i}].fc2"), &rb.fc2, HIDDEN_DIM, HIDDEN_DIM);
        }
        validate_ln("trunk_ln", &net.trunk_ln, HIDDEN_DIM);
        validate_linear("val_fc1", &net.val_fc1, HIDDEN_DIM, ACTION_HIDDEN_DIM);
        validate_linear("val_fc2", &net.val_fc2, ACTION_HIDDEN_DIM, MAX_PLAYERS);
        validate_linear(
            "state_to_act",
            &net.state_to_act,
            HIDDEN_DIM,
            ACTION_HIDDEN_DIM,
        );
        validate_linear("act_fc1", &net.act_fc1, ACTION_DIM, ACTION_HIDDEN_DIM);
        validate_ln("act_ln1", &net.act_ln1, ACTION_HIDDEN_DIM);
        validate_ln("attn_ln", &net.attn_ln, ACTION_HIDDEN_DIM);
        validate_linear(
            "attn_qkv",
            &net.attn_qkv,
            ACTION_HIDDEN_DIM,
            ACTION_HIDDEN_DIM * 3,
        );
        validate_linear(
            "attn_out",
            &net.attn_out,
            ACTION_HIDDEN_DIM,
            ACTION_HIDDEN_DIM,
        );
        validate_ln("act_ffn_ln", &net.act_ffn_ln, ACTION_HIDDEN_DIM);
        validate_linear(
            "act_ffn1",
            &net.act_ffn1,
            ACTION_HIDDEN_DIM,
            ACTION_HIDDEN_DIM,
        );
        validate_linear(
            "act_ffn2",
            &net.act_ffn2,
            ACTION_HIDDEN_DIM,
            ACTION_HIDDEN_DIM,
        );
        validate_linear("act_score", &net.act_score, ACTION_HIDDEN_DIM, 64);
        validate_linear("act_out", &net.act_out, 64, 1);
        validate_fast_net_finite(net).unwrap_or_else(|e| panic!("MetalFastNetEngine: {e}"));

        autoreleasepool(|_| {
            let device = MTLCreateSystemDefaultDevice()?;
            let queue0 = device.newCommandQueue()?;
            let queue1 = device.newCommandQueue()?;

            let src = NSString::from_str(MSL_SOURCE);
            let lib = device
                .newLibraryWithSource_options_error(&src, None)
                .unwrap_or_else(|e| panic!("compile Metal MSL library failed: {e:?}"));

            let pipelines = MetalPipelines {
                gemm_plain: build_pipeline(&device, &lib, "gemm_f16_plain"),
                gemm_gelu: build_pipeline(&device, &lib, "gemm_f16_gelu"),
                gemm_resid: build_pipeline(&device, &lib, "gemm_f16_resid"),
                gemm_plain_64x64: build_pipeline(&device, &lib, "gemm_f16_plain_64x64"),
                gemm_gelu_64x64: build_pipeline(&device, &lib, "gemm_f16_gelu_64x64"),
                gemm_resid_64x64: build_pipeline(&device, &lib, "gemm_f16_resid_64x64"),
                gemm_plain_16x32: build_pipeline(&device, &lib, "gemm_f16_plain_16x32"),
                gemm_gelu_16x32: build_pipeline(&device, &lib, "gemm_f16_gelu_16x32"),
                gemm_resid_16x32: build_pipeline(&device, &lib, "gemm_f16_resid_16x32"),
                gemm_val_fc2_softmax: build_pipeline(&device, &lib, "gemm_val_fc2_softmax_f32"),
                gemm_act_score_out: build_pipeline(&device, &lib, "gemm_act_score_out_f32"),
                ln128_plain: build_pipeline(&device, &lib, "layernorm_128_f16_plain"),
                ln512_plain: build_pipeline(&device, &lib, "layernorm_512_f16_plain"),
                ln512_gelu: build_pipeline(&device, &lib, "layernorm_512_f16_gelu"),
                ln512_film_gelu: build_pipeline(&device, &lib, "layernorm_512_film_gelu_f16"),
                act_ln1_add_state_gelu_and_attn_ln: build_pipeline(
                    &device,
                    &lib,
                    "act_ln1_add_state_gelu_and_attn_ln_f16",
                ),
                ragged_mha: build_pipeline(&device, &lib, "ragged_mha_4h_32d_f16"),
            };

            let blit_cmd = queue0
                .commandBuffer()
                .expect("allocate Metal blit command buffer");
            let blit = blit_cmd
                .blitCommandEncoder()
                .expect("create Metal blit encoder");
            let mut staging_keepalive: Vec<Retained<ProtocolObject<dyn MTLBuffer>>> =
                Vec::with_capacity(96);

            let res_blocks: Vec<MetalResBlock> = net
                .res_blocks
                .iter()
                .map(|rb| MetalResBlock {
                    ln1: upload_layernorm(&device, &blit, &mut staging_keepalive, &rb.ln1),
                    fc1: upload_linear_f16(&device, &blit, &mut staging_keepalive, &rb.fc1),
                    ln2: upload_layernorm(&device, &blit, &mut staging_keepalive, &rb.ln2),
                    fc2: upload_linear_f16(&device, &blit, &mut staging_keepalive, &rb.fc2),
                })
                .collect();

            let weights = MetalWeights {
                rule_fc: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.rule_fc),
                all_film_fc: upload_all_film_f16(&device, &blit, &mut staging_keepalive, net),
                in_fc: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.in_fc),
                in_ln: upload_layernorm(&device, &blit, &mut staging_keepalive, &net.in_ln),
                res_blocks,
                trunk_ln: upload_layernorm(&device, &blit, &mut staging_keepalive, &net.trunk_ln),
                val_fc1: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.val_fc1),
                val_fc2: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.val_fc2),
                state_to_act: upload_linear_f16(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.state_to_act,
                ),
                act_fc1: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.act_fc1),
                act_ln1: upload_layernorm(&device, &blit, &mut staging_keepalive, &net.act_ln1),
                attn_ln: upload_layernorm(&device, &blit, &mut staging_keepalive, &net.attn_ln),
                attn_qkv: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.attn_qkv),
                attn_out: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.attn_out),
                act_ffn_ln: upload_layernorm(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.act_ffn_ln,
                ),
                act_ffn1: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.act_ffn1),
                act_ffn2: upload_linear_f16(&device, &blit, &mut staging_keepalive, &net.act_ffn2),
                act_score: upload_linear_f16(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.act_score,
                ),
                act_out_w_f32: upload_slice_private(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.act_out.w_t,
                ),
                act_out_b_f32: upload_slice_private(
                    &device,
                    &blit,
                    &mut staging_keepalive,
                    &net.act_out.b,
                ),
            };
            blit.endEncoding();
            blit_cmd.commit();
            blit_cmd.waitUntilCompleted();
            if let Some(err) = blit_cmd.error() {
                panic!("Metal weight upload blit failed: {err:?}");
            }
            drop(staging_keepalive);

            let slots = [MetalSlot::new(&device), MetalSlot::new(&device)];
            let slot_busy = Arc::new([AtomicBool::new(false), AtomicBool::new(false)]);
            Some(Self {
                queues: [queue0, queue1],
                pipelines,
                weights,
                slots,
                slot_busy,
            })
        })
    }

    #[must_use]
    pub fn new(net: &FastNet) -> Self {
        Self::try_new(net).expect("no Apple Silicon Metal GPU device found")
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_gemm(
        enc: &ProtocolObject<dyn MTLComputeCommandEncoder>,
        pipe_64x64: &ProtocolObject<dyn MTLComputePipelineState>,
        pipe_32x64: &ProtocolObject<dyn MTLComputePipelineState>,
        pipe_16x32: &ProtocolObject<dyn MTLComputePipelineState>,
        a: &ProtocolObject<dyn MTLBuffer>,
        lin: &MetalLinear,
        c: &ProtocolObject<dyn MTLBuffer>,
        m: usize,
    ) {
        if m == 0 {
            return;
        }
        let use_small = m <= SMALL_M_GEMM_THRESH;
        let use_large = m >= LARGE_M_GEMM_THRESH && lin.n_pad.is_multiple_of(64);
        let pipe = if use_small {
            pipe_16x32
        } else if use_large {
            pipe_64x64
        } else {
            pipe_32x64
        };
        enc.setComputePipelineState(pipe);
        set_buf(enc, a, 0);
        set_buf(enc, &lin.w_f16, 1);
        set_buf(enc, &lin.b_f32, 2);
        set_buf(enc, c, 3);
        let params = GemmParams {
            m: m as u32,
            n: lin.n_pad as u32,
            k: lin.k_pad as u32,
        };
        set_params(enc, &params, 4);
        let (tg, tptg) = if use_small {
            (
                MTLSize {
                    width: lin.n_pad / 32,
                    height: m.div_ceil(16),
                    depth: 1,
                },
                MTLSize {
                    width: 64,
                    height: 1,
                    depth: 1,
                },
            )
        } else if use_large {
            (
                MTLSize {
                    width: lin.n_pad / 64,
                    height: m.div_ceil(64),
                    depth: 1,
                },
                MTLSize {
                    width: 128,
                    height: 1,
                    depth: 1,
                },
            )
        } else {
            debug_assert!(
                lin.n_pad.is_multiple_of(64),
                "32x64 GEMM requires n_pad % 64 == 0, got {}",
                lin.n_pad
            );
            (
                MTLSize {
                    width: lin.n_pad / 64,
                    height: m.div_ceil(32),
                    depth: 1,
                },
                MTLSize {
                    width: 128,
                    height: 1,
                    depth: 1,
                },
            )
        };
        enc.dispatchThreadgroups_threadsPerThreadgroup(tg, tptg);
    }

    fn dispatch_val_fc2_softmax(
        &self,
        enc: &ProtocolObject<dyn MTLComputeCommandEncoder>,
        a: &ProtocolObject<dyn MTLBuffer>,
        lin: &MetalLinear,
        player_counts: &ProtocolObject<dyn MTLBuffer>,
        v_probs: &ProtocolObject<dyn MTLBuffer>,
        m: usize,
    ) {
        if m == 0 {
            return;
        }
        enc.setComputePipelineState(&self.pipelines.gemm_val_fc2_softmax);
        set_buf(enc, a, 0);
        set_buf(enc, &lin.w_f16, 1);
        set_buf(enc, &lin.b_f32, 2);
        set_buf(enc, player_counts, 3);
        set_buf(enc, v_probs, 4);
        let params = GemmParams {
            m: m as u32,
            n: lin.n_pad as u32,
            k: lin.k_pad as u32,
        };
        set_params(enc, &params, 5);
        let tg = MTLSize {
            width: 1,
            height: m.div_ceil(32),
            depth: 1,
        };
        let tptg = MTLSize {
            width: 64,
            height: 1,
            depth: 1,
        };
        enc.dispatchThreadgroups_threadsPerThreadgroup(tg, tptg);
    }

    fn dispatch_act_score_out(
        &self,
        enc: &ProtocolObject<dyn MTLComputeCommandEncoder>,
        a: &ProtocolObject<dyn MTLBuffer>,
        logits_out: &ProtocolObject<dyn MTLBuffer>,
        m: usize,
    ) {
        if m == 0 {
            return;
        }
        enc.setComputePipelineState(&self.pipelines.gemm_act_score_out);
        set_buf(enc, a, 0);
        set_buf(enc, &self.weights.act_score.w_f16, 1);
        set_buf(enc, &self.weights.act_score.b_f32, 2);
        set_buf(enc, &self.weights.act_out_w_f32, 3);
        set_buf(enc, &self.weights.act_out_b_f32, 4);
        set_buf(enc, logits_out, 5);
        let params = GemmParams {
            m: m as u32,
            n: self.weights.act_score.n_pad as u32,
            k: self.weights.act_score.k_pad as u32,
        };
        set_params(enc, &params, 6);
        let tg = MTLSize {
            width: 1,
            height: m.div_ceil(32),
            depth: 1,
        };
        let tptg = MTLSize {
            width: 128,
            height: 1,
            depth: 1,
        };
        enc.dispatchThreadgroups_threadsPerThreadgroup(tg, tptg);
    }

    fn dispatch_gemm_resid(
        &self,
        enc: &ProtocolObject<dyn MTLComputeCommandEncoder>,
        a: &ProtocolObject<dyn MTLBuffer>,
        lin: &MetalLinear,
        resid: &ProtocolObject<dyn MTLBuffer>,
        c: &ProtocolObject<dyn MTLBuffer>,
        m: usize,
    ) {
        if m == 0 {
            return;
        }
        let use_small = m <= SMALL_M_GEMM_THRESH;
        let use_large = m >= LARGE_M_GEMM_THRESH && lin.n_pad.is_multiple_of(64);
        let pipe = if use_small {
            &self.pipelines.gemm_resid_16x32
        } else if use_large {
            &self.pipelines.gemm_resid_64x64
        } else {
            &self.pipelines.gemm_resid
        };
        enc.setComputePipelineState(pipe);
        set_buf(enc, a, 0);
        set_buf(enc, &lin.w_f16, 1);
        set_buf(enc, &lin.b_f32, 2);
        set_buf(enc, resid, 3);
        set_buf(enc, c, 4);
        let params = GemmParams {
            m: m as u32,
            n: lin.n_pad as u32,
            k: lin.k_pad as u32,
        };
        set_params(enc, &params, 5);
        let (tg, tptg) = if use_small {
            (
                MTLSize {
                    width: lin.n_pad / 32,
                    height: m.div_ceil(16),
                    depth: 1,
                },
                MTLSize {
                    width: 64,
                    height: 1,
                    depth: 1,
                },
            )
        } else if use_large {
            (
                MTLSize {
                    width: lin.n_pad / 64,
                    height: m.div_ceil(64),
                    depth: 1,
                },
                MTLSize {
                    width: 128,
                    height: 1,
                    depth: 1,
                },
            )
        } else {
            debug_assert!(
                lin.n_pad.is_multiple_of(64),
                "32x64 GEMM resid requires n_pad % 64 == 0, got {}",
                lin.n_pad
            );
            (
                MTLSize {
                    width: lin.n_pad / 64,
                    height: m.div_ceil(32),
                    depth: 1,
                },
                MTLSize {
                    width: 128,
                    height: 1,
                    depth: 1,
                },
            )
        };
        enc.dispatchThreadgroups_threadsPerThreadgroup(tg, tptg);
    }

    fn dispatch_ln_1sg(
        enc: &ProtocolObject<dyn MTLComputeCommandEncoder>,
        pipe: &ProtocolObject<dyn MTLComputePipelineState>,
        x: &ProtocolObject<dyn MTLBuffer>,
        ln: &MetalLayerNorm,
        expected_dim: usize,
        out: &ProtocolObject<dyn MTLBuffer>,
        rows: usize,
    ) {
        debug_assert_eq!(ln.dim, expected_dim);
        if rows == 0 {
            return;
        }
        enc.setComputePipelineState(pipe);
        set_buf(enc, x, 0);
        set_buf(enc, &ln.gamma_f32, 1);
        set_buf(enc, &ln.beta_f32, 2);
        set_buf(enc, out, 3);
        let params = LnParams {
            rows: rows as u32,
            blk_idx: 0,
            eps: ln.eps,
        };
        set_params(enc, &params, 4);
        let tg = MTLSize {
            width: rows.div_ceil(4),
            height: 1,
            depth: 1,
        };
        let tptg = MTLSize {
            width: 128,
            height: 1,
            depth: 1,
        };
        enc.dispatchThreadgroups_threadsPerThreadgroup(tg, tptg);
    }

    /// Bulk-copies worker-prepacked FP16 slabs into `slots[slot_idx]` and commits ONE asynchronous
    /// concurrent Metal command buffer. Zero per-leaf `f32 -> f16` conversion on the Metal thread
    /// and zero GPU `prep_*` kernel launches!
    pub fn submit_slot_f16_slabs(
        &self,
        slot_idx: usize,
        slices: &[MetalF16SlabSlice<'_>],
    ) -> MetalInFlight {
        assert!(slot_idx < 2, "invalid Metal slot_idx {slot_idx}");
        let mut b = 0usize;
        let mut total_tokens = 0usize;
        for s in slices {
            let sb = s.tok_lens.len();
            assert_eq!(
                s.player_counts.len(),
                sb,
                "MetalF16SlabSlice player_counts len mismatch"
            );
            assert_eq!(
                s.states_f16.len(),
                sb * STATE_K_PAD,
                "MetalF16SlabSlice states_f16 len mismatch"
            );
            let mut st = 0usize;
            for &k in s.tok_lens {
                let ku = usize::from(k);
                assert!(
                    ku <= MAX_CANDIDATE_ACTIONS,
                    "action count {ku} > MAX_CANDIDATE_ACTIONS"
                );
                st += ku;
            }
            assert_eq!(
                s.actions_f16.len(),
                st * ACT_K_PAD,
                "MetalF16SlabSlice actions_f16 len mismatch"
            );
            b += sb;
            total_tokens += st;
        }
        assert!(b > 0 && b <= METAL_MAX_B, "Metal batch B={b} out of bounds");
        assert!(
            total_tokens <= METAL_MAX_T,
            "packed tokens {total_tokens} > METAL_MAX_T ({METAL_MAX_T})"
        );
        assert!(
            self.slot_busy[slot_idx]
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok(),
            "Metal slot {slot_idx} is already in flight!"
        );

        let slot = &self.slots[slot_idx];
        let mut tok_lens = Vec::with_capacity(b);
        let u_rules: usize;

        // SAFETY: `slot_busy[slot_idx]` is exclusively owned by this call until `finish_slot`
        // (or `MetalInFlight::drop` after `waitUntilCompleted`), and all slice lengths & totals
        // are pre-validated above against `METAL_MAX_B` and `METAL_MAX_T`.
        unsafe {
            let states_dst = slot.states_f16.contents().as_ptr().cast::<u16>();
            let rules_dst = slot.rule_in_f16.contents().as_ptr().cast::<u16>();
            let rule_owner_dst = slot.rule_owner_u32.contents().as_ptr().cast::<u32>();
            let actions_dst = slot.actions_f16.contents().as_ptr().cast::<u16>();
            let tok_off_dst = slot.tok_offset_u32.contents().as_ptr().cast::<u32>();
            let tok_len_dst = slot.tok_len_u32.contents().as_ptr().cast::<u32>();
            let tok_owner_dst = slot.tok_owner_u32.contents().as_ptr().cast::<u32>();
            let pc_dst = slot.player_counts_u32.contents().as_ptr().cast::<u32>();

            let mut dedup = BatchRuleDedup::new(rules_dst);
            let mut bi = 0usize;
            let mut t_cur = 0usize;
            for s in slices {
                let sb = s.tok_lens.len();
                if sb == 0 {
                    continue;
                }
                std::ptr::copy_nonoverlapping(
                    s.states_f16.as_ptr(),
                    states_dst.add(bi * STATE_K_PAD),
                    s.states_f16.len(),
                );
                if !s.actions_f16.is_empty() {
                    std::ptr::copy_nonoverlapping(
                        s.actions_f16.as_ptr(),
                        actions_dst.add(t_cur * ACT_K_PAD),
                        s.actions_f16.len(),
                    );
                }
                for (local_i, (&k_u16, &pc_u8)) in
                    s.tok_lens.iter().zip(s.player_counts.iter()).enumerate()
                {
                    let rule_slice =
                        &s.states_f16[local_i * STATE_K_PAD..local_i * STATE_K_PAD + RULE_K_PAD];
                    *rule_owner_dst.add(bi) = dedup.intern(rule_slice);
                    let k = usize::from(k_u16);
                    *tok_off_dst.add(bi) = t_cur as u32;
                    *tok_len_dst.add(bi) = k as u32;
                    *pc_dst.add(bi) = usize::from(pc_u8).clamp(1, MAX_PLAYERS) as u32;
                    if k > 0 {
                        std::slice::from_raw_parts_mut(tok_owner_dst.add(t_cur), k).fill(bi as u32);
                        t_cur += k;
                    }
                    tok_lens.push(k);
                    bi += 1;
                }
            }
            u_rules = dedup.u_count;
            debug_assert_eq!(bi, b);
            debug_assert_eq!(t_cur, total_tokens);
        }

        self.encode_and_commit_slot(slot_idx, b, u_rules, total_tokens, tok_lens)
    }

    /// Packs `f32` `items` into `slots[slot_idx]` via NEON saturating FP16 conversion and commits
    /// ONE asynchronous concurrent Metal command buffer using the exact same GPU graph as
    /// `submit_slot_f16_slabs`.
    pub fn submit_slot(&self, slot_idx: usize, items: &[MetalLeafInput<'_>]) -> MetalInFlight {
        assert!(slot_idx < 2, "invalid Metal slot_idx {slot_idx}");
        let b = items.len();
        assert!(b > 0 && b <= METAL_MAX_B, "Metal batch B={b} out of bounds");
        let total_tokens: usize = items.iter().map(|it| it.actions.len()).sum();
        assert!(
            total_tokens <= METAL_MAX_T,
            "packed tokens {total_tokens} > METAL_MAX_T ({METAL_MAX_T})"
        );
        for it in items {
            assert!(
                it.actions.len() <= MAX_CANDIDATE_ACTIONS,
                "action count {} > MAX_CANDIDATE_ACTIONS",
                it.actions.len()
            );
        }
        assert!(
            self.slot_busy[slot_idx]
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok(),
            "Metal slot {slot_idx} is already in flight!"
        );

        let slot = &self.slots[slot_idx];
        let mut tok_lens = Vec::with_capacity(b);
        let mut t_total = 0usize;
        let u_rules: usize;

        // SAFETY: `slot_busy[slot_idx]` is exclusively owned by this call until `finish_slot`
        // (or `MetalInFlight::drop` after `waitUntilCompleted`), and all bounds are pre-checked.
        unsafe {
            let states_dst = slot.states_f16.contents().as_ptr().cast::<u16>();
            let rules_dst = slot.rule_in_f16.contents().as_ptr().cast::<u16>();
            let rule_owner_dst = slot.rule_owner_u32.contents().as_ptr().cast::<u32>();
            let actions_dst = slot.actions_f16.contents().as_ptr().cast::<u16>();
            let tok_off_dst = slot.tok_offset_u32.contents().as_ptr().cast::<u32>();
            let tok_len_dst = slot.tok_len_u32.contents().as_ptr().cast::<u32>();
            let tok_owner_dst = slot.tok_owner_u32.contents().as_ptr().cast::<u32>();
            let pc_dst = slot.player_counts_u32.contents().as_ptr().cast::<u32>();

            let mut dedup = BatchRuleDedup::new(rules_dst);
            for (bi, item) in items.iter().enumerate() {
                let s_row =
                    std::slice::from_raw_parts_mut(states_dst.add(bi * STATE_K_PAD), STATE_K_PAD);
                pack_f32_to_f16_sat_padded(item.state, s_row);
                *rule_owner_dst.add(bi) = dedup.intern(&s_row[..RULE_K_PAD]);

                let k = item.actions.len();
                *tok_off_dst.add(bi) = t_total as u32;
                *tok_len_dst.add(bi) = k as u32;
                *pc_dst.add(bi) = item.player_count.clamp(1, MAX_PLAYERS) as u32;
                if k > 0 {
                    for (j, act) in item.actions.iter().enumerate() {
                        let a_row = std::slice::from_raw_parts_mut(
                            actions_dst.add((t_total + j) * ACT_K_PAD),
                            ACT_K_PAD,
                        );
                        pack_f32_to_f16_sat_padded(act, a_row);
                    }
                    std::slice::from_raw_parts_mut(tok_owner_dst.add(t_total), k).fill(bi as u32);
                    t_total += k;
                }
                tok_lens.push(k);
            }
            u_rules = dedup.u_count;
        }

        self.encode_and_commit_slot(slot_idx, b, u_rules, t_total, tok_lens)
    }

    fn encode_and_commit_slot(
        &self,
        slot_idx: usize,
        b: usize,
        u_rules: usize,
        t_total: usize,
        tok_lens: Vec<usize>,
    ) -> MetalInFlight {
        autoreleasepool(|_| {
            let slot = &self.slots[slot_idx];
            let cmd_buf = self.queues[slot_idx]
                .commandBuffer()
                .expect("allocate Metal command buffer");
            let enc = cmd_buf
                .computeCommandEncoderWithDispatchType(MTLDispatchType::Concurrent)
                .expect("create Metal concurrent compute command encoder");

            // Stage 1 (Concurrent): deduplicated rule_fc[U] || in_fc[B] || act_fc1[T]
            Self::dispatch_gemm(
                &enc,
                &self.pipelines.gemm_gelu_64x64,
                &self.pipelines.gemm_gelu,
                &self.pipelines.gemm_gelu_16x32,
                &slot.rule_in_f16,
                &self.weights.rule_fc,
                &slot.rule_emb_f16,
                u_rules,
            );
            Self::dispatch_gemm(
                &enc,
                &self.pipelines.gemm_plain_64x64,
                &self.pipelines.gemm_plain,
                &self.pipelines.gemm_plain_16x32,
                &slot.states_f16,
                &self.weights.in_fc,
                &slot.hb_f16,
                b,
            );
            if t_total > 0 {
                Self::dispatch_gemm(
                    &enc,
                    &self.pipelines.gemm_plain_64x64,
                    &self.pipelines.gemm_plain,
                    &self.pipelines.gemm_plain_16x32,
                    &slot.actions_f16,
                    &self.weights.act_fc1,
                    &slot.tokens_f16,
                    t_total,
                );
            }
            enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

            // Stage 2 (Concurrent): deduplicated all_film_fc [U,64]->[U,6144] || in_ln+GELU[B] (disjoint!)
            Self::dispatch_gemm(
                &enc,
                &self.pipelines.gemm_plain_64x64,
                &self.pipelines.gemm_plain,
                &self.pipelines.gemm_plain_16x32,
                &slot.rule_emb_f16,
                &self.weights.all_film_fc,
                &slot.all_film_f16,
                u_rules,
            );
            Self::dispatch_ln_1sg(
                &enc,
                &self.pipelines.ln512_gelu,
                &slot.hb_f16,
                &self.weights.in_ln,
                HIDDEN_DIM,
                &slot.ha_f16,
                b,
            );
            enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

            // Stage 3: 6x FiLM-Conditioned Pre-LN Residual Blocks (ping-pong ha <-> hb, all_film_f16 L1/L2 cached!)
            let mut cur_a = true;
            for (blk_idx, blk) in self.weights.res_blocks.iter().enumerate() {
                let (x_in, x_out) = if cur_a {
                    (&slot.ha_f16, &slot.hb_f16)
                } else {
                    (&slot.hb_f16, &slot.ha_f16)
                };
                Self::dispatch_ln_1sg(
                    &enc,
                    &self.pipelines.ln512_plain,
                    x_in,
                    &blk.ln1,
                    HIDDEN_DIM,
                    &slot.s1_f16,
                    b,
                );
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                Self::dispatch_gemm(
                    &enc,
                    &self.pipelines.gemm_plain_64x64,
                    &self.pipelines.gemm_plain,
                    &self.pipelines.gemm_plain_16x32,
                    &slot.s1_f16,
                    &blk.fc1,
                    &slot.s2_f16,
                    b,
                );
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                // 1-simdgroup fused ln2 + deduplicated FiLM(all_film[rule_owner[b], blk_idx]) + GELU in-place on s2_f16
                {
                    enc.setComputePipelineState(&self.pipelines.ln512_film_gelu);
                    set_buf(&enc, &slot.s2_f16, 0);
                    set_buf(&enc, &blk.ln2.gamma_f32, 1);
                    set_buf(&enc, &blk.ln2.beta_f32, 2);
                    set_buf(&enc, &slot.all_film_f16, 3);
                    set_buf(&enc, &slot.rule_owner_u32, 4);
                    set_params(
                        &enc,
                        &LnParams {
                            rows: b as u32,
                            blk_idx: blk_idx as u32,
                            eps: blk.ln2.eps,
                        },
                        5,
                    );
                    enc.dispatchThreadgroups_threadsPerThreadgroup(
                        MTLSize {
                            width: b.div_ceil(4),
                            height: 1,
                            depth: 1,
                        },
                        MTLSize {
                            width: 128,
                            height: 1,
                            depth: 1,
                        },
                    );
                }
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                self.dispatch_gemm_resid(&enc, &slot.s2_f16, &blk.fc2, x_in, x_out, b);
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);
                cur_a = !cur_a;
            }

            // Stage 4: Trunk LayerNorm -> h_trunk in `s1_f16`
            let h_raw = if cur_a { &slot.ha_f16 } else { &slot.hb_f16 };
            Self::dispatch_ln_1sg(
                &enc,
                &self.pipelines.ln512_plain,
                h_raw,
                &self.weights.trunk_ln,
                HIDDEN_DIM,
                &slot.s1_f16,
                b,
            );
            enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

            // Stage 5 (Concurrent): val_fc1+GELU || state_to_act (both read s1_f16, disjoint outputs!)
            Self::dispatch_gemm(
                &enc,
                &self.pipelines.gemm_gelu_64x64,
                &self.pipelines.gemm_gelu,
                &self.pipelines.gemm_gelu_16x32,
                &slot.s1_f16,
                &self.weights.val_fc1,
                &slot.vh_f16,
                b,
            );
            if t_total > 0 {
                Self::dispatch_gemm(
                    &enc,
                    &self.pipelines.gemm_plain_64x64,
                    &self.pipelines.gemm_plain,
                    &self.pipelines.gemm_plain_16x32,
                    &slot.s1_f16,
                    &self.weights.state_to_act,
                    &slot.s_proj_f16,
                    b,
                );
            }
            enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

            // Stage 6..8: Action Head (`val_fc2_softmax` deferred to Stage 9 so Stage 6's barrier
            // never stalls the action head waiting on value-head completion!)
            if t_total > 0 {
                enc.setComputePipelineState(&self.pipelines.act_ln1_add_state_gelu_and_attn_ln);
                set_buf(&enc, &slot.tokens_f16, 0);
                set_buf(&enc, &slot.ln_tokens_f16, 1);
                set_buf(&enc, &self.weights.act_ln1.gamma_f32, 2);
                set_buf(&enc, &self.weights.act_ln1.beta_f32, 3);
                set_buf(&enc, &self.weights.attn_ln.gamma_f32, 4);
                set_buf(&enc, &self.weights.attn_ln.beta_f32, 5);
                set_buf(&enc, &slot.s_proj_f16, 6);
                set_buf(&enc, &slot.tok_owner_u32, 7);
                set_params(
                    &enc,
                    &FusedActLnParams {
                        rows: t_total as u32,
                        eps1: self.weights.act_ln1.eps,
                        eps2: self.weights.attn_ln.eps,
                    },
                    8,
                );
                enc.dispatchThreadgroups_threadsPerThreadgroup(
                    MTLSize {
                        width: t_total.div_ceil(4),
                        height: 1,
                        depth: 1,
                    },
                    MTLSize {
                        width: 128,
                        height: 1,
                        depth: 1,
                    },
                );
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                // Stage 7: attn_qkv
                Self::dispatch_gemm(
                    &enc,
                    &self.pipelines.gemm_plain_64x64,
                    &self.pipelines.gemm_plain,
                    &self.pipelines.gemm_plain_16x32,
                    &slot.ln_tokens_f16,
                    &self.weights.attn_qkv,
                    &slot.qkv_f16,
                    t_total,
                );
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                // Stage 8: Ragged 4-head hardware simdgroup_matrix FlashAttention (64 threads = 2 simdgroups)
                {
                    enc.setComputePipelineState(&self.pipelines.ragged_mha);
                    set_buf(&enc, &slot.qkv_f16, 0);
                    set_buf(&enc, &slot.tok_offset_u32, 1);
                    set_buf(&enc, &slot.tok_len_u32, 2);
                    set_buf(&enc, &slot.attn_concat_f16, 3);
                    enc.dispatchThreadgroups_threadsPerThreadgroup(
                        MTLSize {
                            width: b,
                            height: ATTN_HEADS,
                            depth: 1,
                        },
                        MTLSize {
                            width: 64,
                            height: 1,
                            depth: 1,
                        },
                    );
                }
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                self.dispatch_gemm_resid(
                    &enc,
                    &slot.attn_concat_f16,
                    &self.weights.attn_out,
                    &slot.tokens_f16,
                    &slot.ffn_h_f16,
                    t_total,
                );
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                Self::dispatch_ln_1sg(
                    &enc,
                    &self.pipelines.ln128_plain,
                    &slot.ffn_h_f16,
                    &self.weights.act_ffn_ln,
                    ACTION_HIDDEN_DIM,
                    &slot.ln_tokens_f16,
                    t_total,
                );
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                Self::dispatch_gemm(
                    &enc,
                    &self.pipelines.gemm_gelu_64x64,
                    &self.pipelines.gemm_gelu,
                    &self.pipelines.gemm_gelu_16x32,
                    &slot.ln_tokens_f16,
                    &self.weights.act_ffn1,
                    &slot.attn_concat_f16,
                    t_total,
                );
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                self.dispatch_gemm_resid(
                    &enc,
                    &slot.attn_concat_f16,
                    &self.weights.act_ffn2,
                    &slot.ffn_h_f16,
                    &slot.tokens_f16,
                    t_total,
                );
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                // Stage 9 (Concurrent): fused act_score+out || fused val_fc2+softmax (100% disjoint!)
                self.dispatch_act_score_out(&enc, &slot.tokens_f16, &slot.logits_out_f32, t_total);
            }
            self.dispatch_val_fc2_softmax(
                &enc,
                &slot.vh_f16,
                &self.weights.val_fc2,
                &slot.player_counts_u32,
                &slot.v_probs_out_f32,
                b,
            );

            enc.endEncoding();
            cmd_buf.commit();

            MetalInFlight {
                slot_idx,
                b_count: b,
                t_count: t_total,
                tok_lens,
                cmd_buf,
                slot_busy: Arc::clone(&self.slot_busy),
                completed: false,
            }
        })
    }

    /// Waits for `in_flight` and invokes `on_ready(v_probs_f32, logits_f32, tok_lens)` directly on
    /// Metal unified shared memory before releasing the slot — avoiding intermediate full-batch
    /// `Vec` allocations and double `memcpy` on the single Metal server thread.
    pub fn finish_slot_with_slices<R>(
        &self,
        mut in_flight: MetalInFlight,
        on_ready: impl FnOnce(&[f32], &[f32], &[usize]) -> R,
    ) -> R {
        assert!(
            Arc::ptr_eq(&self.slot_busy, &in_flight.slot_busy),
            "MetalInFlight belongs to a different MetalFastNetEngine instance"
        );
        autoreleasepool(|_| {
            in_flight.cmd_buf.waitUntilCompleted();
            let err_opt = in_flight.cmd_buf.error();
            let slot_idx = in_flight.slot_idx;
            let b_count = in_flight.b_count;
            let t_count = in_flight.t_count;

            if let Some(err) = err_opt {
                in_flight.completed = true;
                self.slot_busy[slot_idx].store(false, Ordering::Release);
                panic!("Metal FP16 command buffer failed: {err:?}");
            }

            let slot = &self.slots[slot_idx];
            // SAFETY: `waitUntilCompleted` guarantees GPU writes to `v_probs_out_f32` and
            // `logits_out_f32` are globally visible on CPU unified memory while `slot_busy[slot_idx]`
            // is still held; `on_ready` only borrows slices before the slot is released below.
            let res = unsafe {
                let v_slice = std::slice::from_raw_parts(
                    slot.v_probs_out_f32.contents().as_ptr().cast::<f32>(),
                    b_count * MAX_PLAYERS,
                );
                let l_slice = std::slice::from_raw_parts(
                    slot.logits_out_f32.contents().as_ptr().cast::<f32>(),
                    t_count,
                );
                on_ready(v_slice, l_slice, &in_flight.tok_lens)
            };
            in_flight.completed = true;
            self.slot_busy[slot_idx].store(false, Ordering::Release);
            res
        })
    }

    /// Waits for `in_flight` and reads zero-fragmentation flat unified-memory outputs (`1` `Vec<f32>`
    /// bulk copy instead of `B` per-leaf heap allocations on the Metal server thread!).
    #[must_use]
    pub fn finish_slot_flat(&self, in_flight: MetalInFlight) -> MetalFlatOutputs {
        self.finish_slot_with_slices(in_flight, |v_slice, l_slice, tok_lens_usize| {
            let b_count = tok_lens_usize.len();
            let mut v_probs = Vec::with_capacity(b_count);
            for bi in 0..b_count {
                let mut vp = [0.0f32; MAX_PLAYERS];
                vp.copy_from_slice(&v_slice[bi * MAX_PLAYERS..(bi + 1) * MAX_PLAYERS]);
                v_probs.push(vp);
            }
            let logits_flat = l_slice.to_vec();
            let tok_lens: Vec<u16> = tok_lens_usize.iter().map(|&k| k as u16).collect();
            MetalFlatOutputs {
                v_probs,
                logits_flat,
                tok_lens,
            }
        })
    }

    /// Waits for `in_flight` to finish on GPU and reads zero-copy `f32` outputs from unified memory.
    /// Consumes `MetalInFlight` by value to enforce single-completion ownership of the slot!
    #[must_use]
    pub fn finish_slot(&self, in_flight: MetalInFlight) -> Vec<([f32; MAX_PLAYERS], Vec<f32>)> {
        let flat = self.finish_slot_flat(in_flight);
        let mut out = Vec::with_capacity(flat.v_probs.len());
        let mut offset = 0usize;
        for (vp, k_u16) in flat.v_probs.into_iter().zip(flat.tok_lens) {
            let k = usize::from(k_u16);
            let logits = if k > 0 {
                let v = flat.logits_flat[offset..offset + k].to_vec();
                offset += k;
                v
            } else {
                Vec::new()
            };
            out.push((vp, logits));
        }
        out
    }

    /// Synchronous batch helper that automatically chunks arbitrary inputs by `(METAL_MAX_B, METAL_MAX_T)`.
    #[must_use]
    pub fn eval_batch(&self, items: &[MetalLeafInput<'_>]) -> Vec<([f32; MAX_PLAYERS], Vec<f32>)> {
        if items.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(items.len());
        let mut pos = 0usize;
        while pos < items.len() {
            let mut end = pos;
            let mut tok = 0usize;
            while end < items.len() && (end - pos) < METAL_MAX_B {
                let k = items[end].actions.len();
                if end > pos && tok + k > METAL_MAX_T {
                    break;
                }
                tok += k;
                end += 1;
            }
            let inflight = self.submit_slot(0, &items[pos..end]);
            out.extend(self.finish_slot(inflight));
            pos = end;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lablife_ai::encoder::{encode_actions, encode_state, get_candidate_actions};
    use lablife_rules::engine::{apply_action_mut, create_game};
    use lablife_rules::types::{GamePhase, HazardMoveMode, RulesetConfig, TurnOrderMode};
    use std::time::Instant;

    fn load_v9_net() -> FastNet {
        let bytes = std::fs::read("../../apps/playtest/public/models/alphazero-generalist-v11.laz")
            .expect("read alphazero-generalist-v11.laz");
        FastNet::from_bytes(&bytes).expect("decode v11.laz")
    }

    #[test]
    fn pack_f32_to_f16_sat_padded_matches_reference_and_clamps_nonfinite() {
        let mut src = [0.0f32; STATE_DIM];
        let cases = [
            0.0f32,
            -0.0,
            1.0,
            -1.0,
            0.176_776_7,
            123.456,
            -0.000_05,
            65_504.0,
            -65_504.0,
            100_000.0,
            -999_999.0,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NAN,
            std::f32::consts::PI,
            -42.25,
        ];
        for (i, slot) in src.iter_mut().enumerate() {
            *slot = cases[i % cases.len()];
        }
        let mut dst = [0xFFFFu16; STATE_K_PAD];
        pack_f32_to_f16_sat_padded(&src, &mut dst);

        for (i, &x) in src.iter().enumerate() {
            let decoded = lablife_ai::fast_net::f16_to_f32(dst[i]);
            assert!(decoded.is_finite(), "non-finite f16 at {i} for input {x}");
            if x.is_nan() {
                assert_eq!(dst[i], 0, "NaN at lane {i} must map to exact +0.0 (0x0000)");
            } else {
                let expected = x.clamp(-65_504.0, 65_504.0);
                let tol = (expected.abs() * 1e-3).max(1e-4);
                assert!(
                    (decoded - expected).abs() <= tol,
                    "mismatch at {i}: in={x} expected={expected} got={decoded}"
                );
            }
        }
        assert!(
            dst[STATE_DIM..].iter().all(|&h| h == 0),
            "tail padding must be zeroed"
        );

        // Verify odd tail length (13 = 8 + 5) matches bulk lane bit-for-bit on NaN & ties-to-even!
        let odd_src = [
            1.5f32,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            1.000_488_3, // exact tie in f16 (1 + 0.5 ULP -> rounds to even 1.0)
            -1.000_488_3,
            0.0,
            -0.0,
            1.000_488_3,
            f32::NAN,
            f32::INFINITY,
            -999_999.0,
            0.176_776_7,
        ];
        let mut odd_dst = [0xFFFFu16; 16];
        pack_f32_to_f16_sat_padded(&odd_src, &mut odd_dst);
        assert_eq!(odd_dst[1], 0, "bulk NaN must be +0.0");
        assert_eq!(odd_dst[9], 0, "tail NaN must be +0.0");
        assert_eq!(
            odd_dst[4], odd_dst[8],
            "bulk vs tail ties-to-even rounding must match bit-for-bit"
        );
        assert_eq!(odd_dst[2], odd_dst[10], "bulk vs tail +Inf clamp must match");
        assert!(odd_dst[13..].iter().all(|&h| h == 0));
    }

    #[test]
    #[should_panic(expected = "mid > len")]
    fn pack_f32_to_f16_sat_padded_panics_when_dst_too_small() {
        let src = [1.0f32; 16];
        let mut dst = [0u16; 8];
        pack_f32_to_f16_sat_padded(&src, &mut dst);
    }

    #[test]
    fn metal_fp16_matches_cpu_fast_net_parity_and_cross_batch_invariance() {
        let net = load_v9_net();
        let t0 = Instant::now();
        let engine = MetalFastNetEngine::new(&net);
        eprintln!(
            "[metal-fp16] compiled MSL + uploaded 8MB weights in {:.1}ms",
            t0.elapsed().as_secs_f64() * 1000.0
        );

        let mut states: Vec<([f32; STATE_DIM], Vec<[f32; ACTION_DIM]>, usize)> = Vec::new();
        let mut rng = 0xBEEF_1337u32;
        for (gi, (np, hm)) in [
            (2usize, HazardMoveMode::Ricochet),
            (3, HazardMoveMode::StopOnHazard),
            (4, HazardMoveMode::RicochetWallsStopVoid),
            (5, HazardMoveMode::Ricochet),
            (6, HazardMoveMode::RicochetWallsStopVoid),
        ]
        .into_iter()
        .enumerate()
        {
            let mut rs = RulesetConfig::canonical();
            rs.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            rs.hazard_move_mode = hm;
            let mut gs = create_game(&format!("metal-par-{gi}"), np, 18, rs, None).expect("game");
            for step in 0..90 {
                if matches!(gs.phase, GamePhase::GameOver { .. }) {
                    break;
                }
                let cands = get_candidate_actions(&gs, &mut rng);
                if step % 3 == 0 {
                    let sf = encode_state(&gs);
                    let af = encode_actions(&gs, &cands);
                    states.push((sf, af, np));
                }
                let pick_idx = (rng as usize) % cands.len();
                rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                apply_action_mut(&mut gs, cands[pick_idx]).expect("apply");
            }
        }

        // Explicitly stress EVERY FlashAttention tile boundary: K = 0, 1, 2, 7, 8, 9, 15, 16, 17, 31, 32, 33, 48, 63, 64!
        let large_base = states
            .iter()
            .max_by_key(|(_, a, _)| a.len())
            .cloned()
            .expect("at least one state");
        for &target_k in &[
            0usize, 1, 2, 7, 8, 9, 15, 16, 17, 31, 32, 33, 48, 63, 64,
        ] {
            let mut acts = Vec::with_capacity(target_k);
            for j in 0..target_k {
                let mut a = large_base.1[j % large_base.1.len()];
                // Perturb slightly per slot so every key/value token is distinct (catches transpose/index bugs!)
                a[j % ACTION_DIM] += ((j as f32) * 0.037).sin() * 0.25;
                acts.push(a);
            }
            states.push((large_base.0, acts, large_base.2));
        }

        let inputs: Vec<MetalLeafInput<'_>> = states
            .iter()
            .map(|(s, a, pc)| MetalLeafInput {
                state: s,
                actions: a,
                player_count: *pc,
            })
            .collect();

        let gpu_out = engine.eval_batch(&inputs);
        assert_eq!(gpu_out.len(), states.len());

        // Also verify `submit_slot_f16_slabs` produces BIT-EXACT outputs vs `submit_slot`!
        let mut slab_states = vec![0u16; states.len() * STATE_K_PAD];
        let mut slab_actions = Vec::new();
        let mut slab_lens = Vec::with_capacity(states.len());
        let mut slab_pcs = Vec::with_capacity(states.len());
        for (i, (sf, af, pc)) in states.iter().enumerate() {
            let s_row = &mut slab_states[i * STATE_K_PAD..(i + 1) * STATE_K_PAD];
            pack_f32_to_f16_sat_padded(sf, s_row);
            let mut a_buf = [0u16; ACT_K_PAD];
            for act in af {
                pack_f32_to_f16_sat_padded(act, &mut a_buf);
                slab_actions.extend_from_slice(&a_buf);
            }
            slab_lens.push(af.len() as u16);
            slab_pcs.push(*pc as u8);
        }
        let mid = states.len() / 2;
        let t_mid: usize = slab_lens[..mid].iter().map(|&k| usize::from(k)).sum();
        let slice0 = MetalF16SlabSlice {
            states_f16: &slab_states[..mid * STATE_K_PAD],
            actions_f16: &slab_actions[..t_mid * ACT_K_PAD],
            tok_lens: &slab_lens[..mid],
            player_counts: &slab_pcs[..mid],
        };
        let slice1 = MetalF16SlabSlice {
            states_f16: &slab_states[mid * STATE_K_PAD..],
            actions_f16: &slab_actions[t_mid * ACT_K_PAD..],
            tok_lens: &slab_lens[mid..],
            player_counts: &slab_pcs[mid..],
        };
        let slab_inflight = engine.submit_slot_f16_slabs(1, &[slice0, slice1]);
        let slab_out = engine.finish_slot(slab_inflight);
        assert_eq!(slab_out.len(), gpu_out.len());
        for (i, ((gv, gl), (sv, sl))) in gpu_out.iter().zip(slab_out.iter()).enumerate() {
            assert_eq!(gv, sv, "slab value mismatch at item {i}");
            assert_eq!(gl, sl, "slab logits mismatch at item {i}");
        }

        let mut max_v_err = 0.0f32;
        let mut max_p_err = 0.0f32;
        let mut max_l_err = 0.0f32;
        let mut top1_total = 0usize;
        let mut top1_match = 0usize;

        for (i, ((sf, af, pc), (gv, gl))) in states.iter().zip(gpu_out.iter()).enumerate() {
            let (cv, cl, cp) = net.evaluate_with_logits(sf, af, *pc);
            for p in 0..MAX_PLAYERS {
                assert!(gv[p].is_finite(), "NaN/Inf value at item {i} p={p}");
                let err = (gv[p] - cv[p]).abs();
                if err > max_v_err {
                    max_v_err = err;
                }
            }
            assert_eq!(gl.len(), cl.len());
            if !gl.is_empty() {
                let gmax = gl.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                let gexps: Vec<f32> = gl.iter().map(|&x| (x - gmax).exp()).collect();
                let gsum: f32 = gexps.iter().sum();
                let gp: Vec<f32> = gexps.iter().map(|&e| e / gsum.max(1e-12)).collect();
                for j in 0..gl.len() {
                    assert!(gl[j].is_finite(), "NaN/Inf logit at item {i} j={j}");
                    max_l_err = max_l_err.max((gl[j] - cl[j]).abs());
                    max_p_err = max_p_err.max((gp[j] - cp[j]).abs());
                }
                if gl.len() >= 2 {
                    top1_total += 1;
                    let ga = gl
                        .iter()
                        .enumerate()
                        .max_by(|a, b| a.1.total_cmp(b.1))
                        .map(|x| x.0);
                    let ca = cl
                        .iter()
                        .enumerate()
                        .max_by(|a, b| a.1.total_cmp(b.1))
                        .map(|x| x.0);
                    if ga == ca {
                        top1_match += 1;
                    }
                }
            }
        }

        let top1_pct = 100.0 * (top1_match as f64) / (top1_total.max(1) as f64);
        eprintln!(
            "[metal-fp16] parity over {} states (incl. K=0..=64 edge sweep): max_v_err={max_v_err:.5}, max_p_err={max_p_err:.5}, max_l_err={max_l_err:.5}, top1={top1_match}/{top1_total} ({top1_pct:.2}%)",
            states.len()
        );
        assert!(max_v_err < 4e-3, "value max err too large: {max_v_err}");
        assert!(max_p_err < 1.5e-2, "prior max err too large: {max_p_err}");
        assert!(top1_pct >= 98.5, "top-1 agreement too low: {top1_pct:.2}%");

        // Cross-batch invariance: verify both a small-K state AND the K=64 FlashAttention state!
        for probe_idx in [7.min(states.len() - 2), states.len() - 1] {
            let solo = engine.eval_batch(&[inputs[probe_idx]]);
            for p in 0..MAX_PLAYERS {
                assert!(
                    (solo[0].0[p] - gpu_out[probe_idx].0[p]).abs() < 1e-5,
                    "cross-batch value drift at idx={probe_idx} p={p}: {} vs {}",
                    solo[0].0[p],
                    gpu_out[probe_idx].0[p]
                );
            }
            for (j, (&a, &b)) in solo[0].1.iter().zip(gpu_out[probe_idx].1.iter()).enumerate() {
                assert!(
                    (a - b).abs() < 1e-4,
                    "cross-batch logit drift at idx={probe_idx} j={j}: {a} vs {b}"
                );
            }
        }

        // Throughput benchmark: realistic live K=64 pre-packed FP16 slabs (B=512, B=1024) + mixed K!
        let k64_state = states.last().expect("K=64 state");
        assert_eq!(k64_state.1.len(), 64);
        let mut s64 = [0u16; STATE_K_PAD];
        pack_f32_to_f16_sat_padded(&k64_state.0, &mut s64);
        let mut a64 = Vec::with_capacity(64 * ACT_K_PAD);
        let mut a_buf = [0u16; ACT_K_PAD];
        for act in &k64_state.1 {
            pack_f32_to_f16_sat_padded(act, &mut a_buf);
            a64.extend_from_slice(&a_buf);
        }
        for &bs in &[512usize, 1024] {
            let mut b_states = Vec::with_capacity(bs * STATE_K_PAD);
            let mut b_actions = Vec::with_capacity(bs * 64 * ACT_K_PAD);
            for _ in 0..bs {
                b_states.extend_from_slice(&s64);
                b_actions.extend_from_slice(&a64);
            }
            let b_lens = vec![64u16; bs];
            let b_pcs = vec![k64_state.2 as u8; bs];
            let sl = MetalF16SlabSlice {
                states_f16: &b_states,
                actions_f16: &b_actions,
                tok_lens: &b_lens,
                player_counts: &b_pcs,
            };
            let warm = engine.submit_slot_f16_slabs(0, &[sl]);
            let _ = engine.finish_slot(warm);
            let iters = 30usize;
            let tb = Instant::now();
            let mut prev = engine.submit_slot_f16_slabs(0, &[sl]);
            for it in 1..iters {
                let next = engine.submit_slot_f16_slabs(it & 1, &[sl]);
                let _ = engine.finish_slot(prev);
                prev = next;
            }
            let _ = engine.finish_slot(prev);
            let sec = tb.elapsed().as_secs_f64();
            let eps = (iters * bs) as f64 / sec;
            eprintln!(
                "[metal-fp16] BENCH K=64 SLAB B={bs:4} (T={:5}): {:.2} ms/batch -> {:7.0} evals/s",
                bs * 64,
                (sec / iters as f64) * 1000.0,
                eps
            );
        }
    }

    #[test]
    fn metal_fp16_multi_ruleset_film_dedup_and_small_vs_large_gemm_parity() {
        let device = burn::prelude::Device::default();
        let mut net = crate::model::LabyrinthNet::new(
            &crate::model::LabyrinthNetConfig::new(),
            &device,
        )
        .to_fast_net();
        for blk in &mut net.res_blocks {
            for (i, w) in blk.film_fc.w_t.iter_mut().enumerate() {
                *w = ((i % 19) as f32 - 9.0) * 0.012;
            }
        }
        let Some(engine) = MetalFastNetEngine::try_new(&net) else {
            return;
        };

        // Construct 12 distinct ruleset encodings interleaved across small-M (B=96 <= 256 -> 16x32)
        // and large-M (B=320 > 256 -> 32x64) batches and verify exact parity against FP32 FastNet!
        let mut rulesets = Vec::new();
        for r in 0..12usize {
            let mut rs = RulesetConfig::canonical();
            rs.command_steps = if (r % 2) == 0 { 5 } else { 3 };
            rs.optional_power = (r & 1) != 0;
            rs.match_points = if (r & 2) != 0 { 3 } else { 1 };
            rs.dead_end_penalty = if (r & 4) != 0 { -1 } else { 0 };
            rulesets.push(rs);
        }
        let mut pool = Vec::new();
        for (ri, rs) in rulesets.iter().enumerate() {
            let st = create_game(&format!("dedup-{ri}"), 2 + (ri % 3), 20, rs.clone(), None)
                .expect("valid game");
            let mut rng = 1000 + ri as u32;
            let cands = get_candidate_actions(&st, &mut rng);
            let sf = encode_state(&st);
            let af = encode_actions(&st, &cands);
            pool.push((sf, af, st.players.len()));
        }

        for &batch_b in &[96usize, 320usize, 960usize] {
            let batch_items: Vec<MetalLeafInput<'_>> = (0..batch_b)
                .map(|i| {
                    let (sf, af, pc) = &pool[(i * 7 + (i / 12)) % pool.len()];
                    MetalLeafInput {
                        state: sf,
                        actions: af,
                        player_count: *pc,
                    }
                })
                .collect();
            let out = engine.eval_batch(&batch_items);
            assert_eq!(out.len(), batch_b);
            for (i, (inp, (gv, gl))) in batch_items.iter().zip(out.iter()).enumerate() {
                let (cv, cl, _) = net.evaluate_with_logits(inp.state, inp.actions, inp.player_count);
                for p in 0..MAX_PLAYERS {
                    let err = (gv[p] - cv[p]).abs();
                    assert!(
                        err < 0.015,
                        "B={batch_b} item {i} p={p} val err {err} (gpu={} cpu={})",
                        gv[p],
                        cv[p]
                    );
                }
                assert_eq!(gl.len(), cl.len());
                for (j, (&a, &b)) in gl.iter().zip(cl.iter()).enumerate() {
                    let err = (a - b).abs();
                    assert!(
                        err < 0.10,
                        "B={batch_b} item {i} act {j} logit err {err} (gpu={a} cpu={b})"
                    );
                }
            }
        }
    }

    #[test]
    #[should_panic(expected = "non-finite")]
    fn metal_try_new_rejects_non_finite_weights() {
        let mut net = FastNet::deterministic_random(7);
        net.res_blocks[2].film_fc.w_t[0] = f32::NAN;
        let _ = MetalFastNetEngine::try_new(&net);
    }
}
