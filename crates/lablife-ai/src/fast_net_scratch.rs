use crate::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, RULE_DIM, STATE_DIM};
use crate::fast_net::{ACTION_HIDDEN_DIM, HIDDEN_DIM, MAX_LEAF_BATCH, RULE_HIDDEN_DIM};
use std::cell::RefCell;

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
