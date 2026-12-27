#![allow(
    clippy::large_stack_arrays,
    clippy::needless_range_loop,
    clippy::too_many_arguments
)]

use crate::encoder::{
    ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM, SOLO_ENCODER_HASH, STATE_DIM,
};
pub use lablife_nn::{
    FastLayerNorm as SoloFastLayerNorm, FastLinear as SoloFastLinear,
    FastResBlock as SoloFastResBlock, LLNN_MAGIC, LlnnHeader, ModelDims, ModelFamily, f16_to_f32,
    f32_to_f16, fast_gelu, fast_sigmoid, gelu_in_place,
};
use lablife_nn::{BinaryCursor, axpy_32, dot_f32, softmax_in_place};

pub const SOLO_HIDDEN_DIM: usize = 256;
pub const SOLO_RULE_HIDDEN_DIM: usize = 64;
pub const SOLO_ACTION_HIDDEN_DIM: usize = 128;
pub const SOLO_ATTN_HEADS: usize = 4;
pub const SOLO_ATTN_HEAD_DIM: usize = SOLO_ACTION_HIDDEN_DIM / SOLO_ATTN_HEADS; // 32
pub const SOLO_NUM_RES_BLOCKS: usize = 3;

const SLZ2_MAGIC: &[u8; 4] = b"SLZ2";

pub const SOLO_MODEL_DIMS: ModelDims = ModelDims {
    rule_dim: RULE_DIM,
    state_dim: STATE_DIM,
    action_dim: ACTION_DIM,
    hidden_dim: SOLO_HIDDEN_DIM,
    rule_hidden_dim: SOLO_RULE_HIDDEN_DIM,
    action_hidden_dim: SOLO_ACTION_HIDDEN_DIM,
    num_blocks: SOLO_NUM_RES_BLOCKS,
};

/// Precomputed rule embedding & `FiLM` modulation tensors for a fixed `SoloConfig`.
/// Eliminates ~14% of trunk MACs per evaluation across an entire search tree or game.
#[derive(Clone, Debug)]
pub struct SoloRuleCache {
    pub rule_feat: [f32; RULE_DIM],
    pub block_films: [[f32; SOLO_HIDDEN_DIM * 2]; SOLO_NUM_RES_BLOCKS],
    pub act_film: [f32; SOLO_ACTION_HIDDEN_DIM * 2],
}

/// Reusable heap-backed scratch workspace for `SoloFastNet` evaluations (~7 KB stack footprint so
/// macOS 512 KB worker threads and `wasm32` 1 MB stacks can never overflow).
#[derive(Clone, Debug)]
pub struct SoloFastWorkspace {
    ha: [f32; SOLO_HIDDEN_DIM],
    hb: [f32; SOLO_HIDDEN_DIM],
    s1: [f32; SOLO_HIDDEN_DIM],
    s2: [f32; SOLO_HIDDEN_DIM],
    vh: [f32; SOLO_ACTION_HIDDEN_DIM],
    s_proj: [f32; SOLO_ACTION_HIDDEN_DIM],
    /// Reusable leaf action-feature scratch buffer for zero-alloc MCTS interior leaf encoding.
    pub leaf_actions: Box<[[f32; ACTION_DIM]]>,
    tokens: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    ln_tokens: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    qkv_buf: Box<[[f32; SOLO_ACTION_HIDDEN_DIM * 3]]>,
    attn_concat: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    attn_proj: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    ffn_h: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    score_h: Box<[[f32; 64]]>,
    skip_logits: [f32; MAX_CANDIDATE_ACTIONS],
    scores: [f32; MAX_CANDIDATE_ACTIONS],
}

impl Default for SoloFastWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl SoloFastWorkspace {
    pub fn new() -> Self {
        Self {
            ha: [0.0; SOLO_HIDDEN_DIM],
            hb: [0.0; SOLO_HIDDEN_DIM],
            s1: [0.0; SOLO_HIDDEN_DIM],
            s2: [0.0; SOLO_HIDDEN_DIM],
            vh: [0.0; SOLO_ACTION_HIDDEN_DIM],
            s_proj: [0.0; SOLO_ACTION_HIDDEN_DIM],
            leaf_actions: vec![[0.0; ACTION_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            tokens: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            ln_tokens: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS]
                .into_boxed_slice(),
            qkv_buf: vec![[0.0; SOLO_ACTION_HIDDEN_DIM * 3]; MAX_CANDIDATE_ACTIONS]
                .into_boxed_slice(),
            attn_concat: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS]
                .into_boxed_slice(),
            attn_proj: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS]
                .into_boxed_slice(),
            ffn_h: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            score_h: vec![[0.0; 64]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            skip_logits: [0.0; MAX_CANDIDATE_ACTIONS],
            scores: [0.0; MAX_CANDIDATE_ACTIONS],
        }
    }
}

/// Output of a single `SoloFastNet` evaluation.
#[derive(Clone, Debug)]
pub struct SoloNetEval {
    /// Lexicographic value estimate `tanh(z_raw)` in `[-1.0, +1.0]`.
    pub val_z: f32,
    /// Calibrated win probability `sigmoid(pwin_logit)` in `[0.0, 1.0]`.
    pub val_pwin: f32,
    /// Raw policy logits over the `K` candidate actions.
    pub logits: Vec<f32>,
    /// Softmax prior probabilities over the `K` candidate actions.
    pub priors: Vec<f32>,
}

/// Pure-Rust `wasm32`-safe inference mirror of the `3×256` Solo `FiLM`-Conditioned Pre-LN `ResNet`
/// with 2-layer Rule MLP, AdaLN-Zero Action-`FiLM` (`act_film_fc`), 4-Head Action-Set Self-Attention,
/// Direct Action Residual Skip (`act_skip: 112 -> 1`), and Dual `[val_z, val_pwin]` Value Head.
/// Serializes to canonical `LLNN` (`f16` weights + `SOLO_ENCODER_HASH`, ~1.65 MB) and reads `SLZ2`.
#[derive(Clone, Debug)]
pub struct SoloFastNet {
    pub rule_fc1: SoloFastLinear,
    pub rule_fc2: SoloFastLinear,
    pub in_fc: SoloFastLinear,
    pub in_ln: SoloFastLayerNorm,
    pub res_blocks: Vec<SoloFastResBlock>,
    pub trunk_ln: SoloFastLayerNorm,
    pub val_fc1: SoloFastLinear,
    /// Projects `128 -> 2`: `[z_raw, pwin_logit]`.
    pub val_fc2: SoloFastLinear,
    pub state_to_act: SoloFastLinear,
    pub act_fc1: SoloFastLinear,
    pub act_ln1: SoloFastLayerNorm,
    /// AdaLN-Zero Action-`FiLM` (`64 -> 256` -> `[gamma_128, beta_128]`, evaluated once per state).
    pub act_film_fc: SoloFastLinear,
    pub attn_ln: SoloFastLayerNorm,
    pub attn_qkv: SoloFastLinear,
    pub attn_out: SoloFastLinear,
    pub act_ffn_ln: SoloFastLayerNorm,
    pub act_ffn1: SoloFastLinear,
    pub act_ffn2: SoloFastLinear,
    pub act_score: SoloFastLinear,
    pub act_out: SoloFastLinear,
    /// Direct linear residual skip (`112 -> 1`) embedding action-feature ranking cleanly into logits.
    pub act_skip: SoloFastLinear,
}

impl SoloFastNet {
    /// Deterministic small Xavier initialization (useful for unit tests and parity checks).
    pub fn deterministic_random(seed: u64) -> Self {
        let mut res_blocks = Vec::with_capacity(SOLO_NUM_RES_BLOCKS);
        for b in 0..SOLO_NUM_RES_BLOCKS {
            let s = seed.wrapping_add((b as u64 + 1) * 1009);
            res_blocks.push(SoloFastResBlock {
                ln1: SoloFastLayerNorm::identity(SOLO_HIDDEN_DIM),
                fc1: SoloFastLinear::xavier_deterministic(SOLO_HIDDEN_DIM, SOLO_HIDDEN_DIM, s + 1),
                ln2: SoloFastLayerNorm::identity(SOLO_HIDDEN_DIM),
                film_fc: SoloFastLinear::zeros(SOLO_RULE_HIDDEN_DIM, SOLO_HIDDEN_DIM * 2),
                fc2: SoloFastLinear::xavier_deterministic(SOLO_HIDDEN_DIM, SOLO_HIDDEN_DIM, s + 2),
            });
        }
        Self {
            rule_fc1: SoloFastLinear::xavier_deterministic(
                RULE_DIM,
                SOLO_RULE_HIDDEN_DIM,
                seed + 11,
            ),
            rule_fc2: SoloFastLinear::xavier_deterministic(
                SOLO_RULE_HIDDEN_DIM,
                SOLO_RULE_HIDDEN_DIM,
                seed + 12,
            ),
            in_fc: SoloFastLinear::xavier_deterministic(INPUT_DIM, SOLO_HIDDEN_DIM, seed + 13),
            in_ln: SoloFastLayerNorm::identity(SOLO_HIDDEN_DIM),
            res_blocks,
            trunk_ln: SoloFastLayerNorm::identity(SOLO_HIDDEN_DIM),
            val_fc1: SoloFastLinear::xavier_deterministic(
                SOLO_HIDDEN_DIM,
                SOLO_ACTION_HIDDEN_DIM,
                seed + 14,
            ),
            val_fc2: SoloFastLinear::xavier_deterministic(SOLO_ACTION_HIDDEN_DIM, 2, seed + 15),
            state_to_act: SoloFastLinear::xavier_deterministic(
                SOLO_HIDDEN_DIM,
                SOLO_ACTION_HIDDEN_DIM,
                seed + 16,
            ),
            act_fc1: SoloFastLinear::xavier_deterministic(
                ACTION_DIM,
                SOLO_ACTION_HIDDEN_DIM,
                seed + 17,
            ),
            act_ln1: SoloFastLayerNorm::identity(SOLO_ACTION_HIDDEN_DIM),
            act_film_fc: SoloFastLinear::zeros(SOLO_RULE_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM * 2),
            attn_ln: SoloFastLayerNorm::identity(SOLO_ACTION_HIDDEN_DIM),
            attn_qkv: SoloFastLinear::xavier_deterministic(
                SOLO_ACTION_HIDDEN_DIM,
                SOLO_ACTION_HIDDEN_DIM * 3,
                seed + 18,
            ),
            attn_out: SoloFastLinear::xavier_deterministic(
                SOLO_ACTION_HIDDEN_DIM,
                SOLO_ACTION_HIDDEN_DIM,
                seed + 19,
            ),
            act_ffn_ln: SoloFastLayerNorm::identity(SOLO_ACTION_HIDDEN_DIM),
            act_ffn1: SoloFastLinear::xavier_deterministic(
                SOLO_ACTION_HIDDEN_DIM,
                SOLO_ACTION_HIDDEN_DIM,
                seed + 20,
            ),
            act_ffn2: SoloFastLinear::xavier_deterministic(
                SOLO_ACTION_HIDDEN_DIM,
                SOLO_ACTION_HIDDEN_DIM,
                seed + 21,
            ),
            act_score: SoloFastLinear::xavier_deterministic(
                SOLO_ACTION_HIDDEN_DIM,
                64,
                seed + 22,
            ),
            act_out: SoloFastLinear::xavier_deterministic(64, 1, seed + 23),
            act_skip: SoloFastLinear::xavier_deterministic(ACTION_DIM, 1, seed + 24),
        }
    }

    /// Precomputes the rule MLP + all `ResBlock` `FiLM` vectors + Action-`FiLM` vector once per config.
    pub fn prepare_rule_cache(&self, rule_feat: &[f32; RULE_DIM]) -> SoloRuleCache {
        let mut r1 = [0.0f32; SOLO_RULE_HIDDEN_DIM];
        let mut rule_emb = [0.0f32; SOLO_RULE_HIDDEN_DIM];
        self.rule_fc1.forward(rule_feat, &mut r1);
        gelu_in_place(&mut r1);
        self.rule_fc2.forward(&r1, &mut rule_emb);
        gelu_in_place(&mut rule_emb);

        let mut block_films = [[0.0f32; SOLO_HIDDEN_DIM * 2]; SOLO_NUM_RES_BLOCKS];
        for (b, blk) in self.res_blocks.iter().enumerate().take(SOLO_NUM_RES_BLOCKS) {
            blk.film_fc.forward(&rule_emb, &mut block_films[b]);
        }
        let mut act_film = [0.0f32; SOLO_ACTION_HIDDEN_DIM * 2];
        self.act_film_fc.forward(&rule_emb, &mut act_film);
        SoloRuleCache {
            rule_feat: *rule_feat,
            block_films,
            act_film,
        }
    }

    /// Evaluates `(val_z, val_pwin, logits, priors)` reading `k` action vectors directly from
    /// `ws.leaf_actions[..k]` (zero per-leaf heap allocations).
    pub fn evaluate_leaf_in_ws(
        &self,
        input: &[f32; INPUT_DIM],
        k: usize,
        rule_cache: &SoloRuleCache,
        ws: &mut SoloFastWorkspace,
    ) -> SoloNetEval {
        let k = k.min(MAX_CANDIDATE_ACTIONS);
        let (val_z, val_pwin) = self.run_trunk_and_value(input, rule_cache, ws);
        if k == 0 {
            return SoloNetEval {
                val_z,
                val_pwin,
                logits: Vec::new(),
                priors: Vec::new(),
            };
        }

        self.state_to_act.forward(&ws.ha, &mut ws.s_proj);
        self.act_fc1
            .forward_batch::<ACTION_DIM, SOLO_ACTION_HIDDEN_DIM>(
                &ws.leaf_actions[..k],
                &mut ws.tokens[..k],
            );
        let skip_b = self.act_skip.b[0];
        let skip_w = &self.act_skip.w_t;
        for i in 0..k {
            ws.skip_logits[i] = skip_b + dot_f32(skip_w, &ws.leaf_actions[i]);
        }
        self.finish_policy_from_tokens(k, val_z, val_pwin, rule_cache, ws)
    }

    /// Evaluates `(val_z, val_pwin, logits, priors)` using a precomputed `SoloRuleCache` and
    /// reusable `SoloFastWorkspace`.
    pub fn evaluate_with_rule_cache_ws(
        &self,
        input: &[f32; INPUT_DIM],
        action_feats: &[[f32; ACTION_DIM]],
        rule_cache: &SoloRuleCache,
        ws: &mut SoloFastWorkspace,
    ) -> SoloNetEval {
        let (val_z, val_pwin) = self.run_trunk_and_value(input, rule_cache, ws);
        let k = action_feats.len().min(MAX_CANDIDATE_ACTIONS);
        if k == 0 {
            return SoloNetEval {
                val_z,
                val_pwin,
                logits: Vec::new(),
                priors: Vec::new(),
            };
        }

        self.state_to_act.forward(&ws.ha, &mut ws.s_proj);
        self.act_fc1
            .forward_batch::<ACTION_DIM, SOLO_ACTION_HIDDEN_DIM>(
                &action_feats[..k],
                &mut ws.tokens[..k],
            );
        let skip_b = self.act_skip.b[0];
        let skip_w = &self.act_skip.w_t;
        for i in 0..k {
            ws.skip_logits[i] = skip_b + dot_f32(skip_w, &action_feats[i]);
        }
        self.finish_policy_from_tokens(k, val_z, val_pwin, rule_cache, ws)
    }

    fn run_trunk_and_value(
        &self,
        input: &[f32; INPUT_DIM],
        rule_cache: &SoloRuleCache,
        ws: &mut SoloFastWorkspace,
    ) -> (f32, f32) {
        self.in_fc.forward(input, &mut ws.ha);
        self.in_ln.forward_in_place(&mut ws.ha);
        gelu_in_place(&mut ws.ha);

        for (b, blk) in self.res_blocks.iter().enumerate().take(SOLO_NUM_RES_BLOCKS) {
            blk.forward_with_film(
                &ws.ha,
                &rule_cache.block_films[b],
                &mut ws.hb,
                &mut ws.s1,
                &mut ws.s2,
            );
            std::mem::swap(&mut ws.ha, &mut ws.hb);
        }
        self.trunk_ln.forward_in_place(&mut ws.ha);

        let mut v_raw = [0.0f32; 2];
        self.val_fc1.forward(&ws.ha, &mut ws.vh);
        gelu_in_place(&mut ws.vh);
        self.val_fc2.forward(&ws.vh, &mut v_raw);
        (v_raw[0].tanh(), fast_sigmoid(v_raw[1]))
    }

    fn finish_policy_from_tokens(
        &self,
        k: usize,
        val_z: f32,
        val_pwin: f32,
        rule_cache: &SoloRuleCache,
        ws: &mut SoloFastWorkspace,
    ) -> SoloNetEval {
        let act_film = &rule_cache.act_film;
        for i in 0..k {
            self.act_ln1.forward_in_place(&mut ws.tokens[i]);
            for j in 0..SOLO_ACTION_HIDDEN_DIM {
                let a_mod = ws.tokens[i][j] * (1.0 + act_film[j])
                    + act_film[SOLO_ACTION_HIDDEN_DIM + j];
                ws.tokens[i][j] = fast_gelu(ws.s_proj[j] + a_mod);
            }
        }

        for i in 0..k {
            self.attn_ln.forward_to(&ws.tokens[i], &mut ws.ln_tokens[i]);
        }
        self.attn_qkv
            .forward_batch::<SOLO_ACTION_HIDDEN_DIM, { SOLO_ACTION_HIDDEN_DIM * 3 }>(
                &ws.ln_tokens[..k],
                &mut ws.qkv_buf[..k],
            );

        let inv_sqrt_d = 1.0 / (SOLO_ATTN_HEAD_DIM as f32).sqrt();
        for i in 0..k {
            ws.attn_concat[i].fill(0.0);
            for h in 0..SOLO_ATTN_HEADS {
                let h_off = h * SOLO_ATTN_HEAD_DIM;
                let q = &ws.qkv_buf[i][h_off..h_off + SOLO_ATTN_HEAD_DIM];
                for j in 0..k {
                    let k_vec = &ws.qkv_buf[j][SOLO_ACTION_HIDDEN_DIM + h_off
                        ..SOLO_ACTION_HIDDEN_DIM + h_off + SOLO_ATTN_HEAD_DIM];
                    ws.scores[j] = dot_f32(q, k_vec) * inv_sqrt_d;
                }
                softmax_in_place(&mut ws.scores[..k]);
                let out_slice = &mut ws.attn_concat[i][h_off..h_off + SOLO_ATTN_HEAD_DIM];
                for j in 0..k {
                    let v_vec = &ws.qkv_buf[j][2 * SOLO_ACTION_HIDDEN_DIM + h_off
                        ..2 * SOLO_ACTION_HIDDEN_DIM + h_off + SOLO_ATTN_HEAD_DIM];
                    axpy_32(out_slice, v_vec, ws.scores[j]);
                }
            }
        }

        self.attn_out
            .forward_batch::<SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM>(
                &ws.attn_concat[..k],
                &mut ws.attn_proj[..k],
            );
        for i in 0..k {
            for d in 0..SOLO_ACTION_HIDDEN_DIM {
                ws.tokens[i][d] += ws.attn_proj[i][d];
            }
            self.act_ffn_ln
                .forward_to(&ws.tokens[i], &mut ws.ln_tokens[i]);
        }

        self.act_ffn1
            .forward_batch::<SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM>(
                &ws.ln_tokens[..k],
                &mut ws.ffn_h[..k],
            );
        for i in 0..k {
            gelu_in_place(&mut ws.ffn_h[i]);
        }
        self.act_ffn2
            .forward_batch::<SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM>(
                &ws.ffn_h[..k],
                &mut ws.attn_proj[..k],
            );
        for i in 0..k {
            for d in 0..SOLO_ACTION_HIDDEN_DIM {
                ws.tokens[i][d] += ws.attn_proj[i][d];
            }
        }

        self.act_score
            .forward_batch::<SOLO_ACTION_HIDDEN_DIM, 64>(&ws.tokens[..k], &mut ws.score_h[..k]);
        let mut logits = Vec::with_capacity(k);
        let act_out_b = self.act_out.b[0];
        let act_out_w = &self.act_out.w_t;
        for i in 0..k {
            gelu_in_place(&mut ws.score_h[i]);
            let l = ws.skip_logits[i] + act_out_b + dot_f32(act_out_w, &ws.score_h[i]);
            logits.push(l);
        }

        let mut priors = logits.clone();
        softmax_in_place(&mut priors);

        SoloNetEval {
            val_z,
            val_pwin,
            logits,
            priors,
        }
    }

    /// Evaluates `(val_z, val_pwin, logits, priors)` for a single state and up to `64` actions.
    pub fn evaluate_with_logits(
        &self,
        input: &[f32; INPUT_DIM],
        action_feats: &[[f32; ACTION_DIM]],
    ) -> SoloNetEval {
        let mut rule_feat = [0.0f32; RULE_DIM];
        rule_feat.copy_from_slice(&input[0..RULE_DIM]);
        let rule_cache = self.prepare_rule_cache(&rule_feat);
        let mut ws = SoloFastWorkspace::new();
        self.evaluate_with_rule_cache_ws(input, action_feats, &rule_cache, &mut ws)
    }

    /// Serializes weights to the canonical self-describing `LLNN` envelope (`f16` matrices + `f32`
    /// biases/LayerNorms + `SOLO_ENCODER_HASH`, ~1.65 MB).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(2 * 1024 * 1024);
        let dims = ModelDims {
            num_blocks: self.res_blocks.len(),
            ..SOLO_MODEL_DIMS
        };
        LlnnHeader::new(ModelFamily::SoloAz, dims, SOLO_ENCODER_HASH).write(&mut buf);
        self.write_layers(&mut buf);
        buf
    }

    fn write_layers(&self, buf: &mut Vec<u8>) {
        self.rule_fc1.write_bytes_f16(buf);
        self.rule_fc2.write_bytes_f16(buf);
        self.in_fc.write_bytes_f16(buf);
        self.in_ln.write_bytes(buf);
        for blk in &self.res_blocks {
            blk.write_bytes_f16(buf);
        }
        self.trunk_ln.write_bytes(buf);
        self.val_fc1.write_bytes_f16(buf);
        self.val_fc2.write_bytes_f16(buf);
        self.state_to_act.write_bytes_f16(buf);
        self.act_fc1.write_bytes_f16(buf);
        self.act_ln1.write_bytes(buf);
        self.act_film_fc.write_bytes_f16(buf);
        self.attn_ln.write_bytes(buf);
        self.attn_qkv.write_bytes_f16(buf);
        self.attn_out.write_bytes_f16(buf);
        self.act_ffn_ln.write_bytes(buf);
        self.act_ffn1.write_bytes_f16(buf);
        self.act_ffn2.write_bytes_f16(buf);
        self.act_score.write_bytes_f16(buf);
        self.act_out.write_bytes_f16(buf);
        self.act_skip.write_bytes_f16(buf);
    }

    fn read_layers(cursor: &mut BinaryCursor<'_>, num_blocks: usize) -> Result<Self, String> {
        let map_err = |e: lablife_nn::NnError| e.to_string();
        let rule_fc1 = SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?;
        let rule_fc2 = SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?;
        let in_fc = SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?;
        let in_ln = SoloFastLayerNorm::read_bytes(cursor).map_err(map_err)?;
        let mut res_blocks = Vec::with_capacity(num_blocks);
        for _ in 0..num_blocks {
            res_blocks.push(SoloFastResBlock::read_bytes_f16(cursor).map_err(map_err)?);
        }
        let net = Self {
            rule_fc1,
            rule_fc2,
            in_fc,
            in_ln,
            res_blocks,
            trunk_ln: SoloFastLayerNorm::read_bytes(cursor).map_err(map_err)?,
            val_fc1: SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?,
            val_fc2: SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?,
            state_to_act: SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?,
            act_fc1: SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?,
            act_ln1: SoloFastLayerNorm::read_bytes(cursor).map_err(map_err)?,
            act_film_fc: SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?,
            attn_ln: SoloFastLayerNorm::read_bytes(cursor).map_err(map_err)?,
            attn_qkv: SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?,
            attn_out: SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?,
            act_ffn_ln: SoloFastLayerNorm::read_bytes(cursor).map_err(map_err)?,
            act_ffn1: SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?,
            act_ffn2: SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?,
            act_score: SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?,
            act_out: SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?,
            act_skip: SoloFastLinear::read_bytes_f16(cursor).map_err(map_err)?,
        };
        cursor.ensure_eof().map_err(map_err)?;
        net.validate_layer_dims()?;
        Ok(net)
    }

    fn validate_layer_dims(&self) -> Result<(), String> {
        let map_err = |e: lablife_nn::NnError| e.to_string();
        self.rule_fc1
            .check_dims("rule_fc1", RULE_DIM, SOLO_RULE_HIDDEN_DIM)
            .map_err(map_err)?;
        self.rule_fc2
            .check_dims("rule_fc2", SOLO_RULE_HIDDEN_DIM, SOLO_RULE_HIDDEN_DIM)
            .map_err(map_err)?;
        self.in_fc
            .check_dims("in_fc", INPUT_DIM, SOLO_HIDDEN_DIM)
            .map_err(map_err)?;
        self.in_ln.check_dim("in_ln", SOLO_HIDDEN_DIM).map_err(map_err)?;
        for (i, blk) in self.res_blocks.iter().enumerate() {
            blk.check_dims(&format!("res[{i}]"), SOLO_HIDDEN_DIM, SOLO_RULE_HIDDEN_DIM)
                .map_err(map_err)?;
        }
        self.trunk_ln
            .check_dim("trunk_ln", SOLO_HIDDEN_DIM)
            .map_err(map_err)?;
        self.val_fc1
            .check_dims("val_fc1", SOLO_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM)
            .map_err(map_err)?;
        self.val_fc2
            .check_dims("val_fc2", SOLO_ACTION_HIDDEN_DIM, 2)
            .map_err(map_err)?;
        self.state_to_act
            .check_dims("state_to_act", SOLO_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM)
            .map_err(map_err)?;
        self.act_fc1
            .check_dims("act_fc1", ACTION_DIM, SOLO_ACTION_HIDDEN_DIM)
            .map_err(map_err)?;
        self.act_ln1
            .check_dim("act_ln1", SOLO_ACTION_HIDDEN_DIM)
            .map_err(map_err)?;
        self.act_film_fc
            .check_dims("act_film_fc", SOLO_RULE_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM * 2)
            .map_err(map_err)?;
        self.attn_ln
            .check_dim("attn_ln", SOLO_ACTION_HIDDEN_DIM)
            .map_err(map_err)?;
        self.attn_qkv
            .check_dims("attn_qkv", SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM * 3)
            .map_err(map_err)?;
        self.attn_out
            .check_dims("attn_out", SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM)
            .map_err(map_err)?;
        self.act_ffn_ln
            .check_dim("act_ffn_ln", SOLO_ACTION_HIDDEN_DIM)
            .map_err(map_err)?;
        self.act_ffn1
            .check_dims("act_ffn1", SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM)
            .map_err(map_err)?;
        self.act_ffn2
            .check_dims("act_ffn2", SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM)
            .map_err(map_err)?;
        self.act_score
            .check_dims("act_score", SOLO_ACTION_HIDDEN_DIM, 64)
            .map_err(map_err)?;
        self.act_out.check_dims("act_out", 64, 1).map_err(map_err)?;
        self.act_skip.check_dims("act_skip", ACTION_DIM, 1).map_err(map_err)?;
        Ok(())
    }

    /// Deserializes a canonical `LLNN` (`ModelFamily::SoloAz`) or legacy `SLZ2` checkpoint.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut cursor = BinaryCursor::new(bytes);
        let magic = cursor.peek_bytes::<4>().map_err(|e| e.to_string())?;
        if &magic == LLNN_MAGIC {
            let hdr = LlnnHeader::read(&mut cursor).map_err(|e| e.to_string())?;
            hdr.validate_exact(ModelFamily::SoloAz, SOLO_MODEL_DIMS, SOLO_ENCODER_HASH)
                .map_err(|e| e.to_string())?;
            return Self::read_layers(&mut cursor, hdr.dims.num_blocks);
        }
        if &magic == SLZ2_MAGIC {
            let _ = cursor.read_bytes::<4>().map_err(|e| e.to_string())?;
            let num_blocks = cursor.read_u32().map_err(|e| e.to_string())? as usize;
            if num_blocks != SOLO_NUM_RES_BLOCKS {
                return Err(format!(
                    "expected {SOLO_NUM_RES_BLOCKS} res blocks, got {num_blocks}"
                ));
            }
            return Self::read_layers(&mut cursor, num_blocks);
        }
        Err(format!("invalid solo model magic {magic:?} (expected LLNN or SLZ2)"))
    }

    /// Computes a Stochastic Weight Average (SWA) in `f32` across checkpoints from the same run.
    pub fn average(nets: &[&Self]) -> Result<Self, String> {
        let first = *nets
            .first()
            .ok_or_else(|| "cannot SWA average 0 nets".to_string())?;
        let n_blocks = first.res_blocks.len();
        for net in nets {
            if net.res_blocks.len() != n_blocks {
                return Err("SoloFastNet res_block count mismatch in SWA average".into());
            }
        }
        let avg_lin = |f: fn(&Self) -> &SoloFastLinear| -> Result<SoloFastLinear, String> {
            let v: Vec<&SoloFastLinear> = nets.iter().map(|n| f(n)).collect();
            SoloFastLinear::average(&v).map_err(|e| e.to_string())
        };
        let avg_ln = |f: fn(&Self) -> &SoloFastLayerNorm| -> Result<SoloFastLayerNorm, String> {
            let v: Vec<&SoloFastLayerNorm> = nets.iter().map(|n| f(n)).collect();
            SoloFastLayerNorm::average(&v).map_err(|e| e.to_string())
        };
        let mut res_blocks = Vec::with_capacity(n_blocks);
        for b in 0..n_blocks {
            let v: Vec<&SoloFastResBlock> = nets.iter().map(|n| &n.res_blocks[b]).collect();
            res_blocks.push(SoloFastResBlock::average(&v).map_err(|e| e.to_string())?);
        }
        Ok(Self {
            rule_fc1: avg_lin(|n| &n.rule_fc1)?,
            rule_fc2: avg_lin(|n| &n.rule_fc2)?,
            in_fc: avg_lin(|n| &n.in_fc)?,
            in_ln: avg_ln(|n| &n.in_ln)?,
            res_blocks,
            trunk_ln: avg_ln(|n| &n.trunk_ln)?,
            val_fc1: avg_lin(|n| &n.val_fc1)?,
            val_fc2: avg_lin(|n| &n.val_fc2)?,
            state_to_act: avg_lin(|n| &n.state_to_act)?,
            act_fc1: avg_lin(|n| &n.act_fc1)?,
            act_ln1: avg_ln(|n| &n.act_ln1)?,
            act_film_fc: avg_lin(|n| &n.act_film_fc)?,
            attn_ln: avg_ln(|n| &n.attn_ln)?,
            attn_qkv: avg_lin(|n| &n.attn_qkv)?,
            attn_out: avg_lin(|n| &n.attn_out)?,
            act_ffn_ln: avg_ln(|n| &n.act_ffn_ln)?,
            act_ffn1: avg_lin(|n| &n.act_ffn1)?,
            act_ffn2: avg_lin(|n| &n.act_ffn2)?,
            act_score: avg_lin(|n| &n.act_score)?,
            act_out: avg_lin(|n| &n.act_out)?,
            act_skip: avg_lin(|n| &n.act_skip)?,
        })
    }
}
