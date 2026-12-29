#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
use crate::metal_eval::{
    ACT_K_PAD, MetalF16SlabSlice, MetalFlatOutputs, STATE_K_PAD, pack_f32_to_f16_sat_padded,
};
#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
use lablife_ai::encoder::MAX_CANDIDATE_ACTIONS;
use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use lablife_ai::mcts::EvalOutput;
use lablife_nn::softmax_from_logits;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

// Empirically optimal M2 Max Metal f32 shapes (Burn 0.22.1 fusion + autotune):
// Raw M2 Max measurements:
//   K=4  B=2048: 406k evals/s (2.46us/leaf, 5.04ms) | B=1024: 274k/s | B=512: 155k/s
//   K=64 B=512 :  79k evals/s (12.7us/leaf, 6.50ms) | B=256 :  69k/s
//   Switching K=4 <-> K=64 costs ~1.6ms Fusion overhead -> use sticky bucket drain (up to 4 batches)!
pub const NUM_K_BUCKETS: usize = 2;
pub const GPU_K_BUCKETS: [usize; NUM_K_BUCKETS] = [4, 64];
pub const GPU_B_BUCKETS_K4: [usize; 6] = [64, 128, 256, 512, 1024, 2048];
pub const GPU_B_BUCKETS_K64: [usize; 4] = [64, 128, 256, 512];
pub const GPU_MAX_BATCH_BY_KB: [usize; NUM_K_BUCKETS] = [2048, 512];
#[cfg(feature = "metal-train")]
pub(super) const GPU_DISPATCH_IMMEDIATE_BY_KB: [usize; NUM_K_BUCKETS] = [1536, 480];
#[cfg(feature = "metal-train")]
pub(super) const GPU_COALESCE_US: u64 = 800;
#[cfg(feature = "metal-train")]
pub(super) const MAX_STICKY_STREAK: u8 = 4;
#[cfg(feature = "metal-train")]
pub(super) const CPU_STRAGGLER_MAX_B: usize = 12;
#[cfg(feature = "metal-train")]
pub(super) const CPU_STRAGGLER_MAX_FIBERS: usize = 32;

#[inline]
pub(super) fn k_bucket_index(k: usize) -> usize {
    usize::from(k > GPU_K_BUCKETS[0])
}

#[cfg(feature = "metal-train")]
#[inline]
pub(super) fn pad_batch_size_for_kb(kb: usize, actual: usize) -> usize {
    if kb == 0 {
        for &b in &GPU_B_BUCKETS_K4 {
            if actual <= b {
                return b;
            }
        }
        GPU_MAX_BATCH_BY_KB[0]
    } else {
        for &b in &GPU_B_BUCKETS_K64 {
            if actual <= b {
                return b;
            }
        }
        GPU_MAX_BATCH_BY_KB[1]
    }
}

/// Raw GPU output per leaf: `(ego_v, raw_logits)` — `softmax_from_logits` runs on worker CPU threads!
pub(super) type RawEvalOutput = ([f32; MAX_PLAYERS], Vec<f32>);

pub(super) struct LeafItem {
    pub(super) state: [f32; STATE_DIM],
    pub(super) actions: Vec<[f32; ACTION_DIM]>,
    pub(super) player_count: usize,
}

pub(super) enum ReplyPayload {
    Vec(Vec<RawEvalOutput>),
    #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
    Flat(MetalFlatOutputs),
}

impl ReplyPayload {
    pub(super) fn into_eval_outputs(self) -> Vec<EvalOutput> {
        match self {
            Self::Vec(outputs) => outputs
                .into_iter()
                .map(|(ego_v, logits)| {
                    let priors = softmax_from_logits(&logits);
                    (ego_v, logits, priors)
                })
                .collect(),
            #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
            Self::Flat(flat) => {
                let mut out = Vec::with_capacity(flat.v_probs.len());
                let mut offset = 0usize;
                for (ego_v, k_u16) in flat.v_probs.into_iter().zip(flat.tok_lens) {
                    let k = usize::from(k_u16);
                    let logits = if k > 0 {
                        let v = flat.logits_flat[offset..offset + k].to_vec();
                        offset += k;
                        v
                    } else {
                        Vec::new()
                    };
                    let priors = softmax_from_logits(&logits);
                    out.push((ego_v, logits, priors));
                }
                debug_assert_eq!(offset, flat.logits_flat.len());
                out
            }
        }
    }
}

pub(super) struct WorkerReply {
    pub(super) tag: usize,
    pub(super) payload: ReplyPayload,
    #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
    pub(super) recycled_slab: Option<PackedF16Slab>,
}

#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
pub(super) struct PackedF16Slab {
    states_f16: Vec<u16>,
    actions_f16: Vec<u16>,
    pub(super) tok_lens: Vec<u16>,
    tok_offsets: Vec<u32>,
    player_counts: Vec<u8>,
}

#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
impl PackedF16Slab {
    pub(super) fn with_capacity(leaves: usize, est_tokens: usize) -> Self {
        let mut tok_offsets = Vec::with_capacity(leaves + 1);
        tok_offsets.push(0);
        Self {
            states_f16: Vec::with_capacity(leaves * STATE_K_PAD),
            actions_f16: Vec::with_capacity(est_tokens * ACT_K_PAD),
            tok_lens: Vec::with_capacity(leaves),
            tok_offsets,
            player_counts: Vec::with_capacity(leaves),
        }
    }

    pub(super) fn clear(&mut self) {
        self.states_f16.clear();
        self.actions_f16.clear();
        self.tok_lens.clear();
        self.tok_offsets.truncate(1);
        if self.tok_offsets.is_empty() {
            self.tok_offsets.push(0);
        } else {
            self.tok_offsets[0] = 0;
        }
        self.player_counts.clear();
    }

    #[inline]
    pub(super) fn len(&self) -> usize {
        self.tok_lens.len()
    }

    #[inline]
    pub(super) fn is_empty(&self) -> bool {
        self.tok_lens.is_empty()
    }

    pub(super) fn push_leaf(
        &mut self,
        state: &[f32; STATE_DIM],
        actions: &[[f32; ACTION_DIM]],
        player_count: usize,
    ) {
        let k = actions.len();
        assert!(
            k <= MAX_CANDIDATE_ACTIONS,
            "PackedF16Slab action count {k} > MAX_CANDIDATE_ACTIONS"
        );
        let mut s_buf = [0u16; STATE_K_PAD];
        pack_f32_to_f16_sat_padded(state, &mut s_buf);
        self.states_f16.extend_from_slice(&s_buf);

        if k > 0 {
            self.actions_f16.reserve(k * ACT_K_PAD);
            let mut a_buf = [0u16; ACT_K_PAD];
            for act in actions {
                pack_f32_to_f16_sat_padded(act, &mut a_buf);
                self.actions_f16.extend_from_slice(&a_buf);
            }
        }
        let prev_off = self.tok_offsets.last().copied().unwrap_or(0);
        let next_off = prev_off.saturating_add(k as u32);
        debug_assert!(prev_off.checked_add(k as u32).is_some());
        self.tok_lens.push(k as u16);
        self.tok_offsets.push(next_off);
        self.player_counts
            .push(player_count.clamp(1, MAX_PLAYERS) as u8);
    }

    pub(super) fn slice(&self, start: usize, end: usize) -> MetalF16SlabSlice<'_> {
        let t_start = self.tok_offsets[start] as usize;
        let t_end = self.tok_offsets[end] as usize;
        MetalF16SlabSlice {
            states_f16: &self.states_f16[start * STATE_K_PAD..end * STATE_K_PAD],
            actions_f16: &self.actions_f16[t_start * ACT_K_PAD..t_end * ACT_K_PAD],
            tok_lens: &self.tok_lens[start..end],
            player_counts: &self.player_counts[start..end],
        }
    }
}

#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
pub(super) struct WorkerPackedF16Submission {
    pub(super) tag: usize,
    pub(super) model_id: u8,
    pub(super) slab: PackedF16Slab,
    pub(super) reply_tx: mpsc::Sender<WorkerReply>,
}

pub(super) struct WorkerSubmission {
    pub(super) tag: usize,
    pub(super) model_id: u8,
    pub(super) items: Vec<LeafItem>,
    pub(super) reply_tx: mpsc::Sender<WorkerReply>,
}

pub(super) enum ServerMsg {
    Submit(WorkerSubmission),
    #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
    SubmitPackedF16(WorkerPackedF16Submission),
    Shutdown,
}

#[cfg(feature = "metal-train")]
pub(super) struct ActiveSubmission {
    pub(super) tag: usize,
    pub(super) remaining: usize,
    pub(super) results: Vec<Option<RawEvalOutput>>,
    pub(super) reply_tx: Option<mpsc::Sender<WorkerReply>>,
    #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
    pub(super) recycled_slab: Option<PackedF16Slab>,
}

#[cfg(feature = "metal-train")]
pub(super) struct QueuedLeaf {
    pub(super) sub_id: usize,
    pub(super) local_idx: usize,
    pub(super) item: LeafItem,
}

#[derive(Debug, Default)]
pub struct GpuEvalStats {
    pub total_leaves: u64,
    pub total_tokens: u64,
    pub total_dispatches: u64,
    pub total_pack_us: u64,
    pub total_stage_us: u64,
    pub total_gpu_us: u64,
    pub total_wait_us: u64,
    pub k_bucket_leaves: [u64; NUM_K_BUCKETS],
    pub k_bucket_dispatches: [u64; NUM_K_BUCKETS],
}

pub(super) struct SharedMetrics {
    pub(super) total_leaves: AtomicU64,
    pub(super) total_tokens: AtomicU64,
    pub(super) total_dispatches: AtomicU64,
    pub(super) total_pack_us: AtomicU64,
    pub(super) total_stage_us: AtomicU64,
    pub(super) total_gpu_us: AtomicU64,
    pub(super) total_wait_us: AtomicU64,
    pub(super) k_bucket_leaves: [AtomicU64; NUM_K_BUCKETS],
    pub(super) k_bucket_dispatches: [AtomicU64; NUM_K_BUCKETS],
    pub(super) active_fibers: AtomicUsize,
    pub(super) server_alive: AtomicBool,
}

impl Default for SharedMetrics {
    fn default() -> Self {
        Self {
            total_leaves: AtomicU64::new(0),
            total_tokens: AtomicU64::new(0),
            total_dispatches: AtomicU64::new(0),
            total_pack_us: AtomicU64::new(0),
            total_stage_us: AtomicU64::new(0),
            total_gpu_us: AtomicU64::new(0),
            total_wait_us: AtomicU64::new(0),
            k_bucket_leaves: [AtomicU64::new(0), AtomicU64::new(0)],
            k_bucket_dispatches: [AtomicU64::new(0), AtomicU64::new(0)],
            active_fibers: AtomicUsize::new(0),
            server_alive: AtomicBool::new(true),
        }
    }
}

/// RAII guard guaranteeing `metrics.server_alive` is cleared on ANY exit path (including panic)
/// so workers holding their own `reply_tx` can never deadlock waiting on a dead server.
pub(super) struct ServerAliveGuard<'a>(pub(super) &'a SharedMetrics);
impl Drop for ServerAliveGuard<'_> {
    fn drop(&mut self) {
        self.0.server_alive.store(false, Ordering::Release);
    }
}

pub(super) fn recv_reply_or_server_dead(
    reply_rx: &mpsc::Receiver<WorkerReply>,
    server_alive: &AtomicBool,
) -> Option<WorkerReply> {
    loop {
        match reply_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(reply) => return Some(reply),
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !server_alive.load(Ordering::Acquire) {
                    return reply_rx.try_recv().ok();
                }
            }
        }
    }
}

#[cfg(feature = "metal-train")]
pub(super) struct StagingBuffers {
    pub(super) states: Vec<f32>,
    pub(super) actions: Vec<f32>,
    pub(super) action_mask: Vec<f32>,
    pub(super) player_mask: Vec<f32>,
}

#[cfg(feature = "metal-train")]
impl StagingBuffers {
    pub(super) fn new_for_kb(kb: usize) -> Self {
        let max_b = GPU_MAX_BATCH_BY_KB[kb];
        let k_pad = GPU_K_BUCKETS[kb];
        Self {
            states: vec![0.0f32; max_b * STATE_DIM],
            actions: vec![0.0f32; max_b * k_pad * ACTION_DIM],
            action_mask: vec![0.0f32; max_b * k_pad],
            player_mask: vec![0.0f32; max_b * MAX_PLAYERS],
        }
    }
}
