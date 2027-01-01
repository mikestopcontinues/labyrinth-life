#![allow(
    clippy::large_stack_arrays,
    clippy::needless_range_loop,
    clippy::too_many_arguments
)]

use crate::encoder::{
    ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM, SOLO_ENCODER_HASH_ID, STATE_DIM,
};
use crate::error::SoloAiError;
pub use crate::fast_net_scratch::{SoloFastWorkspace, SoloRuleCache};
pub use lablife_nn::{
    ActionSetScratch, FastActionSetBlock, FastLayerNorm as SoloFastLayerNorm,
    FastLinear as SoloFastLinear, FastResBlock as SoloFastResBlock, LLNN_MAGIC, LlnnHeader,
    ModelDims, ModelFamily, f16_to_f32, f32_to_f16, fast_gelu, fast_sigmoid, gelu_in_place,
};
use lablife_nn::{BinaryCursor, NnError, dot_f32, softmax_in_place};

pub const SOLO_HIDDEN_DIM: usize = 256;
pub const SOLO_RULE_HIDDEN_DIM: usize = 64;
pub const SOLO_ACTION_HIDDEN_DIM: usize = 128;
pub const SOLO_ATTN_HEADS: usize = 4;
pub const SOLO_ATTN_HEAD_DIM: usize = SOLO_ACTION_HIDDEN_DIM / SOLO_ATTN_HEADS; // 32
pub const SOLO_NUM_RES_BLOCKS: usize = 3;

pub const SOLO_MODEL_DIMS: ModelDims = ModelDims {
    rule_dim: RULE_DIM,
    state_dim: STATE_DIM,
    action_dim: ACTION_DIM,
    hidden_dim: SOLO_HIDDEN_DIM,
    rule_hidden_dim: SOLO_RULE_HIDDEN_DIM,
    action_hidden_dim: SOLO_ACTION_HIDDEN_DIM,
    num_blocks: SOLO_NUM_RES_BLOCKS,
};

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
/// Serializes strictly to and from canonical `LLNN` (`f16` weights + `SOLO_ENCODER_HASH`, ~1.65 MB).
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
    /// Shared 4-head Action-Set Self-Attention + FFN + `128 -> 64 -> 1` scoring head.
    pub action_set: FastActionSetBlock,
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
            action_set: FastActionSetBlock::deterministic_random(seed + 18),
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
        self.finish_policy_from_tokens(k, val_z, val_pwin, &rule_cache.act_film, ws)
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
        self.finish_policy_from_tokens(k, val_z, val_pwin, &rule_cache.act_film, ws)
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
        act_film: &[f32; SOLO_ACTION_HIDDEN_DIM * 2],
        ws: &mut SoloFastWorkspace,
    ) -> SoloNetEval {
        for i in 0..k {
            self.act_ln1.forward_in_place(&mut ws.tokens[i]);
            for j in 0..SOLO_ACTION_HIDDEN_DIM {
                let a_mod =
                    ws.tokens[i][j] * (1.0 + act_film[j]) + act_film[SOLO_ACTION_HIDDEN_DIM + j];
                ws.tokens[i][j] = fast_gelu(ws.s_proj[j] + a_mod);
            }
        }

        self.action_set.forward_single(
            &mut ws.tokens[..k],
            Some(&ws.skip_logits[..k]),
            &mut ws.logits[..k],
            &mut ws.action_set,
        );

        let logits = ws.logits[..k].to_vec();
        let mut priors = logits.clone();
        softmax_in_place(&mut priors);

        SoloNetEval {
            val_z,
            val_pwin,
            logits,
            priors,
        }
    }

    /// Evaluates `(val_z, val_pwin, logits, priors)` for a single state and up to `64` actions
    /// using a thread-local reusable workspace (zero per-call heap allocations).
    pub fn evaluate_with_logits(
        &self,
        input: &[f32; INPUT_DIM],
        action_feats: &[[f32; ACTION_DIM]],
    ) -> SoloNetEval {
        thread_local! {
            static SOLO_SCRATCH: std::cell::RefCell<Box<SoloFastWorkspace>> =
                std::cell::RefCell::new(Box::new(SoloFastWorkspace::new()));
        }
        let mut rule_feat = [0.0f32; RULE_DIM];
        rule_feat.copy_from_slice(&input[0..RULE_DIM]);
        let rule_cache = self.prepare_rule_cache(&rule_feat);
        SOLO_SCRATCH.with(|cell| {
            let mut ws = cell.borrow_mut();
            self.evaluate_with_rule_cache_ws(input, action_feats, &rule_cache, &mut ws)
        })
    }

    /// Verifies every parameter tensor in this `SoloFastNet` is finite (and `f16`-safe for weights).
    pub fn validate_finite(&self) -> Result<(), SoloAiError> {
        crate::fast_net_scratch::validate_solo_fast_net_finite(self).map_err(Into::into)
    }

    /// Serializes weights to the canonical self-describing `LLNN` envelope (`f16` matrices + `f32`
    /// biases/LayerNorms + `SOLO_ENCODER_HASH`, ~1.65 MB).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(2 * 1024 * 1024);
        let dims = ModelDims {
            num_blocks: self.res_blocks.len(),
            ..SOLO_MODEL_DIMS
        };
        LlnnHeader::new(ModelFamily::SoloAz, dims, SOLO_ENCODER_HASH_ID.as_u64()).write(&mut buf);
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
        self.action_set.write_bytes_f16(buf);
        self.act_skip.write_bytes_f16(buf);
    }

    fn read_layers(cursor: &mut BinaryCursor<'_>, num_blocks: usize) -> Result<Self, SoloAiError> {
        let rule_fc1 = SoloFastLinear::read_bytes_f16(cursor)?;
        let rule_fc2 = SoloFastLinear::read_bytes_f16(cursor)?;
        let in_fc = SoloFastLinear::read_bytes_f16(cursor)?;
        let in_ln = SoloFastLayerNorm::read_bytes(cursor)?;
        let mut res_blocks = Vec::with_capacity(num_blocks);
        for _ in 0..num_blocks {
            res_blocks.push(SoloFastResBlock::read_bytes_f16(cursor)?);
        }
        let net = Self {
            rule_fc1,
            rule_fc2,
            in_fc,
            in_ln,
            res_blocks,
            trunk_ln: SoloFastLayerNorm::read_bytes(cursor)?,
            val_fc1: SoloFastLinear::read_bytes_f16(cursor)?,
            val_fc2: SoloFastLinear::read_bytes_f16(cursor)?,
            state_to_act: SoloFastLinear::read_bytes_f16(cursor)?,
            act_fc1: SoloFastLinear::read_bytes_f16(cursor)?,
            act_ln1: SoloFastLayerNorm::read_bytes(cursor)?,
            act_film_fc: SoloFastLinear::read_bytes_f16(cursor)?,
            action_set: FastActionSetBlock::read_bytes_f16(cursor)?,
            act_skip: SoloFastLinear::read_bytes_f16(cursor)?,
        };
        cursor.ensure_eof()?;
        net.validate_layer_dims()?;
        Ok(net)
    }

    fn validate_layer_dims(&self) -> Result<(), NnError> {
        self.rule_fc1
            .check_dims("rule_fc1", RULE_DIM, SOLO_RULE_HIDDEN_DIM)?;
        self.rule_fc2
            .check_dims("rule_fc2", SOLO_RULE_HIDDEN_DIM, SOLO_RULE_HIDDEN_DIM)?;
        self.in_fc.check_dims("in_fc", INPUT_DIM, SOLO_HIDDEN_DIM)?;
        self.in_ln.check_dim("in_ln", SOLO_HIDDEN_DIM)?;
        for (i, blk) in self.res_blocks.iter().enumerate() {
            blk.check_dims(&format!("res[{i}]"), SOLO_HIDDEN_DIM, SOLO_RULE_HIDDEN_DIM)?;
        }
        self.trunk_ln.check_dim("trunk_ln", SOLO_HIDDEN_DIM)?;
        self.val_fc1
            .check_dims("val_fc1", SOLO_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM)?;
        self.val_fc2
            .check_dims("val_fc2", SOLO_ACTION_HIDDEN_DIM, 2)?;
        self.state_to_act
            .check_dims("state_to_act", SOLO_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM)?;
        self.act_fc1
            .check_dims("act_fc1", ACTION_DIM, SOLO_ACTION_HIDDEN_DIM)?;
        self.act_ln1.check_dim("act_ln1", SOLO_ACTION_HIDDEN_DIM)?;
        self.act_film_fc.check_dims(
            "act_film_fc",
            SOLO_RULE_HIDDEN_DIM,
            SOLO_ACTION_HIDDEN_DIM * 2,
        )?;
        self.action_set.check_dims()?;
        self.act_skip.check_dims("act_skip", ACTION_DIM, 1)?;
        Ok(())
    }

    /// Deserializes a canonical self-describing `LLNN` (`ModelFamily::SoloAz`) checkpoint.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SoloAiError> {
        let mut cursor = BinaryCursor::new(bytes);
        let hdr = LlnnHeader::read(&mut cursor)?;
        hdr.validate_exact(
            ModelFamily::SoloAz,
            SOLO_MODEL_DIMS,
            SOLO_ENCODER_HASH_ID.as_u64(),
        )?;
        Self::read_layers(&mut cursor, hdr.dims.num_blocks)
    }

    /// Computes a Stochastic Weight Average (SWA) in `f32` across checkpoints from the same run.
    pub fn average(nets: &[&Self]) -> Result<Self, SoloAiError> {
        let first = *nets.first().ok_or(SoloAiError::EmptySwaBatch)?;
        let n_blocks = first.res_blocks.len();
        for net in nets {
            if net.res_blocks.len() != n_blocks {
                return Err(SoloAiError::ResBlockCountMismatch {
                    expected: n_blocks,
                    found: net.res_blocks.len(),
                });
            }
        }
        let avg_lin = |f: fn(&Self) -> &SoloFastLinear| -> Result<SoloFastLinear, NnError> {
            let v: Vec<&SoloFastLinear> = nets.iter().map(|n| f(n)).collect();
            SoloFastLinear::average(&v)
        };
        let avg_ln = |f: fn(&Self) -> &SoloFastLayerNorm| -> Result<SoloFastLayerNorm, NnError> {
            let v: Vec<&SoloFastLayerNorm> = nets.iter().map(|n| f(n)).collect();
            SoloFastLayerNorm::average(&v)
        };
        let mut res_blocks = Vec::with_capacity(n_blocks);
        for b in 0..n_blocks {
            let v: Vec<&SoloFastResBlock> = nets.iter().map(|n| &n.res_blocks[b]).collect();
            res_blocks.push(SoloFastResBlock::average(&v)?);
        }
        let action_sets: Vec<&FastActionSetBlock> = nets.iter().map(|n| &n.action_set).collect();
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
            action_set: FastActionSetBlock::average(&action_sets)?,
            act_skip: avg_lin(|n| &n.act_skip)?,
        })
    }
}
