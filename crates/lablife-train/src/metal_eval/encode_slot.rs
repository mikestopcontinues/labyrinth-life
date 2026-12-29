use super::buffers::{
    FusedActLnParams, GemmParams, LnParams, MetalInFlight, MetalLayerNorm, MetalLinear, set_buf,
    set_params,
};
use super::engine_init::MetalFastNetEngine;
use anyhow::{Result, anyhow};
use lablife_ai::fast_net::{ACTION_HIDDEN_DIM, ATTN_HEADS, HIDDEN_DIM};
use objc2::rc::autoreleasepool;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBarrierScope, MTLBuffer, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue,
    MTLComputeCommandEncoder, MTLComputePipelineState, MTLDispatchType, MTLSize,
};
use std::sync::Arc;

const SMALL_M_GEMM_THRESH: usize = 256;
const LARGE_M_GEMM_THRESH: usize = 512;

#[inline]
const fn mtl_size(width: usize, height: usize) -> MTLSize {
    MTLSize {
        width,
        height,
        depth: 1,
    }
}

impl MetalFastNetEngine {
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
            (mtl_size(lin.n_pad / 32, m.div_ceil(16)), mtl_size(64, 1))
        } else if use_large {
            (mtl_size(lin.n_pad / 64, m.div_ceil(64)), mtl_size(128, 1))
        } else {
            debug_assert!(
                lin.n_pad.is_multiple_of(64),
                "32x64 GEMM requires n_pad % 64 == 0, got {}",
                lin.n_pad
            );
            (mtl_size(lin.n_pad / 64, m.div_ceil(32)), mtl_size(128, 1))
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
        enc.dispatchThreadgroups_threadsPerThreadgroup(
            mtl_size(1, m.div_ceil(32)),
            mtl_size(64, 1),
        );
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
        enc.dispatchThreadgroups_threadsPerThreadgroup(
            mtl_size(1, m.div_ceil(32)),
            mtl_size(128, 1),
        );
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
            (mtl_size(lin.n_pad / 32, m.div_ceil(16)), mtl_size(64, 1))
        } else if use_large {
            (mtl_size(lin.n_pad / 64, m.div_ceil(64)), mtl_size(128, 1))
        } else {
            debug_assert!(
                lin.n_pad.is_multiple_of(64),
                "32x64 GEMM resid requires n_pad % 64 == 0, got {}",
                lin.n_pad
            );
            (mtl_size(lin.n_pad / 64, m.div_ceil(32)), mtl_size(128, 1))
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
        enc.dispatchThreadgroups_threadsPerThreadgroup(
            mtl_size(rows.div_ceil(4), 1),
            mtl_size(128, 1),
        );
    }

    pub(super) fn encode_and_commit_slot(
        &self,
        slot_idx: usize,
        b: usize,
        u_rules: usize,
        t_total: usize,
        tok_lens: Vec<usize>,
    ) -> Result<MetalInFlight> {
        autoreleasepool(|_| {
            let slot = &self.slots[slot_idx];
            let cmd_buf = self.queues[slot_idx]
                .commandBuffer()
                .ok_or_else(|| anyhow!("allocate Metal command buffer"))?;
            let enc = cmd_buf
                .computeCommandEncoderWithDispatchType(MTLDispatchType::Concurrent)
                .ok_or_else(|| anyhow!("create Metal concurrent compute command encoder"))?;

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
                    mtl_size(b.div_ceil(4), 1),
                    mtl_size(128, 1),
                );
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
                    mtl_size(t_total.div_ceil(4), 1),
                    mtl_size(128, 1),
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
                enc.setComputePipelineState(&self.pipelines.ragged_mha);
                set_buf(&enc, &slot.qkv_f16, 0);
                set_buf(&enc, &slot.tok_offset_u32, 1);
                set_buf(&enc, &slot.tok_len_u32, 2);
                set_buf(&enc, &slot.attn_concat_f16, 3);
                enc.dispatchThreadgroups_threadsPerThreadgroup(
                    mtl_size(b, ATTN_HEADS),
                    mtl_size(64, 1),
                );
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

            Ok(MetalInFlight {
                slot_idx,
                b_count: b,
                t_count: t_total,
                tok_lens,
                cmd_buf,
                slot_busy: Arc::clone(&self.slot_busy),
                completed: false,
            })
        })
    }
}
