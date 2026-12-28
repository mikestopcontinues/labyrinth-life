#![allow(clippy::needless_range_loop, clippy::too_many_arguments)]

use crate::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, RULE_DIM, STATE_DIM};
use crate::fast_net_scratch::{ActionScratch, FastNetScratch, with_fast_net_scratch};
pub use lablife_nn::{
    BinaryCursor, F16_MAX_FINITE, FastLayerNorm, FastLinear, FastResBlock, LLNN_MAGIC, LlnnHeader,
    ModelDims, ModelFamily, ReplayShardHeader, f16_to_f32, f32_to_f16, f32_to_f16_sat, fast_gelu,
    gelu_in_place, softmax_from_logits, softmax_in_place,
};
use lablife_nn::{axpy_32, dot_f32};

pub const HIDDEN_DIM: usize = 512;
pub const RULE_HIDDEN_DIM: usize = 64;
pub const ACTION_HIDDEN_DIM: usize = 128;
pub const ATTN_HEADS: usize = 4;
pub const ATTN_HEAD_DIM: usize = ACTION_HIDDEN_DIM / ATTN_HEADS; // 32
pub const NUM_RES_BLOCKS: usize = 6;
pub const MAX_LEAF_BATCH: usize = 8;

pub const MP_MODEL_DIMS: ModelDims = ModelDims {
    rule_dim: RULE_DIM,
    state_dim: STATE_DIM,
    action_dim: ACTION_DIM,
    hidden_dim: HIDDEN_DIM,
    rule_hidden_dim: RULE_HIDDEN_DIM,
    action_hidden_dim: ACTION_HIDDEN_DIM,
    num_blocks: NUM_RES_BLOCKS,
};

/// Pure-Rust `f32` inference mirror of the `6×512` `FiLM`-Conditioned Pre-LN `ResNet` + Action-Set
/// Self-Attention `LabyrinthNet`. Serializes to the self-describing `LLNN` envelope (`f16` weights
/// + `f32` biases/LayerNorms + `encoder_hash`, ~8.2 MB) and also reads existing `LAZ4` checkpoints.
#[derive(Clone, Debug)]
pub struct FastNet {
    pub rule_fc: FastLinear,
    pub in_fc: FastLinear,
    pub in_ln: FastLayerNorm,
    pub res_blocks: Vec<FastResBlock>,
    pub trunk_ln: FastLayerNorm,
    pub val_fc1: FastLinear,
    pub val_fc2: FastLinear,
    pub state_to_act: FastLinear,
    pub act_fc1: FastLinear,
    pub act_ln1: FastLayerNorm,
    // Action-Set Multi-Head Self-Attention block
    pub attn_ln: FastLayerNorm,
    pub attn_qkv: FastLinear,
    pub attn_out: FastLinear,
    pub act_ffn_ln: FastLayerNorm,
    pub act_ffn1: FastLinear,
    pub act_ffn2: FastLinear,
    // Final action scoring head
    pub act_score: FastLinear,
    pub act_out: FastLinear,
}

impl FastNet {
    /// Deterministic small Xavier initialization (useful for unit tests & synthetic fixtures).
    pub fn deterministic_random(seed: u64) -> Self {
        let mut res_blocks = Vec::with_capacity(NUM_RES_BLOCKS);
        for b in 0..NUM_RES_BLOCKS {
            let s = seed.wrapping_add((b as u64 + 1) * 1009);
            res_blocks.push(FastResBlock {
                ln1: FastLayerNorm::identity(HIDDEN_DIM),
                fc1: FastLinear::xavier_deterministic(HIDDEN_DIM, HIDDEN_DIM, s + 1),
                ln2: FastLayerNorm::identity(HIDDEN_DIM),
                film_fc: FastLinear::zeros(RULE_HIDDEN_DIM, HIDDEN_DIM * 2),
                fc2: FastLinear::xavier_deterministic(HIDDEN_DIM, HIDDEN_DIM, s + 2),
            });
        }
        Self {
            rule_fc: FastLinear::xavier_deterministic(RULE_DIM, RULE_HIDDEN_DIM, seed + 1),
            in_fc: FastLinear::xavier_deterministic(STATE_DIM, HIDDEN_DIM, seed + 2),
            in_ln: FastLayerNorm::identity(HIDDEN_DIM),
            res_blocks,
            trunk_ln: FastLayerNorm::identity(HIDDEN_DIM),
            val_fc1: FastLinear::xavier_deterministic(HIDDEN_DIM, ACTION_HIDDEN_DIM, seed + 3),
            val_fc2: FastLinear::xavier_deterministic(ACTION_HIDDEN_DIM, MAX_PLAYERS, seed + 4),
            state_to_act: FastLinear::xavier_deterministic(HIDDEN_DIM, ACTION_HIDDEN_DIM, seed + 5),
            act_fc1: FastLinear::xavier_deterministic(ACTION_DIM, ACTION_HIDDEN_DIM, seed + 6),
            act_ln1: FastLayerNorm::identity(ACTION_HIDDEN_DIM),
            attn_ln: FastLayerNorm::identity(ACTION_HIDDEN_DIM),
            attn_qkv: FastLinear::xavier_deterministic(
                ACTION_HIDDEN_DIM,
                ACTION_HIDDEN_DIM * 3,
                seed + 7,
            ),
            attn_out: FastLinear::xavier_deterministic(
                ACTION_HIDDEN_DIM,
                ACTION_HIDDEN_DIM,
                seed + 8,
            ),
            act_ffn_ln: FastLayerNorm::identity(ACTION_HIDDEN_DIM),
            act_ffn1: FastLinear::xavier_deterministic(
                ACTION_HIDDEN_DIM,
                ACTION_HIDDEN_DIM,
                seed + 9,
            ),
            act_ffn2: FastLinear::xavier_deterministic(
                ACTION_HIDDEN_DIM,
                ACTION_HIDDEN_DIM,
                seed + 10,
            ),
            act_score: FastLinear::xavier_deterministic(ACTION_HIDDEN_DIM, 64, seed + 11),
            act_out: FastLinear::xavier_deterministic(64, 1, seed + 12),
        }
    }

    #[inline]
    fn softmax_value(v_logits: &[f32; MAX_PLAYERS], player_count: usize) -> [f32; MAX_PLAYERS] {
        let mut v_probs = [0.0f32; MAX_PLAYERS];
        let count = player_count.min(MAX_PLAYERS);
        v_probs[..count].copy_from_slice(&v_logits[..count]);
        softmax_in_place(&mut v_probs[..count]);
        v_probs
    }

    /// Evaluates the Action-Set Multi-Head Self-Attention policy head from an already-projected
    /// state embedding `s_proj` (`ACTION_HIDDEN_DIM`) and `K` candidate action feature vectors
    /// using caller-provided reusable thread-local scratch buffers.
    fn evaluate_actions_from_proj(
        &self,
        s_proj: &[f32; ACTION_HIDDEN_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        scratch: &mut ActionScratch,
    ) -> (Vec<f32>, Vec<f32>) {
        let k = action_feats.len();
        if k == 0 {
            return (Vec::new(), Vec::new());
        }
        assert!(
            k <= MAX_CANDIDATE_ACTIONS,
            "FastNet supports at most {MAX_CANDIDATE_ACTIONS} candidate actions per leaf, got {k}"
        );

        // 1. Project Candidate Actions into Action-Set Token Space (K × 128) via batched GEMM
        let tokens = &mut scratch.tokens[..k];
        self.act_fc1
            .forward_batch::<ACTION_DIM, ACTION_HIDDEN_DIM>(action_feats, tokens);
        for i in 0..k {
            self.act_ln1.forward_in_place(&mut tokens[i]);
            for j in 0..ACTION_HIDDEN_DIM {
                tokens[i][j] = fast_gelu(tokens[i][j] + s_proj[j]);
            }
        }

        // 2. Action-Set Multi-Head Self-Attention (4 heads × 32 dim) with batched QKV & Out projections
        let ln_tokens = &mut scratch.ln_tokens[..k];
        for i in 0..k {
            self.attn_ln.forward_to(&tokens[i], &mut ln_tokens[i]);
        }
        let qkv_buf = &mut scratch.qkv_buf[..k];
        self.attn_qkv
            .forward_batch::<ACTION_HIDDEN_DIM, { ACTION_HIDDEN_DIM * 3 }>(ln_tokens, qkv_buf);

        let inv_sqrt_d = 1.0 / (ATTN_HEAD_DIM as f32).sqrt();
        let attn_concat = &mut scratch.attn_concat[..k];
        for row in attn_concat.iter_mut() {
            row.fill(0.0);
        }
        let scores = &mut scratch.scores[..k];

        for i in 0..k {
            for h in 0..ATTN_HEADS {
                let h_off = h * ATTN_HEAD_DIM;
                let q = &qkv_buf[i][h_off..h_off + ATTN_HEAD_DIM];
                for j in 0..k {
                    let k_vec = &qkv_buf[j]
                        [ACTION_HIDDEN_DIM + h_off..ACTION_HIDDEN_DIM + h_off + ATTN_HEAD_DIM];
                    scores[j] = dot_f32(q, k_vec) * inv_sqrt_d;
                }
                softmax_in_place(scores);
                let out_slice = &mut attn_concat[i][h_off..h_off + ATTN_HEAD_DIM];
                for j in 0..k {
                    let v_vec = &qkv_buf[j][2 * ACTION_HIDDEN_DIM + h_off
                        ..2 * ACTION_HIDDEN_DIM + h_off + ATTN_HEAD_DIM];
                    axpy_32(out_slice, v_vec, scores[j]);
                }
            }
        }

        let attn_proj = &mut scratch.attn_proj[..k];
        self.attn_out
            .forward_batch::<ACTION_HIDDEN_DIM, ACTION_HIDDEN_DIM>(attn_concat, attn_proj);
        for i in 0..k {
            for d in 0..ACTION_HIDDEN_DIM {
                tokens[i][d] += attn_proj[i][d];
            }
            self.act_ffn_ln.forward_to(&tokens[i], &mut ln_tokens[i]);
        }

        // 3. Batched Action FFN + Final Policy Logits
        let ffn_h = &mut scratch.ffn_h[..k];
        self.act_ffn1
            .forward_batch::<ACTION_HIDDEN_DIM, ACTION_HIDDEN_DIM>(ln_tokens, ffn_h);
        for i in 0..k {
            gelu_in_place(&mut ffn_h[i]);
        }
        self.act_ffn2
            .forward_batch::<ACTION_HIDDEN_DIM, ACTION_HIDDEN_DIM>(ffn_h, attn_proj);
        for i in 0..k {
            for d in 0..ACTION_HIDDEN_DIM {
                tokens[i][d] += attn_proj[i][d];
            }
        }

        let score_h = &mut scratch.score_h[..k];
        self.act_score
            .forward_batch::<ACTION_HIDDEN_DIM, 64>(tokens, score_h);
        let mut raw_logits = Vec::with_capacity(k);
        let mut out_scalar = [0.0f32; 1];
        for i in 0..k {
            gelu_in_place(&mut score_h[i]);
            self.act_out.forward(&score_h[i], &mut out_scalar);
            raw_logits.push(out_scalar[0]);
        }

        let mut priors = raw_logits.clone();
        softmax_in_place(&mut priors);
        (raw_logits, priors)
    }

    /// Evaluates `(v_probs, raw_policy_logits, policy_priors)` for a single state and up to 64 candidate actions.
    pub fn evaluate_with_logits(
        &self,
        state_feat: &[f32; STATE_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        player_count: usize,
    ) -> ([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>) {
        with_fast_net_scratch(|scratch| {
            let FastNetScratch { single, action, .. } = scratch;
            self.rule_fc
                .forward(&state_feat[0..RULE_DIM], &mut single.rule_emb);
            gelu_in_place(&mut single.rule_emb);

            self.in_fc.forward(state_feat, &mut single.ha);
            self.in_ln.forward_in_place(&mut single.ha);
            gelu_in_place(&mut single.ha);

            let mut cur_a = true;
            for blk in &self.res_blocks {
                if cur_a {
                    blk.forward(
                        &single.ha,
                        &single.rule_emb,
                        &mut single.hb,
                        &mut single.s1,
                        &mut single.s2,
                        &mut single.film,
                    );
                } else {
                    blk.forward(
                        &single.hb,
                        &single.rule_emb,
                        &mut single.ha,
                        &mut single.s1,
                        &mut single.s2,
                        &mut single.film,
                    );
                }
                cur_a = !cur_a;
            }
            let h_final = if cur_a {
                &mut single.ha
            } else {
                &mut single.hb
            };
            self.trunk_ln.forward_in_place(h_final);

            self.val_fc1.forward(h_final, &mut single.vh);
            gelu_in_place(&mut single.vh);
            self.val_fc2.forward(&single.vh, &mut single.v_logits);
            let v_probs = Self::softmax_value(&single.v_logits, player_count);

            if action_feats.is_empty() {
                return (v_probs, Vec::new(), Vec::new());
            }

            self.state_to_act.forward(h_final, &mut single.s_proj);
            let (raw_logits, priors) =
                self.evaluate_actions_from_proj(&single.s_proj, action_feats, action);
            (v_probs, raw_logits, priors)
        })
    }

    /// Batched MCTS leaf evaluation running the `6×512` `FiLM`-`ResNet` trunk, value head,
    /// and `state_to_act` across up to `MAX_LEAF_BATCH` leaves per batched GEMM call.
    pub fn evaluate_batch(
        &self,
        state_feats: &[[f32; STATE_DIM]],
        action_slices: &[&[[f32; ACTION_DIM]]],
        player_count: usize,
    ) -> Vec<([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>)> {
        debug_assert_eq!(state_feats.len(), action_slices.len());
        let total = state_feats.len();
        if total == 0 {
            return Vec::new();
        }
        if total == 1 {
            return vec![self.evaluate_with_logits(&state_feats[0], action_slices[0], player_count)];
        }

        with_fast_net_scratch(|scratch| {
            let FastNetScratch { batch, action, .. } = scratch;
            let mut results = Vec::with_capacity(total);
            let mut offset = 0usize;
            while offset < total {
                let b = (total - offset).min(MAX_LEAF_BATCH);
                let sf_chunk = &state_feats[offset..offset + b];

                for r in 0..b {
                    batch.rule_in[r].copy_from_slice(&sf_chunk[r][0..RULE_DIM]);
                }
                self.rule_fc.forward_batch::<RULE_DIM, RULE_HIDDEN_DIM>(
                    &batch.rule_in[..b],
                    &mut batch.rule_embs[..b],
                );
                for r in 0..b {
                    gelu_in_place(&mut batch.rule_embs[r]);
                }

                self.in_fc
                    .forward_batch::<STATE_DIM, HIDDEN_DIM>(sf_chunk, &mut batch.ha[..b]);
                for r in 0..b {
                    self.in_ln.forward_in_place(&mut batch.ha[r]);
                    gelu_in_place(&mut batch.ha[r]);
                }

                let mut cur_a = true;
                for blk in &self.res_blocks {
                    if cur_a {
                        blk.forward_batch::<HIDDEN_DIM, RULE_HIDDEN_DIM, { HIDDEN_DIM * 2 }>(
                            b,
                            &batch.ha[..b],
                            &batch.rule_embs[..b],
                            &mut batch.hb[..b],
                            &mut batch.s1[..b],
                            &mut batch.s2[..b],
                            &mut batch.films[..b],
                        );
                    } else {
                        blk.forward_batch::<HIDDEN_DIM, RULE_HIDDEN_DIM, { HIDDEN_DIM * 2 }>(
                            b,
                            &batch.hb[..b],
                            &batch.rule_embs[..b],
                            &mut batch.ha[..b],
                            &mut batch.s1[..b],
                            &mut batch.s2[..b],
                            &mut batch.films[..b],
                        );
                    }
                    cur_a = !cur_a;
                }
                let h_final = if cur_a {
                    &mut batch.ha[..b]
                } else {
                    &mut batch.hb[..b]
                };
                for r in 0..b {
                    self.trunk_ln.forward_in_place(&mut h_final[r]);
                }

                self.val_fc1
                    .forward_batch::<HIDDEN_DIM, ACTION_HIDDEN_DIM>(h_final, &mut batch.vh[..b]);
                for r in 0..b {
                    gelu_in_place(&mut batch.vh[r]);
                }
                self.val_fc2.forward_batch::<ACTION_HIDDEN_DIM, MAX_PLAYERS>(
                    &batch.vh[..b],
                    &mut batch.v_logits[..b],
                );
                self.state_to_act
                    .forward_batch::<HIDDEN_DIM, ACTION_HIDDEN_DIM>(
                        h_final,
                        &mut batch.s_projs[..b],
                    );

                for r in 0..b {
                    let v_probs = Self::softmax_value(&batch.v_logits[r], player_count);
                    let af = action_slices[offset + r];
                    if af.is_empty() {
                        results.push((v_probs, Vec::new(), Vec::new()));
                    } else {
                        let (raw_logits, priors) =
                            self.evaluate_actions_from_proj(&batch.s_projs[r], af, action);
                        results.push((v_probs, raw_logits, priors));
                    }
                }
                offset += b;
            }
            results
        })
    }

    /// Convenience wrapper returning `(v_probs, policy_priors)`.
    #[inline]
    pub fn evaluate(
        &self,
        state_feat: &[f32; STATE_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        player_count: usize,
    ) -> ([f32; MAX_PLAYERS], Vec<f32>) {
        let (v, _, p) = self.evaluate_with_logits(state_feat, action_feats, player_count);
        (v, p)
    }
}
