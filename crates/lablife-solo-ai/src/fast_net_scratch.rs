#![allow(clippy::large_stack_arrays)]

use crate::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM};
use crate::fast_net::{
    SOLO_ACTION_HIDDEN_DIM, SOLO_HIDDEN_DIM, SOLO_NUM_RES_BLOCKS, SOLO_RULE_HIDDEN_DIM, SoloFastNet,
};
use lablife_nn::NnError;

/// Maximum state batch width for AMX/SIMD batched `SoloFastNet` trunk GEMMs.
pub const MAX_SOLO_TRUNK_BATCH: usize = 16;
/// Maximum concatenated action tokens evaluated in a single batched policy GEMM chunk.
pub(crate) const MAX_BATCH_TOKENS: usize = 256;

/// Verifies every parameter tensor in `SoloFastNet` is finite in `f32` (and representable as
/// finite `f16` for weight matrices serialized into `LLNN`) and every `LayerNorm` has positive
/// finite `eps`.
pub(crate) fn validate_solo_fast_net_finite(net: &SoloFastNet) -> Result<(), NnError> {
    net.rule_fc1.validate_f16_finite("rule_fc1")?;
    net.rule_fc2.validate_f16_finite("rule_fc2")?;
    net.in_fc.validate_f16_finite("in_fc")?;
    net.in_ln.validate_finite("in_ln")?;
    for (i, blk) in net.res_blocks.iter().enumerate() {
        blk.validate_f16_finite(&format!("res[{i}]"))?;
    }
    net.trunk_ln.validate_finite("trunk_ln")?;
    net.val_fc1.validate_f16_finite("val_fc1")?;
    net.val_fc2.validate_f16_finite("val_fc2")?;
    net.state_to_act.validate_f16_finite("state_to_act")?;
    net.act_fc1.validate_f16_finite("act_fc1")?;
    net.act_ln1.validate_finite("act_ln1")?;
    net.act_film_fc.validate_f16_finite("act_film_fc")?;
    net.attn_ln.validate_finite("attn_ln")?;
    net.attn_qkv.validate_f16_finite("attn_qkv")?;
    net.attn_out.validate_f16_finite("attn_out")?;
    net.act_ffn_ln.validate_finite("act_ffn_ln")?;
    net.act_ffn1.validate_f16_finite("act_ffn1")?;
    net.act_ffn2.validate_f16_finite("act_ffn2")?;
    net.act_score.validate_f16_finite("act_score")?;
    net.act_out.validate_f16_finite("act_out")?;
    net.act_skip.validate_f16_finite("act_skip")?;
    Ok(())
}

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
    pub(crate) ha: [f32; SOLO_HIDDEN_DIM],
    pub(crate) hb: [f32; SOLO_HIDDEN_DIM],
    pub(crate) s1: [f32; SOLO_HIDDEN_DIM],
    pub(crate) s2: [f32; SOLO_HIDDEN_DIM],
    pub(crate) vh: [f32; SOLO_ACTION_HIDDEN_DIM],
    pub(crate) s_proj: [f32; SOLO_ACTION_HIDDEN_DIM],
    /// Reusable leaf action-feature scratch buffer for zero-alloc MCTS interior leaf encoding.
    pub leaf_actions: Box<[[f32; ACTION_DIM]]>,
    pub(crate) tokens: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    pub(crate) ln_tokens: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    pub(crate) qkv_buf: Box<[[f32; SOLO_ACTION_HIDDEN_DIM * 3]]>,
    pub(crate) attn_concat: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    pub(crate) attn_proj: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    pub(crate) ffn_h: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    pub(crate) score_h: Box<[[f32; 64]]>,
    pub(crate) skip_logits: [f32; MAX_CANDIDATE_ACTIONS],
    pub(crate) scores: [f32; MAX_CANDIDATE_ACTIONS],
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

/// Reusable heap-backed batch scratch workspace for `SoloFastNet` batched trunk & action-token
/// evaluations (tiny stack footprint so macOS 512 KB worker threads and `wasm32` 1 MB stacks
/// never overflow).
#[derive(Clone, Debug)]
pub struct SoloFastBatchWorkspace {
    pub(crate) ha: Box<[[f32; SOLO_HIDDEN_DIM]]>,
    pub(crate) hb: Box<[[f32; SOLO_HIDDEN_DIM]]>,
    pub(crate) s1: Box<[[f32; SOLO_HIDDEN_DIM]]>,
    pub(crate) s2: Box<[[f32; SOLO_HIDDEN_DIM]]>,
    pub(crate) vh: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    pub(crate) v_raw: Box<[[f32; 2]]>,
    pub(crate) s_proj: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    pub(crate) rule_in: Box<[[f32; RULE_DIM]]>,
    pub(crate) rule_h1: Box<[[f32; SOLO_RULE_HIDDEN_DIM]]>,
    pub(crate) rule_emb: Box<[[f32; SOLO_RULE_HIDDEN_DIM]]>,
    pub(crate) block_films: Box<[[f32; SOLO_HIDDEN_DIM * 2]]>,
    pub(crate) act_films: Box<[[f32; SOLO_ACTION_HIDDEN_DIM * 2]]>,
    pub(crate) val_out: [(f32, f32); MAX_SOLO_TRUNK_BATCH],
    pub(crate) flat_actions: Box<[[f32; ACTION_DIM]]>,
    pub(crate) tokens: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    pub(crate) ln_tokens: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    pub(crate) qkv_buf: Box<[[f32; SOLO_ACTION_HIDDEN_DIM * 3]]>,
    pub(crate) attn_concat: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    pub(crate) attn_proj: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    pub(crate) ffn_h: Box<[[f32; SOLO_ACTION_HIDDEN_DIM]]>,
    pub(crate) score_h: Box<[[f32; 64]]>,
    pub(crate) skip_logits: Box<[f32]>,
    pub(crate) scores: [f32; MAX_CANDIDATE_ACTIONS],
}

impl Default for SoloFastBatchWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl SoloFastBatchWorkspace {
    pub fn new() -> Self {
        Self {
            ha: vec![[0.0; SOLO_HIDDEN_DIM]; MAX_SOLO_TRUNK_BATCH].into_boxed_slice(),
            hb: vec![[0.0; SOLO_HIDDEN_DIM]; MAX_SOLO_TRUNK_BATCH].into_boxed_slice(),
            s1: vec![[0.0; SOLO_HIDDEN_DIM]; MAX_SOLO_TRUNK_BATCH].into_boxed_slice(),
            s2: vec![[0.0; SOLO_HIDDEN_DIM]; MAX_SOLO_TRUNK_BATCH].into_boxed_slice(),
            vh: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_SOLO_TRUNK_BATCH].into_boxed_slice(),
            v_raw: vec![[0.0; 2]; MAX_SOLO_TRUNK_BATCH].into_boxed_slice(),
            s_proj: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_SOLO_TRUNK_BATCH].into_boxed_slice(),
            rule_in: vec![[0.0; RULE_DIM]; MAX_SOLO_TRUNK_BATCH].into_boxed_slice(),
            rule_h1: vec![[0.0; SOLO_RULE_HIDDEN_DIM]; MAX_SOLO_TRUNK_BATCH].into_boxed_slice(),
            rule_emb: vec![[0.0; SOLO_RULE_HIDDEN_DIM]; MAX_SOLO_TRUNK_BATCH].into_boxed_slice(),
            block_films: vec![[0.0; SOLO_HIDDEN_DIM * 2]; MAX_SOLO_TRUNK_BATCH].into_boxed_slice(),
            act_films: vec![[0.0; SOLO_ACTION_HIDDEN_DIM * 2]; MAX_SOLO_TRUNK_BATCH]
                .into_boxed_slice(),
            val_out: [(0.0, 0.0); MAX_SOLO_TRUNK_BATCH],
            flat_actions: vec![[0.0; ACTION_DIM]; MAX_BATCH_TOKENS].into_boxed_slice(),
            tokens: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_BATCH_TOKENS].into_boxed_slice(),
            ln_tokens: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_BATCH_TOKENS].into_boxed_slice(),
            qkv_buf: vec![[0.0; SOLO_ACTION_HIDDEN_DIM * 3]; MAX_BATCH_TOKENS].into_boxed_slice(),
            attn_concat: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_BATCH_TOKENS].into_boxed_slice(),
            attn_proj: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_BATCH_TOKENS].into_boxed_slice(),
            ffn_h: vec![[0.0; SOLO_ACTION_HIDDEN_DIM]; MAX_BATCH_TOKENS].into_boxed_slice(),
            score_h: vec![[0.0; 64]; MAX_BATCH_TOKENS].into_boxed_slice(),
            skip_logits: vec![0.0; MAX_BATCH_TOKENS].into_boxed_slice(),
            scores: [0.0; MAX_CANDIDATE_ACTIONS],
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::fast_net::SoloFastNet;

    #[test]
    fn solo_validate_finite_delegates_to_lablife_nn_and_checks_ln_eps() {
        let net = SoloFastNet::deterministic_random(17);
        assert!(net.validate_finite().is_ok());

        let mut bad_eps = SoloFastNet::deterministic_random(17);
        bad_eps.res_blocks[1].ln2.eps = 0.0;
        let err = bad_eps
            .validate_finite()
            .expect_err("zero LayerNorm eps must fail");
        assert!(err.to_string().contains("res[1].ln2"), "got: {err}");

        let mut nan_eps = SoloFastNet::deterministic_random(17);
        nan_eps.trunk_ln.eps = f32::NAN;
        assert!(
            nan_eps
                .validate_finite()
                .expect_err("NaN LayerNorm eps must fail")
                .to_string()
                .contains("trunk_ln")
        );

        let mut ovf = SoloFastNet::deterministic_random(17);
        ovf.act_skip.w_t[0] = lablife_nn::F16_MAX_FINITE + 1.0;
        assert!(
            ovf.validate_finite()
                .expect_err("f16-overflow weight must fail")
                .to_string()
                .contains("act_skip.w_t[0]")
        );
    }
}
