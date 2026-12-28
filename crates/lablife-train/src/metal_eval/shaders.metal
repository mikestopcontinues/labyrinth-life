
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

