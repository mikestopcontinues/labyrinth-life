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
use labyrinth_ai::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, RULE_DIM, STATE_DIM};
use labyrinth_ai::fast_net::{
    ACTION_HIDDEN_DIM, ATTN_HEADS, FastLayerNorm, FastLinear, HIDDEN_DIM, NUM_RES_BLOCKS,
    RULE_HIDDEN_DIM, f32_to_f16,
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
/// Maximum packed action tokens (`sum K_b`) in one Metal batch.
pub const METAL_MAX_T: usize = 32_768;

const _: () = assert!(
    MAX_CANDIDATE_ACTIONS <= 64,
    "ragged_mha threadgroup Ks/Vs[64][32] requires MAX_CANDIDATE_ACTIONS <= 64"
);
const _: () = assert!(
    METAL_MAX_B.is_multiple_of(32) && METAL_MAX_T.is_multiple_of(32),
    "direct simdgroup_load GEMM requires METAL_MAX_B and METAL_MAX_T to be multiples of 32"
);
const _: () = assert!(
    STATE_DIM.is_multiple_of(4)
        && RULE_DIM.is_multiple_of(4)
        && ACTION_DIM.is_multiple_of(4)
        && HIDDEN_DIM == 512
        && ACTION_HIDDEN_DIM == 128
        && NUM_RES_BLOCKS == 6,
    "Wave 4 vectorized Metal kernels require exact 4-aligned dims, HIDDEN=512, ACT=128, 6 ResBlocks"
);

const RULE_K_PAD: usize = RULE_DIM.div_ceil(32) * 32;
const STATE_K_PAD: usize = STATE_DIM.div_ceil(32) * 32;
const ACT_K_PAD: usize = ACTION_DIM.div_ceil(32) * 32;
const VAL_OUT_PAD: usize = MAX_PLAYERS.div_ceil(32) * 32;
const ALL_FILM_OUT_DIM: usize = NUM_RES_BLOCKS * HIDDEN_DIM * 2;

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

struct PrepParams {
    uint count;
    uint in_dim4;
    uint pad_dim4;
    uint rule_dim4;
    uint rule_pad_dim4;
};

// Vectorized float4 -> half4 conversion for states [B, in_dim] -> [B, pad_dim] and rule_in [B, rule_pad_dim]
kernel void prep_states_f32_to_f16(
    device const float4* states_in [[buffer(0)]],
    device half4* states_out [[buffer(1)]],
    device half4* rule_out [[buffer(2)]],
    constant PrepParams& p [[buffer(3)]],
    uint2 gid [[thread_position_in_grid]]
) {
    uint col4 = gid.x;
    uint row = gid.y;
    if (row >= p.count || col4 >= p.pad_dim4) return;
    float4 v = (col4 < p.in_dim4) ? states_in[row * p.in_dim4 + col4] : float4(0.0f);
    half4 hv = to_half4_sat(v);
    states_out[row * p.pad_dim4 + col4] = hv;
    if (col4 < p.rule_pad_dim4) {
        rule_out[row * p.rule_pad_dim4 + col4] = (col4 < p.rule_dim4) ? hv : half4(half(0.0f));
    }
}

// Vectorized float4 -> half4 conversion for packed actions [T, in_dim] -> [T, pad_dim]
kernel void prep_actions_f32_to_f16(
    device const float4* actions_in [[buffer(0)]],
    device half4* actions_out [[buffer(1)]],
    constant PrepParams& p [[buffer(2)]],
    uint2 gid [[thread_position_in_grid]]
) {
    uint col4 = gid.x;
    uint row = gid.y;
    if (row >= p.count || col4 >= p.pad_dim4) return;
    float4 v = (col4 < p.in_dim4) ? actions_in[row * p.in_dim4 + col4] : float4(0.0f);
    actions_out[row * p.pad_dim4 + col4] = to_half4_sat(v);
}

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

// 1-simdgroup (32-thread) register-resident LayerNorm on dim=128 (ZERO TG memory, ZERO barriers, 1 global load!)
kernel void layernorm_128_f16_plain(
    device const half* x [[buffer(0)]],
    device const float* gamma [[buffer(1)]],
    device const float* beta [[buffer(2)]],
    device half* out [[buffer(3)]],
    constant LnParams& p [[buffer(4)]],
    uint tgid [[threadgroup_position_in_grid]],
    uint lane [[thread_index_in_threadgroup]]
) {
    if (tgid >= p.rows) return;
    uint base4 = tgid * 32u + lane;
    float4 v = float4(((device const half4*)x)[base4]);
    float mean = simd_sum(v.x + v.y + v.z + v.w) * (1.0f / 128.0f);
    float4 d = v - mean;
    float inv_std = rsqrt(simd_sum(dot(d, d)) * (1.0f / 128.0f) + p.eps);
    float4 g = ((device const float4*)gamma)[lane];
    float4 b = ((device const float4*)beta)[lane];
    ((device half4*)out)[base4] = to_half4_sat(d * inv_std * g + b);
}

// 1-simdgroup (32-thread) register-resident LayerNorm on dim=512 (4x float4/lane, ZERO TG memory, 1 global load!)
kernel void layernorm_512_f16_plain(
    device const half* x [[buffer(0)]],
    device const float* gamma [[buffer(1)]],
    device const float* beta [[buffer(2)]],
    device half* out [[buffer(3)]],
    constant LnParams& p [[buffer(4)]],
    uint tgid [[threadgroup_position_in_grid]],
    uint lane [[thread_index_in_threadgroup]]
) {
    if (tgid >= p.rows) return;
    device const half4* x4 = (device const half4*)(x + tgid * 512u);
    device half4* o4 = (device half4*)(out + tgid * 512u);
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
    uint lane [[thread_index_in_threadgroup]]
) {
    if (tgid >= p.rows) return;
    device const half4* x4 = (device const half4*)(x + tgid * 512u);
    device half4* o4 = (device half4*)(out + tgid * 512u);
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

// 1-simdgroup fused ResBlock ln2 + FiLM(1 + gamma, beta) + GELU in-place on [B, 512]
// Reads fused `all_film` [B, 6144] at `tgid * 6144 + blk_idx * 1024`.
kernel void layernorm_512_film_gelu_f16(
    device half* s2 [[buffer(0)]],
    device const float* gamma [[buffer(1)]],
    device const float* beta [[buffer(2)]],
    device const half* all_film [[buffer(3)]],
    constant LnParams& p [[buffer(4)]],
    uint tgid [[threadgroup_position_in_grid]],
    uint lane [[thread_index_in_threadgroup]]
) {
    if (tgid >= p.rows) return;
    device half4* s4 = (device half4*)(s2 + tgid * 512u);
    uint fbase = tgid * 6144u + p.blk_idx * 1024u;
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

// 1-simdgroup 2-in-1 fused kernel on packed tokens [T, 128]:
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
    uint lane [[thread_index_in_threadgroup]]
) {
    if (tgid >= p.rows) return;
    uint base4 = tgid * 32u + lane;
    float4 v = float4(((device const half4*)tokens)[base4]);
    float mean1 = simd_sum(v.x + v.y + v.z + v.w) * (1.0f / 128.0f);
    float4 d1 = v - mean1;
    float inv_std1 = rsqrt(simd_sum(dot(d1, d1)) * (1.0f / 128.0f) + p.eps1);

    uint owner = tok_owner[tgid];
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

// Exact FlashAttention-style ragged 4-head (hd=32) self-attention over packed tokens!
// Grid: (B, 4, 1) threadgroups, 32 threads/threadgroup (1 Apple Silicon simdgroup == 32 == head_dim!).
kernel void ragged_mha_4h_32d_f16(
    device const half* qkv [[buffer(0)]],
    device const uint* tok_offset [[buffer(1)]],
    device const uint* tok_len [[buffer(2)]],
    device half* attn_concat [[buffer(3)]],
    uint2 tgid [[threadgroup_position_in_grid]],
    uint lane [[thread_index_in_threadgroup]]
) {
    uint b = tgid.x;
    uint h = tgid.y;
    uint start = tok_offset[b];
    uint k_len = tok_len[b];
    if (k_len == 0u) return;

    threadgroup half Ks[64][32];
    threadgroup half Vs[64][32];
    uint h_off = h * 32u;

    for (uint j = 0; j < k_len; ++j) {
        uint row_base = (start + j) * 384u;
        Ks[j][lane] = qkv[row_base + 128u + h_off + lane];
        Vs[j][lane] = qkv[row_base + 256u + h_off + lane];
    }
    simdgroup_barrier(mem_flags::mem_threadgroup);

    for (uint i = 0; i < k_len; ++i) {
        // Pre-scale q_d by 1/sqrt(32) once per query instead of inside the k_len^2 inner loop!
        float q_d = float(qkv[(start + i) * 384u + h_off + lane]) * 0.17677669529663689f;
        float m_val = 0.0f;
        float l_val = 0.0f;
        float acc = 0.0f;
        for (uint j = 0; j < k_len; ++j) {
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
}

// Masked FP32 value softmax: v_logits [B, 32] -> v_probs [B, 6]
kernel void val_softmax_f32(
    device const float* v_logits [[buffer(0)]],
    device const uint* player_counts [[buffer(1)]],
    device float* v_probs [[buffer(2)]],
    constant PrepParams& p [[buffer(3)]],
    uint gid [[thread_position_in_grid]]
) {
    if (gid >= p.count) return;
    uint pc = clamp(player_counts[gid], 1u, 6u);
    uint in_base = gid * 32u;
    uint out_base = gid * 6u;
    float mx = v_logits[in_base];
    for (uint i = 1u; i < pc; ++i) {
        mx = max(mx, v_logits[in_base + i]);
    }
    float sm = 0.0f;
    float tmp[6];
    for (uint i = 0u; i < pc; ++i) {
        tmp[i] = exp(v_logits[in_base + i] - mx);
        sm += tmp[i];
    }
    float inv = 1.0f / max(sm, 1e-12f);
    for (uint i = 0u; i < 6u; ++i) {
        v_probs[out_base + i] = (i < pc) ? (tmp[i] * inv) : 0.0f;
    }
}

// Final action logit dot product: score_h [T, 64] . act_out_w [64] + act_out_b[0] -> logits [T]
// 64 threads per TG = 64 tokens per TG (64x fewer threadgroups than 1-TG-per-token), cached w4[16] + half4 loads!
kernel void act_out_dot_f32(
    device const half* score_h [[buffer(0)]],
    device const float* act_out_w [[buffer(1)]],
    device const float* act_out_b [[buffer(2)]],
    device float* logits_out [[buffer(3)]],
    constant PrepParams& p [[buffer(4)]],
    uint gid [[thread_position_in_grid]],
    uint tid [[thread_index_in_threadgroup]]
) {
    threadgroup float4 w4[16];
    if (tid < 16u) {
        w4[tid] = ((device const float4*)act_out_w)[tid];
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (gid >= p.count) return;
    device const half4* s4 = (device const half4*)(score_h + gid * 64u);
    float acc = act_out_b[0];
    for (uint i = 0u; i < 16u; ++i) {
        acc += dot(float4(s4[i]), w4[i]);
    }
    logits_out[gid] = acc;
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

#[repr(C)]
#[derive(Clone, Copy)]
struct PrepParams {
    count: u32,
    in_dim4: u32,
    pad_dim4: u32,
    rule_dim4: u32,
    rule_pad_dim4: u32,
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
    prep_states: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    prep_actions: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_plain: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_gelu: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_resid: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gemm_f32: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    ln128_plain: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    ln512_plain: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    ln512_gelu: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    ln512_film_gelu: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    act_ln1_add_state_gelu_and_attn_ln: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    ragged_mha: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    val_softmax: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    act_out_dot: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
}

struct MetalSlot {
    // Host-written inputs (`MTLStorageModeShared` zero-copy unified memory)
    states_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    actions_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    tok_offset_u32: Retained<ProtocolObject<dyn MTLBuffer>>,
    tok_len_u32: Retained<ProtocolObject<dyn MTLBuffer>>,
    tok_owner_u32: Retained<ProtocolObject<dyn MTLBuffer>>,
    player_counts_u32: Retained<ProtocolObject<dyn MTLBuffer>>,

    // Intermediate GPU-only FP16/FP32 activations (`MTLStorageModePrivate` — zero CPU coherency overhead!)
    states_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    rule_in_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    rule_emb_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    ha_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    hb_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    s1_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    s2_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    all_film_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    vh_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    v_logits_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    s_proj_f16: Retained<ProtocolObject<dyn MTLBuffer>>,

    actions_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    tokens_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    ln_tokens_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    qkv_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    attn_concat_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    ffn_h_f16: Retained<ProtocolObject<dyn MTLBuffer>>,
    score_h_f16: Retained<ProtocolObject<dyn MTLBuffer>>,

    // Host-read outputs (`MTLStorageModeShared` zero-copy unified memory)
    v_probs_out_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
    logits_out_f32: Retained<ProtocolObject<dyn MTLBuffer>>,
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

/// Packed leaf input slice for `MetalFastNetEngine`.
#[derive(Clone, Copy)]
pub struct MetalLeafInput<'a> {
    pub state: &'a [f32; STATE_DIM],
    pub actions: &'a [[f32; ACTION_DIM]],
    pub player_count: usize,
}

fn alloc_shared_buf(
    device: &ProtocolObject<dyn MTLDevice>,
    bytes: usize,
) -> Retained<ProtocolObject<dyn MTLBuffer>> {
    let aligned = bytes.max(64);
    device
        .newBufferWithLength_options(aligned, MTLResourceOptions::StorageModeShared)
        .expect("allocate Metal shared buffer")
}

fn alloc_private_buf(
    device: &ProtocolObject<dyn MTLDevice>,
    bytes: usize,
) -> Retained<ProtocolObject<dyn MTLBuffer>> {
    let aligned = bytes.max(64);
    device
        .newBufferWithLength_options(aligned, MTLResourceOptions::StorageModePrivate)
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
    let k_pad = lin.in_dim.div_ceil(32) * 32;
    let n_pad = lin.out_dim.div_ceil(32) * 32;
    // FastLinear stores w_t as `[out_dim, in_dim]`. Transpose to `[k_pad, n_pad]` FP16 once on upload!
    let mut w_f16 = vec![0u16; k_pad * n_pad];
    for n in 0..lin.out_dim {
        let row = &lin.w_t[n * lin.in_dim..(n + 1) * lin.in_dim];
        for (k, &v) in row.iter().enumerate() {
            w_f16[k * n_pad + n] = f32_to_f16(v);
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
        let n_off = bi * per_blk_n;
        for n_local in 0..per_blk_n {
            let row = &rb.film_fc.w_t[n_local * RULE_HIDDEN_DIM..(n_local + 1) * RULE_HIDDEN_DIM];
            let n_glob = n_off + n_local;
            for (k, &v) in row.iter().enumerate() {
                w_f16[k * n_pad + n_glob] = f32_to_f16(v);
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
            states_f32: alloc_shared_buf(device, METAL_MAX_B * STATE_DIM * 4),
            actions_f32: alloc_shared_buf(device, METAL_MAX_T * ACTION_DIM * 4),
            tok_offset_u32: alloc_shared_buf(device, METAL_MAX_B * 4),
            tok_len_u32: alloc_shared_buf(device, METAL_MAX_B * 4),
            tok_owner_u32: alloc_shared_buf(device, METAL_MAX_T * 4),
            player_counts_u32: alloc_shared_buf(device, METAL_MAX_B * 4),

            states_f16: alloc_private_buf(device, METAL_MAX_B * STATE_K_PAD * 2),
            rule_in_f16: alloc_private_buf(device, METAL_MAX_B * RULE_K_PAD * 2),
            rule_emb_f16: alloc_private_buf(device, METAL_MAX_B * RULE_HIDDEN_DIM * 2),
            ha_f16: alloc_private_buf(device, METAL_MAX_B * HIDDEN_DIM * 2),
            hb_f16: alloc_private_buf(device, METAL_MAX_B * HIDDEN_DIM * 2),
            s1_f16: alloc_private_buf(device, METAL_MAX_B * HIDDEN_DIM * 2),
            s2_f16: alloc_private_buf(device, METAL_MAX_B * HIDDEN_DIM * 2),
            all_film_f16: alloc_private_buf(device, METAL_MAX_B * ALL_FILM_OUT_DIM * 2),
            vh_f16: alloc_private_buf(device, METAL_MAX_B * ACTION_HIDDEN_DIM * 2),
            v_logits_f32: alloc_private_buf(device, METAL_MAX_B * VAL_OUT_PAD * 4),
            s_proj_f16: alloc_private_buf(device, METAL_MAX_B * ACTION_HIDDEN_DIM * 2),

            actions_f16: alloc_private_buf(device, METAL_MAX_T * ACT_K_PAD * 2),
            tokens_f16: alloc_private_buf(device, METAL_MAX_T * ACTION_HIDDEN_DIM * 2),
            ln_tokens_f16: alloc_private_buf(device, METAL_MAX_T * ACTION_HIDDEN_DIM * 2),
            qkv_f16: alloc_private_buf(device, METAL_MAX_T * (ACTION_HIDDEN_DIM * 3) * 2),
            attn_concat_f16: alloc_private_buf(device, METAL_MAX_T * ACTION_HIDDEN_DIM * 2),
            ffn_h_f16: alloc_private_buf(device, METAL_MAX_T * ACTION_HIDDEN_DIM * 2),
            score_h_f16: alloc_private_buf(device, METAL_MAX_T * 64 * 2),

            v_probs_out_f32: alloc_shared_buf(device, METAL_MAX_B * MAX_PLAYERS * 4),
            logits_out_f32: alloc_shared_buf(device, METAL_MAX_T * 4),
        }
    }
}

fn validate_linear(name: &str, lin: &FastLinear, expected_in: usize, expected_out: usize) {
    assert_eq!(
        lin.in_dim, expected_in,
        "MetalFastNetEngine: {name}.in_dim={} != expected {expected_in}",
        lin.in_dim
    );
    assert_eq!(
        lin.out_dim, expected_out,
        "MetalFastNetEngine: {name}.out_dim={} != expected {expected_out}",
        lin.out_dim
    );
    assert_eq!(
        lin.w_t.len(),
        expected_in * expected_out,
        "MetalFastNetEngine: {name}.w_t.len() mismatch"
    );
    assert_eq!(
        lin.b.len(),
        expected_out,
        "MetalFastNetEngine: {name}.b.len() mismatch"
    );
}

fn validate_ln(name: &str, ln: &FastLayerNorm, expected_dim: usize) {
    assert_eq!(
        ln.gamma.len(),
        expected_dim,
        "MetalFastNetEngine: {name}.gamma.len()={} != expected {expected_dim}",
        ln.gamma.len()
    );
    assert_eq!(
        ln.beta.len(),
        expected_dim,
        "MetalFastNetEngine: {name}.beta.len()={} != expected {expected_dim}",
        ln.beta.len()
    );
}

/// Native Apple Silicon Metal FP16 Packed-Token Inference Engine with 2 RAII-guarded ping-pong slots.
pub struct MetalFastNetEngine {
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pipelines: MetalPipelines,
    weights: MetalWeights,
    slots: [MetalSlot; 2],
    slot_busy: Arc<[AtomicBool; 2]>,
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

        autoreleasepool(|_| {
            let device = MTLCreateSystemDefaultDevice()?;
            let queue = device.newCommandQueue()?;

            let src = NSString::from_str(MSL_SOURCE);
            let lib = device
                .newLibraryWithSource_options_error(&src, None)
                .unwrap_or_else(|e| panic!("compile Metal MSL library failed: {e:?}"));

            let pipelines = MetalPipelines {
                prep_states: build_pipeline(&device, &lib, "prep_states_f32_to_f16"),
                prep_actions: build_pipeline(&device, &lib, "prep_actions_f32_to_f16"),
                gemm_plain: build_pipeline(&device, &lib, "gemm_f16_plain"),
                gemm_gelu: build_pipeline(&device, &lib, "gemm_f16_gelu"),
                gemm_resid: build_pipeline(&device, &lib, "gemm_f16_resid"),
                gemm_f32: build_pipeline(&device, &lib, "gemm_f16_to_f32"),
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
                val_softmax: build_pipeline(&device, &lib, "val_softmax_f32"),
                act_out_dot: build_pipeline(&device, &lib, "act_out_dot_f32"),
            };

            let blit_cmd = queue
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
                queue,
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

    fn dispatch_gemm(
        enc: &ProtocolObject<dyn MTLComputeCommandEncoder>,
        pipe: &ProtocolObject<dyn MTLComputePipelineState>,
        a: &ProtocolObject<dyn MTLBuffer>,
        lin: &MetalLinear,
        c: &ProtocolObject<dyn MTLBuffer>,
        m: usize,
    ) {
        if m == 0 {
            return;
        }
        debug_assert!(
            lin.n_pad.is_multiple_of(64),
            "32x64 GEMM requires n_pad % 64 == 0, got {}",
            lin.n_pad
        );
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
        let tg = MTLSize {
            width: lin.n_pad / 64,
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

    fn dispatch_gemm_f32_32x32(
        &self,
        enc: &ProtocolObject<dyn MTLComputeCommandEncoder>,
        a: &ProtocolObject<dyn MTLBuffer>,
        lin: &MetalLinear,
        c: &ProtocolObject<dyn MTLBuffer>,
        m: usize,
    ) {
        if m == 0 {
            return;
        }
        enc.setComputePipelineState(&self.pipelines.gemm_f32);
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
        let tg = MTLSize {
            width: lin.n_pad / 32,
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
        debug_assert!(
            lin.n_pad.is_multiple_of(64),
            "32x64 GEMM resid requires n_pad % 64 == 0, got {}",
            lin.n_pad
        );
        enc.setComputePipelineState(&self.pipelines.gemm_resid);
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
        let tg = MTLSize {
            width: lin.n_pad / 64,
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
            width: rows,
            height: 1,
            depth: 1,
        };
        let tptg = MTLSize {
            width: 32,
            height: 1,
            depth: 1,
        };
        enc.dispatchThreadgroups_threadsPerThreadgroup(tg, tptg);
    }

    /// Packs `items` into `slots[slot_idx]` and commits ONE asynchronous concurrent Metal command buffer.
    /// Runtime-enforces exclusive slot ownership via `slot_busy` so safe Rust can NEVER race CPU
    /// packing against an active GPU command buffer on the same `MTLStorageModeShared` slot!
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

        autoreleasepool(|_| {
            let slot = &self.slots[slot_idx];
            let mut tok_lens = Vec::with_capacity(b);
            let mut t_total = 0usize;

            // SAFETY: `slot_busy[slot_idx]` is exclusively owned by this call until `finish_slot`
            // (or `MetalInFlight::drop` after `waitUntilCompleted`), and all bounds are pre-checked.
            unsafe {
                let states_dst = slot.states_f32.contents().as_ptr().cast::<f32>();
                let actions_dst = slot.actions_f32.contents().as_ptr().cast::<f32>();
                let tok_off_dst = slot.tok_offset_u32.contents().as_ptr().cast::<u32>();
                let tok_len_dst = slot.tok_len_u32.contents().as_ptr().cast::<u32>();
                let tok_owner_dst = slot.tok_owner_u32.contents().as_ptr().cast::<u32>();
                let pc_dst = slot.player_counts_u32.contents().as_ptr().cast::<u32>();

                for (bi, item) in items.iter().enumerate() {
                    std::ptr::copy_nonoverlapping(
                        item.state.as_ptr(),
                        states_dst.add(bi * STATE_DIM),
                        STATE_DIM,
                    );
                    let k = item.actions.len();
                    *tok_off_dst.add(bi) = t_total as u32;
                    *tok_len_dst.add(bi) = k as u32;
                    *pc_dst.add(bi) = item.player_count.clamp(1, MAX_PLAYERS) as u32;
                    if k > 0 {
                        std::ptr::copy_nonoverlapping(
                            item.actions.as_ptr().cast::<f32>(),
                            actions_dst.add(t_total * ACTION_DIM),
                            k * ACTION_DIM,
                        );
                        for j in 0..k {
                            *tok_owner_dst.add(t_total + j) = bi as u32;
                        }
                        t_total += k;
                    }
                    tok_lens.push(k);
                }
            }

            let cmd_buf = self
                .queue
                .commandBuffer()
                .expect("allocate Metal command buffer");
            let enc = cmd_buf
                .computeCommandEncoderWithDispatchType(MTLDispatchType::Concurrent)
                .expect("create Metal concurrent compute command encoder");

            // Stage 0 (Concurrent): prep_states || prep_actions (disjoint outputs)
            {
                enc.setComputePipelineState(&self.pipelines.prep_states);
                set_buf(&enc, &slot.states_f32, 0);
                set_buf(&enc, &slot.states_f16, 1);
                set_buf(&enc, &slot.rule_in_f16, 2);
                set_params(
                    &enc,
                    &PrepParams {
                        count: b as u32,
                        in_dim4: (STATE_DIM / 4) as u32,
                        pad_dim4: (STATE_K_PAD / 4) as u32,
                        rule_dim4: (RULE_DIM / 4) as u32,
                        rule_pad_dim4: (RULE_K_PAD / 4) as u32,
                    },
                    3,
                );
                enc.dispatchThreadgroups_threadsPerThreadgroup(
                    MTLSize {
                        width: (STATE_K_PAD / 4).div_ceil(32),
                        height: b.div_ceil(4),
                        depth: 1,
                    },
                    MTLSize {
                        width: 32,
                        height: 4,
                        depth: 1,
                    },
                );
            }
            if t_total > 0 {
                enc.setComputePipelineState(&self.pipelines.prep_actions);
                set_buf(&enc, &slot.actions_f32, 0);
                set_buf(&enc, &slot.actions_f16, 1);
                set_params(
                    &enc,
                    &PrepParams {
                        count: t_total as u32,
                        in_dim4: (ACTION_DIM / 4) as u32,
                        pad_dim4: (ACT_K_PAD / 4) as u32,
                        rule_dim4: 0,
                        rule_pad_dim4: 0,
                    },
                    2,
                );
                enc.dispatchThreadgroups_threadsPerThreadgroup(
                    MTLSize {
                        width: (ACT_K_PAD / 4).div_ceil(32),
                        height: t_total.div_ceil(4),
                        depth: 1,
                    },
                    MTLSize {
                        width: 32,
                        height: 4,
                        depth: 1,
                    },
                );
            }
            enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

            // Stage 1 (Concurrent): rule_fc || in_fc || act_fc1 (100% disjoint reads & writes!)
            Self::dispatch_gemm(
                &enc,
                &self.pipelines.gemm_gelu,
                &slot.rule_in_f16,
                &self.weights.rule_fc,
                &slot.rule_emb_f16,
                b,
            );
            Self::dispatch_gemm(
                &enc,
                &self.pipelines.gemm_plain,
                &slot.states_f16,
                &self.weights.in_fc,
                &slot.hb_f16,
                b,
            );
            if t_total > 0 {
                Self::dispatch_gemm(
                    &enc,
                    &self.pipelines.gemm_plain,
                    &slot.actions_f16,
                    &self.weights.act_fc1,
                    &slot.tokens_f16,
                    t_total,
                );
            }
            enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

            // Stage 2 (Concurrent): Fused all_film_fc [B,64]->[B,6144] || in_ln+GELU (disjoint!)
            Self::dispatch_gemm(
                &enc,
                &self.pipelines.gemm_plain,
                &slot.rule_emb_f16,
                &self.weights.all_film_fc,
                &slot.all_film_f16,
                b,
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

            // Stage 3: 6x FiLM-Conditioned Pre-LN Residual Blocks (ping-pong ha <-> hb, all_film_f16 read-only)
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
                    &self.pipelines.gemm_plain,
                    &slot.s1_f16,
                    &blk.fc1,
                    &slot.s2_f16,
                    b,
                );
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                // 1-simdgroup fused ln2 + FiLM(all_film[blk_idx]) + GELU in-place on s2_f16
                {
                    enc.setComputePipelineState(&self.pipelines.ln512_film_gelu);
                    set_buf(&enc, &slot.s2_f16, 0);
                    set_buf(&enc, &blk.ln2.gamma_f32, 1);
                    set_buf(&enc, &blk.ln2.beta_f32, 2);
                    set_buf(&enc, &slot.all_film_f16, 3);
                    set_params(
                        &enc,
                        &LnParams {
                            rows: b as u32,
                            blk_idx: blk_idx as u32,
                            eps: blk.ln2.eps,
                        },
                        4,
                    );
                    enc.dispatchThreadgroups_threadsPerThreadgroup(
                        MTLSize {
                            width: b,
                            height: 1,
                            depth: 1,
                        },
                        MTLSize {
                            width: 32,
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
                &self.pipelines.gemm_gelu,
                &slot.s1_f16,
                &self.weights.val_fc1,
                &slot.vh_f16,
                b,
            );
            if t_total > 0 {
                Self::dispatch_gemm(
                    &enc,
                    &self.pipelines.gemm_plain,
                    &slot.s1_f16,
                    &self.weights.state_to_act,
                    &slot.s_proj_f16,
                    b,
                );
            }
            enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

            // Stage 6 (Concurrent): val_fc2(f32) || fused (act_ln1 + s_proj + GELU -> attn_ln)
            self.dispatch_gemm_f32_32x32(
                &enc,
                &slot.vh_f16,
                &self.weights.val_fc2,
                &slot.v_logits_f32,
                b,
            );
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
                        width: t_total,
                        height: 1,
                        depth: 1,
                    },
                    MTLSize {
                        width: 32,
                        height: 1,
                        depth: 1,
                    },
                );
            }
            enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

            // Stage 7 (Concurrent): val_softmax || attn_qkv (100% disjoint!)
            {
                enc.setComputePipelineState(&self.pipelines.val_softmax);
                set_buf(&enc, &slot.v_logits_f32, 0);
                set_buf(&enc, &slot.player_counts_u32, 1);
                set_buf(&enc, &slot.v_probs_out_f32, 2);
                set_params(
                    &enc,
                    &PrepParams {
                        count: b as u32,
                        in_dim4: 0,
                        pad_dim4: 0,
                        rule_dim4: 0,
                        rule_pad_dim4: 0,
                    },
                    3,
                );
                enc.dispatchThreadgroups_threadsPerThreadgroup(
                    MTLSize {
                        width: b.div_ceil(64),
                        height: 1,
                        depth: 1,
                    },
                    MTLSize {
                        width: 64,
                        height: 1,
                        depth: 1,
                    },
                );
            }
            if t_total > 0 {
                Self::dispatch_gemm(
                    &enc,
                    &self.pipelines.gemm_plain,
                    &slot.ln_tokens_f16,
                    &self.weights.attn_qkv,
                    &slot.qkv_f16,
                    t_total,
                );
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                // Stage 8: Ragged 4-head FlashAttention (1 simdgroup = 32 threads per (state, head))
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
                            width: 32,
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
                    &self.pipelines.gemm_gelu,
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

                Self::dispatch_gemm(
                    &enc,
                    &self.pipelines.gemm_gelu,
                    &slot.tokens_f16,
                    &self.weights.act_score,
                    &slot.score_h_f16,
                    t_total,
                );
                enc.memoryBarrierWithScope(MTLBarrierScope::Buffers);

                {
                    enc.setComputePipelineState(&self.pipelines.act_out_dot);
                    set_buf(&enc, &slot.score_h_f16, 0);
                    set_buf(&enc, &self.weights.act_out_w_f32, 1);
                    set_buf(&enc, &self.weights.act_out_b_f32, 2);
                    set_buf(&enc, &slot.logits_out_f32, 3);
                    set_params(
                        &enc,
                        &PrepParams {
                            count: t_total as u32,
                            in_dim4: 0,
                            pad_dim4: 0,
                            rule_dim4: 0,
                            rule_pad_dim4: 0,
                        },
                        4,
                    );
                    enc.dispatchThreadgroups_threadsPerThreadgroup(
                        MTLSize {
                            width: t_total.div_ceil(64),
                            height: 1,
                            depth: 1,
                        },
                        MTLSize {
                            width: 64,
                            height: 1,
                            depth: 1,
                        },
                    );
                }
            }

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

    /// Waits for `in_flight` to finish on GPU and reads zero-copy `f32` outputs from unified memory.
    /// Consumes `MetalInFlight` by value to enforce single-completion ownership of the slot!
    #[must_use]
    pub fn finish_slot(&self, mut in_flight: MetalInFlight) -> Vec<([f32; MAX_PLAYERS], Vec<f32>)> {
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
            let mut out = Vec::with_capacity(b_count);

            // SAFETY: `waitUntilCompleted` guarantees GPU writes to `v_probs_out_f32` and `logits_out_f32`
            // are globally visible on CPU unified memory while `slot_busy[slot_idx]` is still held.
            unsafe {
                let v_slice = std::slice::from_raw_parts(
                    slot.v_probs_out_f32.contents().as_ptr().cast::<f32>(),
                    b_count * MAX_PLAYERS,
                );
                let l_slice = std::slice::from_raw_parts(
                    slot.logits_out_f32.contents().as_ptr().cast::<f32>(),
                    t_count,
                );
                let mut offset = 0usize;
                for (bi, &k) in in_flight.tok_lens.iter().enumerate() {
                    let mut vp = [0.0f32; MAX_PLAYERS];
                    vp.copy_from_slice(&v_slice[bi * MAX_PLAYERS..(bi + 1) * MAX_PLAYERS]);
                    let logits = if k > 0 {
                        let v = l_slice[offset..offset + k].to_vec();
                        offset += k;
                        v
                    } else {
                        Vec::new()
                    };
                    out.push((vp, logits));
                }
            }
            in_flight.completed = true;
            self.slot_busy[slot_idx].store(false, Ordering::Release);
            out
        })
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
    use labyrinth_ai::encoder::{encode_actions, encode_state, get_candidate_actions};
    use labyrinth_rules::engine::{apply_action_mut, create_game};
    use labyrinth_rules::types::{GamePhase, HazardMoveMode, RulesetConfig, TurnOrderMode};
    use std::time::Instant;

    fn load_v9_net() -> FastNet {
        let bytes = std::fs::read("../../apps/playtest/public/models/alphazero-generalist-v9.laz")
            .expect("read alphazero-generalist-v9.laz");
        FastNet::from_bytes(&bytes).expect("decode v9.laz")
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
        // Also include an explicit K=0 edge case to verify zero-token states never crash!
        states.push((states[0].0, Vec::new(), states[0].2));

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
            "[metal-fp16] parity over {} states: max_v_err={max_v_err:.5}, max_p_err={max_p_err:.5}, max_l_err={max_l_err:.5}, top1={top1_match}/{top1_total} ({top1_pct:.2}%)",
            states.len()
        );
        assert!(max_v_err < 4e-3, "value max err too large: {max_v_err}");
        assert!(max_p_err < 1.5e-2, "prior max err too large: {max_p_err}");
        assert!(top1_pct >= 98.5, "top-1 agreement too low: {top1_pct:.2}%");

        // Cross-batch invariance: evaluating item 7 alone vs inside the full mixed-K batch MUST match!
        let probe_idx = 7.min(states.len() - 2);
        let solo = engine.eval_batch(&[inputs[probe_idx]]);
        for p in 0..MAX_PLAYERS {
            assert!(
                (solo[0].0[p] - gpu_out[probe_idx].0[p]).abs() < 1e-5,
                "cross-batch value drift at p={p}: {} vs {}",
                solo[0].0[p],
                gpu_out[probe_idx].0[p]
            );
        }
        for (j, (&a, &b)) in solo[0].1.iter().zip(gpu_out[probe_idx].1.iter()).enumerate() {
            assert!(
                (a - b).abs() < 1e-4,
                "cross-batch logit drift at j={j}: {a} vs {b}"
            );
        }

        // Quick throughput measurement on realistic packed batches (`B=256..2048`, double-buffered!)
        let mut bench_pool: Vec<MetalLeafInput<'_>> = Vec::with_capacity(2048);
        for i in 0..2048 {
            bench_pool.push(inputs[i % (inputs.len() - 1)]);
        }
        for &bs in &[256usize, 512, 1024, 1536, 2048] {
            let slice = &bench_pool[..bs];
            let avg_k: f64 =
                slice.iter().map(|x| x.actions.len() as f64).sum::<f64>() / (bs as f64);
            // Warmup
            let _ = engine.eval_batch(slice);
            let iters = 40usize;
            let tb = Instant::now();
            let mut prev = engine.submit_slot(0, slice);
            for it in 1..iters {
                let next = engine.submit_slot(it & 1, slice);
                let _ = engine.finish_slot(prev);
                prev = next;
            }
            let _ = engine.finish_slot(prev);
            let sec = tb.elapsed().as_secs_f64();
            let eps = (iters * bs) as f64 / sec;
            eprintln!(
                "[metal-fp16] BENCH B={bs:4} (mean K={avg_k:4.1}): {:.2} ms/batch -> {:7.0} evals/s",
                (sec / iters as f64) * 1000.0,
                eps
            );
        }
    }
}
