#![allow(clippy::needless_range_loop, clippy::too_many_arguments)]

use crate::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, RULE_DIM, STATE_DIM};
use crate::fast_net_scratch::{
    ActionScratch, FastNetScratch, SingleScratch, with_fast_net_scratch,
};
pub use crate::fast_net_scratch::{MpFastWorkspace, MpRuleCache};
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

    /// Precomputes `rule_h = GELU(rule_fc(rule_feat))` and all `ResBlock` `FiLM` `[gamma, beta]`
    /// modulation vectors once per fixed `rule_feat`.
    #[must_use]
    pub fn prepare_rule_cache(&self, rule_feat: &[f32; RULE_DIM]) -> MpRuleCache {
        let mut rule_h = [0.0f32; RULE_HIDDEN_DIM];
        self.rule_fc.forward(rule_feat, &mut rule_h);
        gelu_in_place(&mut rule_h);

        let mut films = vec![[0.0f32; HIDDEN_DIM * 2]; self.res_blocks.len()];
        for (blk, film) in self.res_blocks.iter().zip(films.iter_mut()) {
            blk.film_fc.forward(&rule_h, film);
        }
        MpRuleCache {
            rule_feat: *rule_feat,
            rule_h,
            films,
        }
    }

    #[inline]
    pub(crate) fn softmax_value(
        v_logits: &[f32; MAX_PLAYERS],
        player_count: usize,
    ) -> [f32; MAX_PLAYERS] {
        let mut v_probs = [0.0f32; MAX_PLAYERS];
        let count = player_count.min(MAX_PLAYERS);
        v_probs[..count].copy_from_slice(&v_logits[..count]);
        softmax_in_place(&mut v_probs[..count]);
        v_probs
    }

    /// Evaluates the Action-Set Multi-Head Self-Attention policy head from an already-projected
    /// state embedding `s_proj` (`ACTION_HIDDEN_DIM`) and `K` candidate action feature vectors,
    /// writing the `K` raw logits into `scratch.scores[..k]` with zero heap allocations.
    fn evaluate_action_logits_in_scratch(
        &self,
        s_proj: &[f32; ACTION_HIDDEN_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        scratch: &mut ActionScratch,
    ) -> usize {
        let k = action_feats.len();
        if k == 0 {
            return 0;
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

        // 3. Batched Action FFN + Final Policy Logits via inline SIMD dot_f32 (avoids K × cblas_sgemv)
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
        let act_out_b = self.act_out.b[0];
        let act_out_w = &self.act_out.w_t;
        let logits_buf = &mut scratch.scores[..k];
        for i in 0..k {
            gelu_in_place(&mut score_h[i]);
            logits_buf[i] = act_out_b + dot_f32(act_out_w, &score_h[i]);
        }
        k
    }

    #[inline]
    pub(crate) fn evaluate_actions_from_proj(
        &self,
        s_proj: &[f32; ACTION_HIDDEN_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        scratch: &mut ActionScratch,
    ) -> (Vec<f32>, Vec<f32>) {
        let k = self.evaluate_action_logits_in_scratch(s_proj, action_feats, scratch);
        if k == 0 {
            return (Vec::new(), Vec::new());
        }
        let raw_logits = scratch.scores[..k].to_vec();
        softmax_in_place(&mut scratch.scores[..k]);
        let priors = scratch.scores[..k].to_vec();
        (raw_logits, priors)
    }

    #[inline]
    fn evaluate_priors_from_proj(
        &self,
        s_proj: &[f32; ACTION_HIDDEN_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        scratch: &mut ActionScratch,
    ) -> Vec<f32> {
        let k = self.evaluate_action_logits_in_scratch(s_proj, action_feats, scratch);
        if k == 0 {
            return Vec::new();
        }
        softmax_in_place(&mut scratch.scores[..k]);
        scratch.scores[..k].to_vec()
    }

    #[inline]
    fn run_single_trunk_and_value(
        &self,
        state_feat: &[f32; STATE_DIM],
        player_count: usize,
        rule_cache: Option<&MpRuleCache>,
        single: &mut SingleScratch,
    ) -> ([f32; MAX_PLAYERS], bool) {
        let use_cache = rule_cache.is_some_and(|c| {
            c.films.len() == self.res_blocks.len() && c.matches_rule_feat(&state_feat[0..RULE_DIM])
        });
        if !use_cache {
            self.rule_fc
                .forward(&state_feat[0..RULE_DIM], &mut single.rule_emb);
            gelu_in_place(&mut single.rule_emb);
        }

        self.in_fc.forward(state_feat, &mut single.ha);
        self.in_ln.forward_in_place(&mut single.ha);
        gelu_in_place(&mut single.ha);

        let mut cur_a = true;
        if let Some(cache) = rule_cache
            && use_cache
        {
            for (blk, film) in self.res_blocks.iter().zip(cache.films.iter()) {
                if cur_a {
                    blk.forward_with_film(
                        &single.ha,
                        film,
                        &mut single.hb,
                        &mut single.s1,
                        &mut single.s2,
                    );
                } else {
                    blk.forward_with_film(
                        &single.hb,
                        film,
                        &mut single.ha,
                        &mut single.s1,
                        &mut single.s2,
                    );
                }
                cur_a = !cur_a;
            }
        } else {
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
        (Self::softmax_value(&single.v_logits, player_count), cur_a)
    }

    #[inline]
    pub(crate) fn evaluate_single_in_scratch(
        &self,
        state_feat: &[f32; STATE_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        player_count: usize,
        rule_cache: Option<&MpRuleCache>,
        single: &mut SingleScratch,
        action: &mut ActionScratch,
    ) -> ([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>) {
        let (v_probs, cur_a) =
            self.run_single_trunk_and_value(state_feat, player_count, rule_cache, single);
        if action_feats.is_empty() {
            return (v_probs, Vec::new(), Vec::new());
        }
        let h_final = if cur_a { &single.ha } else { &single.hb };
        self.state_to_act.forward(h_final, &mut single.s_proj);
        let (raw_logits, priors) =
            self.evaluate_actions_from_proj(&single.s_proj, action_feats, action);
        (v_probs, raw_logits, priors)
    }

    /// Evaluates `(v_probs, raw_policy_logits, policy_priors)` using a precomputed `MpRuleCache`
    /// and reusable `MpFastWorkspace`. Falls back transparently to on-the-fly `FiLM` if
    /// `state_feat[0..RULE_DIM]` differs from `rule_cache.rule_feat`.
    pub fn evaluate_with_rule_cache_ws(
        &self,
        state_feat: &[f32; STATE_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        player_count: usize,
        rule_cache: &MpRuleCache,
        ws: &mut MpFastWorkspace,
    ) -> ([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>) {
        self.evaluate_single_in_scratch(
            state_feat,
            action_feats,
            player_count,
            Some(rule_cache),
            &mut ws.single,
            &mut ws.action,
        )
    }

    /// Evaluates `(v_probs, raw_policy_logits, policy_priors)` using a precomputed `MpRuleCache`
    /// and thread-local scratch buffers.
    pub fn evaluate_with_rule_cache(
        &self,
        state_feat: &[f32; STATE_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        player_count: usize,
        rule_cache: &MpRuleCache,
    ) -> ([f32; MAX_PLAYERS], Vec<f32>, Vec<f32>) {
        with_fast_net_scratch(|scratch| {
            let FastNetScratch { single, action, .. } = scratch;
            self.evaluate_single_in_scratch(
                state_feat,
                action_feats,
                player_count,
                Some(rule_cache),
                single,
                action,
            )
        })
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
            self.evaluate_single_in_scratch(
                state_feat,
                action_feats,
                player_count,
                None,
                single,
                action,
            )
        })
    }

    /// Convenience wrapper returning `(v_probs, policy_priors)` without allocating raw logits.
    #[inline]
    pub fn evaluate(
        &self,
        state_feat: &[f32; STATE_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        player_count: usize,
    ) -> ([f32; MAX_PLAYERS], Vec<f32>) {
        with_fast_net_scratch(|scratch| {
            let FastNetScratch { single, action, .. } = scratch;
            let (v_probs, cur_a) =
                self.run_single_trunk_and_value(state_feat, player_count, None, single);
            if action_feats.is_empty() {
                return (v_probs, Vec::new());
            }
            let h_final = if cur_a { &single.ha } else { &single.hb };
            self.state_to_act.forward(h_final, &mut single.s_proj);
            let priors = self.evaluate_priors_from_proj(&single.s_proj, action_feats, action);
            (v_probs, priors)
        })
    }
}
