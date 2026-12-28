#![allow(clippy::large_stack_arrays)]

use crate::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM};
use crate::fast_net::{SOLO_ACTION_HIDDEN_DIM, SOLO_HIDDEN_DIM, SOLO_NUM_RES_BLOCKS};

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
