#![allow(clippy::large_stack_arrays)]

use crate::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM};
use crate::fast_net::{
    SOLO_ACTION_HIDDEN_DIM, SOLO_HIDDEN_DIM, SOLO_NUM_RES_BLOCKS, SoloFastLayerNorm,
    SoloFastLinear, SoloFastNet, f16_to_f32, f32_to_f16,
};

fn check_linear_finite(name: &str, lin: &SoloFastLinear) -> Result<(), String> {
    if let Some((idx, &v)) = lin
        .w_t
        .iter()
        .enumerate()
        .find(|(_, v)| !v.is_finite() || !f16_to_f32(f32_to_f16(**v)).is_finite())
    {
        return Err(format!("non-finite or f16-overflow weight in {name}.w_t[{idx}] = {v}"));
    }
    if let Some((idx, &v)) = lin.b.iter().enumerate().find(|(_, v)| !v.is_finite()) {
        return Err(format!("non-finite bias in {name}.b[{idx}] = {v}"));
    }
    Ok(())
}

fn check_ln_finite(name: &str, ln: &SoloFastLayerNorm) -> Result<(), String> {
    if let Some((idx, &v)) = ln.gamma.iter().enumerate().find(|(_, v)| !v.is_finite()) {
        return Err(format!("non-finite gamma in {name}.gamma[{idx}] = {v}"));
    }
    if let Some((idx, &v)) = ln.beta.iter().enumerate().find(|(_, v)| !v.is_finite()) {
        return Err(format!("non-finite beta in {name}.beta[{idx}] = {v}"));
    }
    Ok(())
}

/// Verifies every parameter tensor in `SoloFastNet` is finite in `f32` (and representable as
/// finite `f16` for weight matrices serialized into `LLNN`).
pub(crate) fn validate_solo_fast_net_finite(net: &SoloFastNet) -> Result<(), String> {
    check_linear_finite("rule_fc1", &net.rule_fc1)?;
    check_linear_finite("rule_fc2", &net.rule_fc2)?;
    check_linear_finite("in_fc", &net.in_fc)?;
    check_ln_finite("in_ln", &net.in_ln)?;
    for (i, blk) in net.res_blocks.iter().enumerate() {
        check_ln_finite(&format!("res[{i}].ln1"), &blk.ln1)?;
        check_linear_finite(&format!("res[{i}].fc1"), &blk.fc1)?;
        check_ln_finite(&format!("res[{i}].ln2"), &blk.ln2)?;
        check_linear_finite(&format!("res[{i}].film_fc"), &blk.film_fc)?;
        check_linear_finite(&format!("res[{i}].fc2"), &blk.fc2)?;
    }
    check_ln_finite("trunk_ln", &net.trunk_ln)?;
    check_linear_finite("val_fc1", &net.val_fc1)?;
    check_linear_finite("val_fc2", &net.val_fc2)?;
    check_linear_finite("state_to_act", &net.state_to_act)?;
    check_linear_finite("act_fc1", &net.act_fc1)?;
    check_ln_finite("act_ln1", &net.act_ln1)?;
    check_linear_finite("act_film_fc", &net.act_film_fc)?;
    check_ln_finite("attn_ln", &net.attn_ln)?;
    check_linear_finite("attn_qkv", &net.attn_qkv)?;
    check_linear_finite("attn_out", &net.attn_out)?;
    check_ln_finite("act_ffn_ln", &net.act_ffn_ln)?;
    check_linear_finite("act_ffn1", &net.act_ffn1)?;
    check_linear_finite("act_ffn2", &net.act_ffn2)?;
    check_linear_finite("act_score", &net.act_score)?;
    check_linear_finite("act_out", &net.act_out)?;
    check_linear_finite("act_skip", &net.act_skip)?;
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
