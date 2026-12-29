//! Shared 4-Head Action-Set Self-Attention + FFN + `128 -> 64 -> 1` scoring head
//! used identically by both multiplayer (`lablife-ai`) and solo (`lablife-solo-ai`) `AlphaZero`
//! inference networks. 100% safe Rust and `wasm32`-compatible.
#![allow(clippy::needless_range_loop)]

use crate::error::NnError;
use crate::f16::BinaryCursor;
use crate::layers::{FastLayerNorm, FastLinear};
use crate::linalg::{axpy_32, dot_f32, gelu_in_place, softmax_in_place};

/// Token hidden dimension shared by MP and Solo action-set policy heads.
pub const ACTION_SET_DIM: usize = 128;
/// Number of self-attention heads in `FastActionSetBlock`.
pub const ACTION_SET_HEADS: usize = 4;
/// Per-head dimension (`128 / 4 = 32`).
pub const ACTION_SET_HEAD_DIM: usize = ACTION_SET_DIM / ACTION_SET_HEADS;
/// Intermediate hidden dimension of the final `128 -> 64 -> 1` scoring MLP.
pub const ACTION_SET_SCORE_DIM: usize = 64;

/// Reusable heap-backed scratch workspace for `FastActionSetBlock` single-state and
/// concatenated multi-state batched forward passes.
#[derive(Clone, Debug)]
pub struct ActionSetScratch {
    pub ln_tokens: Box<[[f32; ACTION_SET_DIM]]>,
    pub qkv_buf: Box<[[f32; ACTION_SET_DIM * 3]]>,
    pub attn_concat: Box<[[f32; ACTION_SET_DIM]]>,
    pub attn_proj: Box<[[f32; ACTION_SET_DIM]]>,
    pub ffn_h: Box<[[f32; ACTION_SET_DIM]]>,
    pub score_h: Box<[[f32; ACTION_SET_SCORE_DIM]]>,
    pub scores: Box<[f32]>,
}

impl ActionSetScratch {
    /// Allocates reusable scratch storage supporting up to `max_tokens` concatenated tokens
    /// and up to `max_actions_per_state` actions per individual state's attention matrix.
    #[must_use]
    pub fn new(max_tokens: usize, max_actions_per_state: usize) -> Self {
        Self {
            ln_tokens: vec![[0.0f32; ACTION_SET_DIM]; max_tokens].into_boxed_slice(),
            qkv_buf: vec![[0.0f32; ACTION_SET_DIM * 3]; max_tokens].into_boxed_slice(),
            attn_concat: vec![[0.0f32; ACTION_SET_DIM]; max_tokens].into_boxed_slice(),
            attn_proj: vec![[0.0f32; ACTION_SET_DIM]; max_tokens].into_boxed_slice(),
            ffn_h: vec![[0.0f32; ACTION_SET_DIM]; max_tokens].into_boxed_slice(),
            score_h: vec![[0.0f32; ACTION_SET_SCORE_DIM]; max_tokens].into_boxed_slice(),
            scores: vec![0.0f32; max_actions_per_state].into_boxed_slice(),
        }
    }
}

/// Shared 4-head Action-Set Multi-Head Self-Attention + Pre-LN FFN + `128 -> 64 -> 1` policy
/// scoring head. Binary serialization layout is byte-for-byte identical to the historical flat
/// fields (`attn_ln`, `attn_qkv`, `attn_out`, `act_ffn_ln`, `act_ffn1`, `act_ffn2`, `act_score`,
/// `act_out`) in `LLNN` and `LAZ4` checkpoints.
#[derive(Clone, Debug)]
pub struct FastActionSetBlock {
    pub attn_ln: FastLayerNorm,
    pub attn_qkv: FastLinear,
    pub attn_out: FastLinear,
    pub act_ffn_ln: FastLayerNorm,
    pub act_ffn1: FastLinear,
    pub act_ffn2: FastLinear,
    pub act_score: FastLinear,
    pub act_out: FastLinear,
}

impl FastActionSetBlock {
    /// Deterministic Xavier initialization using seeds `seed_base..=seed_base + 5` for the 6
    /// linear layers and identity `LayerNorm`s (matches historical MP `seed + 7` and Solo
    /// `seed + 18` seeds bit-for-bit).
    #[must_use]
    pub fn deterministic_random(seed_base: u64) -> Self {
        Self {
            attn_ln: FastLayerNorm::identity(ACTION_SET_DIM),
            attn_qkv: FastLinear::xavier_deterministic(
                ACTION_SET_DIM,
                ACTION_SET_DIM * 3,
                seed_base,
            ),
            attn_out: FastLinear::xavier_deterministic(
                ACTION_SET_DIM,
                ACTION_SET_DIM,
                seed_base.wrapping_add(1),
            ),
            act_ffn_ln: FastLayerNorm::identity(ACTION_SET_DIM),
            act_ffn1: FastLinear::xavier_deterministic(
                ACTION_SET_DIM,
                ACTION_SET_DIM,
                seed_base.wrapping_add(2),
            ),
            act_ffn2: FastLinear::xavier_deterministic(
                ACTION_SET_DIM,
                ACTION_SET_DIM,
                seed_base.wrapping_add(3),
            ),
            act_score: FastLinear::xavier_deterministic(
                ACTION_SET_DIM,
                ACTION_SET_SCORE_DIM,
                seed_base.wrapping_add(4),
            ),
            act_out: FastLinear::xavier_deterministic(
                ACTION_SET_SCORE_DIM,
                1,
                seed_base.wrapping_add(5),
            ),
        }
    }

    /// Zero-initialized weights with identity `LayerNorm`s (useful for analytical unit tests).
    #[must_use]
    pub fn zeros() -> Self {
        Self {
            attn_ln: FastLayerNorm::identity(ACTION_SET_DIM),
            attn_qkv: FastLinear::zeros(ACTION_SET_DIM, ACTION_SET_DIM * 3),
            attn_out: FastLinear::zeros(ACTION_SET_DIM, ACTION_SET_DIM),
            act_ffn_ln: FastLayerNorm::identity(ACTION_SET_DIM),
            act_ffn1: FastLinear::zeros(ACTION_SET_DIM, ACTION_SET_DIM),
            act_ffn2: FastLinear::zeros(ACTION_SET_DIM, ACTION_SET_DIM),
            act_score: FastLinear::zeros(ACTION_SET_DIM, ACTION_SET_SCORE_DIM),
            act_out: FastLinear::zeros(ACTION_SET_SCORE_DIM, 1),
        }
    }

    /// Verifies exact layer dimensions across all 8 sublayers.
    pub fn check_dims(&self) -> Result<(), NnError> {
        self.attn_ln.check_dim("attn_ln", ACTION_SET_DIM)?;
        self.attn_qkv
            .check_dims("attn_qkv", ACTION_SET_DIM, ACTION_SET_DIM * 3)?;
        self.attn_out
            .check_dims("attn_out", ACTION_SET_DIM, ACTION_SET_DIM)?;
        self.act_ffn_ln.check_dim("act_ffn_ln", ACTION_SET_DIM)?;
        self.act_ffn1
            .check_dims("act_ffn1", ACTION_SET_DIM, ACTION_SET_DIM)?;
        self.act_ffn2
            .check_dims("act_ffn2", ACTION_SET_DIM, ACTION_SET_DIM)?;
        self.act_score
            .check_dims("act_score", ACTION_SET_DIM, ACTION_SET_SCORE_DIM)?;
        self.act_out
            .check_dims("act_out", ACTION_SET_SCORE_DIM, 1)?;
        Ok(())
    }

    /// Verifies all 8 sublayers have finite parameters (`f16`-safe weights and positive `eps`).
    pub fn validate_f16_finite(&self) -> Result<(), NnError> {
        self.attn_ln.validate_finite("attn_ln")?;
        self.attn_qkv.validate_f16_finite("attn_qkv")?;
        self.attn_out.validate_f16_finite("attn_out")?;
        self.act_ffn_ln.validate_finite("act_ffn_ln")?;
        self.act_ffn1.validate_f16_finite("act_ffn1")?;
        self.act_ffn2.validate_f16_finite("act_ffn2")?;
        self.act_score.validate_f16_finite("act_score")?;
        self.act_out.validate_f16_finite("act_out")?;
        Ok(())
    }

    /// Serializes all 8 sublayers in canonical `LLNN`/`LAZ4` byte order.
    pub fn write_bytes_f16(&self, buf: &mut Vec<u8>) {
        self.attn_ln.write_bytes(buf);
        self.attn_qkv.write_bytes_f16(buf);
        self.attn_out.write_bytes_f16(buf);
        self.act_ffn_ln.write_bytes(buf);
        self.act_ffn1.write_bytes_f16(buf);
        self.act_ffn2.write_bytes_f16(buf);
        self.act_score.write_bytes_f16(buf);
        self.act_out.write_bytes_f16(buf);
    }

    /// Deserializes all 8 sublayers in canonical `LLNN`/`LAZ4` byte order.
    pub fn read_bytes_f16(cursor: &mut BinaryCursor<'_>) -> Result<Self, NnError> {
        Ok(Self {
            attn_ln: FastLayerNorm::read_bytes(cursor)?,
            attn_qkv: FastLinear::read_bytes_f16(cursor)?,
            attn_out: FastLinear::read_bytes_f16(cursor)?,
            act_ffn_ln: FastLayerNorm::read_bytes(cursor)?,
            act_ffn1: FastLinear::read_bytes_f16(cursor)?,
            act_ffn2: FastLinear::read_bytes_f16(cursor)?,
            act_score: FastLinear::read_bytes_f16(cursor)?,
            act_out: FastLinear::read_bytes_f16(cursor)?,
        })
    }

    /// Computes a Stochastic Weight Average (SWA) across matching `FastActionSetBlock` instances.
    pub fn average(items: &[&Self]) -> Result<Self, NnError> {
        let attn_lns: Vec<&FastLayerNorm> = items.iter().map(|b| &b.attn_ln).collect();
        let attn_qkvs: Vec<&FastLinear> = items.iter().map(|b| &b.attn_qkv).collect();
        let attn_outs: Vec<&FastLinear> = items.iter().map(|b| &b.attn_out).collect();
        let act_ffn_lns: Vec<&FastLayerNorm> = items.iter().map(|b| &b.act_ffn_ln).collect();
        let act_ffn1s: Vec<&FastLinear> = items.iter().map(|b| &b.act_ffn1).collect();
        let act_ffn2s: Vec<&FastLinear> = items.iter().map(|b| &b.act_ffn2).collect();
        let act_scores: Vec<&FastLinear> = items.iter().map(|b| &b.act_score).collect();
        let act_outs: Vec<&FastLinear> = items.iter().map(|b| &b.act_out).collect();
        Ok(Self {
            attn_ln: FastLayerNorm::average(&attn_lns)?,
            attn_qkv: FastLinear::average(&attn_qkvs)?,
            attn_out: FastLinear::average(&attn_outs)?,
            act_ffn_ln: FastLayerNorm::average(&act_ffn_lns)?,
            act_ffn1: FastLinear::average(&act_ffn1s)?,
            act_ffn2: FastLinear::average(&act_ffn2s)?,
            act_score: FastLinear::average(&act_scores)?,
            act_out: FastLinear::average(&act_outs)?,
        })
    }

    /// Evaluates a single state's `K` action tokens in place, writing raw logits into
    /// `out_logits[..tokens.len()]` (adding `skip_logits[i]` when provided).
    #[inline]
    pub fn forward_single(
        &self,
        tokens: &mut [[f32; ACTION_SET_DIM]],
        skip_logits: Option<&[f32]>,
        out_logits: &mut [f32],
        scratch: &mut ActionSetScratch,
    ) {
        let k = tokens.len();
        if k == 0 {
            return;
        }
        self.forward_batched(tokens, &[(0, k)], skip_logits, out_logits, scratch);
    }

    /// Evaluates concatenated action tokens belonging to one or more states described by
    /// `(offset, k)` slices in `ranges`. Linear projections (`attn_qkv`, `attn_out`, `act_ffn1`,
    /// `act_ffn2`, `act_score`) execute as unified batched GEMMs across all `total_k = tokens.len()`
    /// tokens while multi-head self-attention stays strictly scoped to each state's `(offset, k)` slice.
    pub fn forward_batched(
        &self,
        tokens: &mut [[f32; ACTION_SET_DIM]],
        ranges: &[(usize, usize)],
        skip_logits: Option<&[f32]>,
        out_logits: &mut [f32],
        scratch: &mut ActionSetScratch,
    ) {
        let total_k = tokens.len();
        if total_k == 0 {
            return;
        }
        assert!(
            total_k <= scratch.ln_tokens.len(),
            "FastActionSetBlock token count {total_k} exceeds scratch capacity {}",
            scratch.ln_tokens.len()
        );
        assert!(
            out_logits.len() >= total_k,
            "FastActionSetBlock out_logits len {} < {total_k}",
            out_logits.len()
        );
        if let Some(skip) = skip_logits {
            assert!(
                skip.len() >= total_k,
                "FastActionSetBlock skip_logits len {} < {total_k}",
                skip.len()
            );
        }

        // 1. Pre-LN + batched QKV projection across all concatenated tokens
        let ln_tokens = &mut scratch.ln_tokens[..total_k];
        for t in 0..total_k {
            self.attn_ln.forward_to(&tokens[t], &mut ln_tokens[t]);
        }
        let qkv_buf = &mut scratch.qkv_buf[..total_k];
        self.attn_qkv
            .forward_batch::<ACTION_SET_DIM, { ACTION_SET_DIM * 3 }>(ln_tokens, qkv_buf);

        // 2. Per-state 4-head scaled dot-product self-attention (`k x k` within each range)
        let inv_sqrt_d = 1.0 / (ACTION_SET_HEAD_DIM as f32).sqrt();
        for &(off, k) in ranges {
            if k == 0 {
                continue;
            }
            assert!(
                k <= scratch.scores.len(),
                "FastActionSetBlock state action count {k} exceeds scores scratch capacity {}",
                scratch.scores.len()
            );
            let qkv = &qkv_buf[off..off + k];
            let attn_c = &mut scratch.attn_concat[off..off + k];
            let scores = &mut scratch.scores[..k];
            for i in 0..k {
                attn_c[i].fill(0.0);
                for h in 0..ACTION_SET_HEADS {
                    let h_off = h * ACTION_SET_HEAD_DIM;
                    let q = &qkv[i][h_off..h_off + ACTION_SET_HEAD_DIM];
                    for j in 0..k {
                        let k_vec = &qkv[j]
                            [ACTION_SET_DIM + h_off..ACTION_SET_DIM + h_off + ACTION_SET_HEAD_DIM];
                        scores[j] = dot_f32(q, k_vec) * inv_sqrt_d;
                    }
                    softmax_in_place(scores);
                    let out_slice = &mut attn_c[i][h_off..h_off + ACTION_SET_HEAD_DIM];
                    for j in 0..k {
                        let v_vec = &qkv[j][2 * ACTION_SET_DIM + h_off
                            ..2 * ACTION_SET_DIM + h_off + ACTION_SET_HEAD_DIM];
                        axpy_32(out_slice, v_vec, scores[j]);
                    }
                }
            }
        }

        // 3. Batched attention output projection + residual + Pre-LN FFN
        let attn_proj = &mut scratch.attn_proj[..total_k];
        self.attn_out
            .forward_batch::<ACTION_SET_DIM, ACTION_SET_DIM>(
                &scratch.attn_concat[..total_k],
                attn_proj,
            );
        for t in 0..total_k {
            for d in 0..ACTION_SET_DIM {
                tokens[t][d] += attn_proj[t][d];
            }
            self.act_ffn_ln.forward_to(&tokens[t], &mut ln_tokens[t]);
        }

        let ffn_h = &mut scratch.ffn_h[..total_k];
        self.act_ffn1
            .forward_batch::<ACTION_SET_DIM, ACTION_SET_DIM>(ln_tokens, ffn_h);
        for t in 0..total_k {
            gelu_in_place(&mut ffn_h[t]);
        }
        self.act_ffn2
            .forward_batch::<ACTION_SET_DIM, ACTION_SET_DIM>(ffn_h, attn_proj);
        for t in 0..total_k {
            for d in 0..ACTION_SET_DIM {
                tokens[t][d] += attn_proj[t][d];
            }
        }

        // 4. Batched `128 -> 64 -> 1` scoring head with inline SIMD dot_f32
        let score_h = &mut scratch.score_h[..total_k];
        self.act_score
            .forward_batch::<ACTION_SET_DIM, ACTION_SET_SCORE_DIM>(tokens, score_h);
        let act_out_b = self.act_out.b[0];
        let act_out_w = &self.act_out.w_t;
        if let Some(skip) = skip_logits {
            for t in 0..total_k {
                gelu_in_place(&mut score_h[t]);
                out_logits[t] = skip[t] + act_out_b + dot_f32(act_out_w, &score_h[t]);
            }
        } else {
            for t in 0..total_k {
                gelu_in_place(&mut score_h[t]);
                out_logits[t] = act_out_b + dot_f32(act_out_w, &score_h[t]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batched_forward_matches_single_state_forward_with_and_without_skip() {
        let block = FastActionSetBlock::deterministic_random(101);
        assert!(block.check_dims().is_ok());
        assert!(block.validate_f16_finite().is_ok());

        let mut s0_tokens: Vec<[f32; ACTION_SET_DIM]> = (0..5)
            .map(|r| core::array::from_fn(|c| (((r * 13 + c * 7) as f32) * 0.05).sin()))
            .collect();
        let mut s1_tokens: Vec<[f32; ACTION_SET_DIM]> = (0..3)
            .map(|r| core::array::from_fn(|c| (((r * 19 + c * 3) as f32) * 0.07).cos()))
            .collect();
        let skip0 = [0.1f32, -0.2, 0.3, -0.4, 0.5];
        let skip1 = [1.25f32, -0.75, 0.0];

        let mut single_scratch = ActionSetScratch::new(16, 16);
        let mut single_logits0 = [0.0f32; 5];
        let mut single_logits1 = [0.0f32; 3];
        let mut s0_copy = s0_tokens.clone();
        let mut s1_copy = s1_tokens.clone();
        block.forward_single(
            &mut s0_copy,
            Some(&skip0),
            &mut single_logits0,
            &mut single_scratch,
        );
        block.forward_single(
            &mut s1_copy,
            Some(&skip1),
            &mut single_logits1,
            &mut single_scratch,
        );

        let mut combined = Vec::new();
        combined.append(&mut s0_tokens);
        combined.append(&mut s1_tokens);
        let combined_skip: Vec<f32> = skip0.iter().chain(skip1.iter()).copied().collect();
        let mut batch_logits = [0.0f32; 8];
        let mut batch_scratch = ActionSetScratch::new(16, 16);
        block.forward_batched(
            &mut combined,
            &[(0, 5), (5, 3)],
            Some(&combined_skip),
            &mut batch_logits,
            &mut batch_scratch,
        );

        for i in 0..5 {
            assert!(
                (batch_logits[i] - single_logits0[i]).abs() < 1e-5,
                "s0[{i}]: {} vs {}",
                batch_logits[i],
                single_logits0[i]
            );
        }
        for i in 0..3 {
            assert!(
                (batch_logits[5 + i] - single_logits1[i]).abs() < 1e-5,
                "s1[{i}]: {} vs {}",
                batch_logits[5 + i],
                single_logits1[i]
            );
        }

        // Round-trip binary serialization & SWA
        let mut bytes = Vec::new();
        block.write_bytes_f16(&mut bytes);
        let mut cur = BinaryCursor::new(&bytes);
        let restored = FastActionSetBlock::read_bytes_f16(&mut cur).expect("read block");
        assert!(cur.is_empty());
        assert!(restored.check_dims().is_ok());

        let block2 = FastActionSetBlock::deterministic_random(202);
        let avg = FastActionSetBlock::average(&[&block, &block2]).expect("swa");
        assert!(avg.check_dims().is_ok());
    }
}
