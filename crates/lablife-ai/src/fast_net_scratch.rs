use crate::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, RULE_DIM, STATE_DIM};
use crate::fast_net::{
    ACTION_HIDDEN_DIM, HIDDEN_DIM, MAX_LEAF_BATCH, NUM_RES_BLOCKS, RULE_HIDDEN_DIM,
};
use std::cell::RefCell;

/// Bit-exact equality check over fixed-length `f32` rule feature slices.
#[inline]
pub(crate) fn rule_feat_eq(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(x, y)| x.to_bits() == y.to_bits())
}

/// Precomputed rule embedding & per-block `FiLM` `[gamma, beta]` modulation tensors for a fixed
/// `rule_feat: [f32; RULE_DIM]`. Eliminates `rule_fc` and all `NUM_RES_BLOCKS` `film_fc` matmuls
/// across an MCTS tree or same-ruleset leaf batch.
#[derive(Clone, Debug)]
pub struct MpRuleCache {
    pub rule_feat: [f32; RULE_DIM],
    pub rule_h: [f32; RULE_HIDDEN_DIM],
    /// Per-block contiguous `[gamma_0..HIDDEN_DIM, beta_0..HIDDEN_DIM]` vectors ready for
    /// zero-copy `FastResBlock::forward_with_film` and `forward_batch_with_shared_film`.
    pub films: Vec<[f32; HIDDEN_DIM * 2]>,
}

impl MpRuleCache {
    /// Bit-exact check that `rule_feat` matches the vector used to construct this cache.
    #[inline]
    #[must_use]
    pub fn matches_rule_feat(&self, rule_feat: &[f32]) -> bool {
        rule_feat_eq(&self.rule_feat, rule_feat)
    }

    /// Returns `(gamma, beta)` slices of length `HIDDEN_DIM` for residual block `block`.
    #[inline]
    #[must_use]
    pub fn block_gamma_beta(&self, block: usize) -> (&[f32], &[f32]) {
        self.films[block].split_at(HIDDEN_DIM)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SingleScratch {
    pub(crate) rule_emb: [f32; RULE_HIDDEN_DIM],
    pub(crate) ha: [f32; HIDDEN_DIM],
    pub(crate) hb: [f32; HIDDEN_DIM],
    pub(crate) s1: [f32; HIDDEN_DIM],
    pub(crate) s2: [f32; HIDDEN_DIM],
    pub(crate) film: [f32; HIDDEN_DIM * 2],
    pub(crate) vh: [f32; ACTION_HIDDEN_DIM],
    pub(crate) v_logits: [f32; MAX_PLAYERS],
    pub(crate) s_proj: [f32; ACTION_HIDDEN_DIM],
}

impl SingleScratch {
    fn new() -> Self {
        Self {
            rule_emb: [0.0f32; RULE_HIDDEN_DIM],
            ha: [0.0f32; HIDDEN_DIM],
            hb: [0.0f32; HIDDEN_DIM],
            s1: [0.0f32; HIDDEN_DIM],
            s2: [0.0f32; HIDDEN_DIM],
            film: [0.0f32; HIDDEN_DIM * 2],
            vh: [0.0f32; ACTION_HIDDEN_DIM],
            v_logits: [0.0f32; MAX_PLAYERS],
            s_proj: [0.0f32; ACTION_HIDDEN_DIM],
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ActionScratch {
    pub(crate) tokens: Box<[[f32; ACTION_HIDDEN_DIM]]>,
    pub(crate) ln_tokens: Box<[[f32; ACTION_HIDDEN_DIM]]>,
    pub(crate) qkv_buf: Box<[[f32; ACTION_HIDDEN_DIM * 3]]>,
    pub(crate) attn_concat: Box<[[f32; ACTION_HIDDEN_DIM]]>,
    pub(crate) scores: [f32; MAX_CANDIDATE_ACTIONS],
    pub(crate) attn_proj: Box<[[f32; ACTION_HIDDEN_DIM]]>,
    pub(crate) ffn_h: Box<[[f32; ACTION_HIDDEN_DIM]]>,
    pub(crate) score_h: Box<[[f32; 64]]>,
}

impl ActionScratch {
    fn new() -> Self {
        Self {
            tokens: vec![[0.0f32; ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            ln_tokens: vec![[0.0f32; ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            qkv_buf: vec![[0.0f32; ACTION_HIDDEN_DIM * 3]; MAX_CANDIDATE_ACTIONS]
                .into_boxed_slice(),
            attn_concat: vec![[0.0f32; ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS]
                .into_boxed_slice(),
            scores: [0.0f32; MAX_CANDIDATE_ACTIONS],
            attn_proj: vec![[0.0f32; ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            ffn_h: vec![[0.0f32; ACTION_HIDDEN_DIM]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
            score_h: vec![[0.0f32; 64]; MAX_CANDIDATE_ACTIONS].into_boxed_slice(),
        }
    }
}

/// Reusable heap-backed scratch workspace for `FastNet::evaluate_with_rule_cache_ws`
/// (small stack footprint safe for macOS 512 KB worker threads and `wasm32`).
#[derive(Clone, Debug)]
pub struct MpFastWorkspace {
    pub(crate) single: Box<SingleScratch>,
    pub(crate) action: ActionScratch,
}

impl Default for MpFastWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl MpFastWorkspace {
    #[must_use]
    pub fn new() -> Self {
        Self {
            single: Box::new(SingleScratch::new()),
            action: ActionScratch::new(),
        }
    }
}

pub(crate) struct BatchScratch {
    pub(crate) rule_in: Box<[[f32; RULE_DIM]]>,
    pub(crate) rule_embs: Box<[[f32; RULE_HIDDEN_DIM]]>,
    pub(crate) ha: Box<[[f32; HIDDEN_DIM]]>,
    pub(crate) hb: Box<[[f32; HIDDEN_DIM]]>,
    pub(crate) s1: Box<[[f32; HIDDEN_DIM]]>,
    pub(crate) s2: Box<[[f32; HIDDEN_DIM]]>,
    pub(crate) films: Box<[[f32; HIDDEN_DIM * 2]]>,
    pub(crate) vh: Box<[[f32; ACTION_HIDDEN_DIM]]>,
    pub(crate) v_logits: Box<[[f32; MAX_PLAYERS]]>,
    pub(crate) s_projs: Box<[[f32; ACTION_HIDDEN_DIM]]>,
    /// Reusable zero-alloc `FiLM` scratch for same-ruleset chunks inside `evaluate_batch`.
    pub(crate) local_rule_feat: [f32; RULE_DIM],
    pub(crate) local_rule_h: [f32; RULE_HIDDEN_DIM],
    pub(crate) local_films: Vec<[f32; HIDDEN_DIM * 2]>,
}

impl BatchScratch {
    fn new() -> Self {
        Self {
            rule_in: vec![[0.0f32; RULE_DIM]; MAX_LEAF_BATCH].into_boxed_slice(),
            rule_embs: vec![[0.0f32; RULE_HIDDEN_DIM]; MAX_LEAF_BATCH].into_boxed_slice(),
            ha: vec![[0.0f32; HIDDEN_DIM]; MAX_LEAF_BATCH].into_boxed_slice(),
            hb: vec![[0.0f32; HIDDEN_DIM]; MAX_LEAF_BATCH].into_boxed_slice(),
            s1: vec![[0.0f32; HIDDEN_DIM]; MAX_LEAF_BATCH].into_boxed_slice(),
            s2: vec![[0.0f32; HIDDEN_DIM]; MAX_LEAF_BATCH].into_boxed_slice(),
            films: vec![[0.0f32; HIDDEN_DIM * 2]; MAX_LEAF_BATCH].into_boxed_slice(),
            vh: vec![[0.0f32; ACTION_HIDDEN_DIM]; MAX_LEAF_BATCH].into_boxed_slice(),
            v_logits: vec![[0.0f32; MAX_PLAYERS]; MAX_LEAF_BATCH].into_boxed_slice(),
            s_projs: vec![[0.0f32; ACTION_HIDDEN_DIM]; MAX_LEAF_BATCH].into_boxed_slice(),
            local_rule_feat: [0.0f32; RULE_DIM],
            local_rule_h: [0.0f32; RULE_HIDDEN_DIM],
            local_films: vec![[0.0f32; HIDDEN_DIM * 2]; NUM_RES_BLOCKS],
        }
    }
}

pub(crate) struct FastNetScratch {
    pub(crate) single: SingleScratch,
    pub(crate) batch: BatchScratch,
    pub(crate) action: ActionScratch,
}

impl FastNetScratch {
    fn new() -> Self {
        let _ = (ACTION_DIM, STATE_DIM);
        Self {
            single: SingleScratch::new(),
            batch: BatchScratch::new(),
            action: ActionScratch::new(),
        }
    }
}

thread_local! {
    static FAST_NET_SCRATCH: RefCell<Box<FastNetScratch>> =
        RefCell::new(Box::new(FastNetScratch::new()));
}

#[inline]
pub(crate) fn with_fast_net_scratch<R>(f: impl FnOnce(&mut FastNetScratch) -> R) -> R {
    FAST_NET_SCRATCH.with(|cell| f(&mut cell.borrow_mut()))
}
