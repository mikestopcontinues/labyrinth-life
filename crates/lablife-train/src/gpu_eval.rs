#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use crate::metal_eval::{
    ACT_K_PAD, METAL_MAX_B, METAL_MAX_T, MetalF16SlabSlice, MetalFastNetEngine, MetalFlatOutputs,
    MetalInFlight, MetalLeafInput, STATE_K_PAD, pack_f32_to_f16_sat_padded,
};
use crate::model::{FastNet, LabyrinthNet, LabyrinthNetConfig};
use burn::prelude::*;
use burn::tensor::FloatDType;
use core::cell::RefCell;
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll, Waker};
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use lablife_ai::encoder::MAX_CANDIDATE_ACTIONS;
use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use lablife_ai::fast_net::softmax_from_logits;
use lablife_ai::mcts::{AsyncLeafEvaluator, EvalOutput};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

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
const GPU_DISPATCH_IMMEDIATE_BY_KB: [usize; NUM_K_BUCKETS] = [1536, 480];
const GPU_COALESCE_US: u64 = 800;
const MAX_STICKY_STREAK: u8 = 4;
const CPU_STRAGGLER_MAX_B: usize = 12;
const CPU_STRAGGLER_MAX_FIBERS: usize = 32;

#[inline]
fn k_bucket_index(k: usize) -> usize {
    usize::from(k > GPU_K_BUCKETS[0])
}

#[inline]
fn pad_batch_size_for_kb(kb: usize, actual: usize) -> usize {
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
type RawEvalOutput = ([f32; MAX_PLAYERS], Vec<f32>);

struct LeafItem {
    state: [f32; STATE_DIM],
    actions: Vec<[f32; ACTION_DIM]>,
    player_count: usize,
}

enum ReplyPayload {
    Vec(Vec<RawEvalOutput>),
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    Flat(MetalFlatOutputs),
}

impl ReplyPayload {
    fn into_eval_outputs(self) -> Vec<EvalOutput> {
        match self {
            Self::Vec(outputs) => outputs
                .into_iter()
                .map(|(ego_v, logits)| {
                    let priors = softmax_from_logits(&logits);
                    (ego_v, logits, priors)
                })
                .collect(),
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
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

struct WorkerReply {
    tag: usize,
    payload: ReplyPayload,
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    recycled_slab: Option<PackedF16Slab>,
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
struct PackedF16Slab {
    states_f16: Vec<u16>,
    actions_f16: Vec<u16>,
    tok_lens: Vec<u16>,
    tok_offsets: Vec<u32>,
    player_counts: Vec<u8>,
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
impl PackedF16Slab {
    fn with_capacity(leaves: usize, est_tokens: usize) -> Self {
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

    fn clear(&mut self) {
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
    fn len(&self) -> usize {
        self.tok_lens.len()
    }

    #[inline]
    fn is_empty(&self) -> bool {
        self.tok_lens.is_empty()
    }

    fn push_leaf(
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
        let next_off = self
            .tok_offsets
            .last()
            .copied()
            .unwrap_or(0)
            .checked_add(k as u32)
            .expect("PackedF16Slab u32 token offset overflow");
        self.tok_lens.push(k as u16);
        self.tok_offsets.push(next_off);
        self.player_counts
            .push(player_count.clamp(1, MAX_PLAYERS) as u8);
    }

    fn slice(&self, start: usize, end: usize) -> MetalF16SlabSlice<'_> {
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

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
struct WorkerPackedF16Submission {
    tag: usize,
    model_id: u8,
    slab: PackedF16Slab,
    reply_tx: mpsc::Sender<WorkerReply>,
}

struct WorkerSubmission {
    tag: usize,
    model_id: u8,
    items: Vec<LeafItem>,
    reply_tx: mpsc::Sender<WorkerReply>,
}

enum ServerMsg {
    Submit(WorkerSubmission),
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    SubmitPackedF16(WorkerPackedF16Submission),
    Shutdown,
}

struct ActiveSubmission {
    tag: usize,
    remaining: usize,
    results: Vec<Option<RawEvalOutput>>,
    reply_tx: Option<mpsc::Sender<WorkerReply>>,
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    recycled_slab: Option<PackedF16Slab>,
}

struct QueuedLeaf {
    sub_id: usize,
    local_idx: usize,
    item: LeafItem,
}

struct PendingGpuBatch {
    kb: usize,
    k_pad: usize,
    actual_b: usize,
    combined_t: Tensor<2>,
    batch: Vec<QueuedLeaf>,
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

struct SharedMetrics {
    total_leaves: AtomicU64,
    total_tokens: AtomicU64,
    total_dispatches: AtomicU64,
    total_pack_us: AtomicU64,
    total_stage_us: AtomicU64,
    total_gpu_us: AtomicU64,
    total_wait_us: AtomicU64,
    k_bucket_leaves: [AtomicU64; NUM_K_BUCKETS],
    k_bucket_dispatches: [AtomicU64; NUM_K_BUCKETS],
    active_fibers: AtomicUsize,
    server_alive: AtomicBool,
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
struct ServerAliveGuard<'a>(&'a SharedMetrics);
impl Drop for ServerAliveGuard<'_> {
    fn drop(&mut self) {
        self.0.server_alive.store(false, Ordering::Release);
    }
}

fn recv_reply_or_server_dead(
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

struct StagingBuffers {
    states: Vec<f32>,
    actions: Vec<f32>,
    action_mask: Vec<f32>,
    player_mask: Vec<f32>,
}

impl StagingBuffers {
    fn new_for_kb(kb: usize) -> Self {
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

/// Dedicated single-stream Burn Metal `f32` (or configurable dtype) batched inference server:
/// - Asymmetric batch sizing (`K=4` up to `B=2048` @ 406k evals/s, `K=64` up to `B=512` @ 79k evals/s)
/// - Sticky K-bucket draining (up to 4 consecutive batches per bucket to amortize Fusion switch cost)
/// - Exact per-leaf K-routing, single `Tensor::cat` readback, worker-side `softmax_in_place`
pub struct GpuEvalServer {
    tx: Option<mpsc::Sender<ServerMsg>>,
    metrics: Arc<SharedMetrics>,
    handle: Option<JoinHandle<()>>,
    unified_packed: bool,
    num_models: usize,
    backend_label: &'static str,
}

impl GpuEvalServer {
    pub fn spawn(fast_net: &FastNet) -> Self {
        Self::spawn_multi(&[fast_net])
    }

    /// Spawns a multi-model GPU inference server holding `fast_nets` (`1..=16` models, ~8 MB FP16
    /// each on Apple Silicon) behind one unified Metal command queue. Workers select models via
    /// `LocalBankEval::with_model(model_id)` so self-play league opponents and head-to-head round
    /// evaluation matches execute 100% on GPU with zero CPU `FastNet` bottlenecks!
    pub fn spawn_multi(fast_nets: &[&FastNet]) -> Self {
        assert!(!fast_nets.is_empty(), "GpuEvalServer requires at least one model");
        assert!(fast_nets.len() <= 16, "GpuEvalServer supports up to 16 concurrent models");
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if let Some(native) = Self::try_spawn_native_metal_fp16_multi(fast_nets) {
            return native;
        }
        assert_eq!(fast_nets.len(), 1, "multi-model GpuEvalServer ({} models) requires native Metal FP16 backend", fast_nets.len());
        Self::spawn_with_dtype(fast_nets[0], &LabyrinthNetConfig::new(), FloatDType::F32)
    }

    #[must_use]
    pub const fn backend_label(&self) -> &'static str {
        self.backend_label
    }

    #[must_use]
    pub const fn num_models(&self) -> usize {
        self.num_models
    }

    /// Native Apple Silicon Metal FP16 Packed-Token inference server (`objc2-metal`):
    /// - Zero Burn/wgpu overhead, ~100ms startup (vs ~43s Burn warmup)
    /// - Zero K-bucket padding or switching: all leaves pack tightly into `[T, 128]`
    /// - Double-buffered ping-pong `MTLStorageModeShared` slots overlapping CPU pack/reply with GPU execution!
    ///
    /// Returns `None` gracefully if no Metal device is available (e.g., headless VM).
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pub fn try_spawn_native_metal_fp16(fast_net: &FastNet) -> Option<Self> {
        Self::try_spawn_native_metal_fp16_multi(&[fast_net])
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pub fn try_spawn_native_metal_fp16_multi(fast_nets: &[&FastNet]) -> Option<Self> {
        let num_models = fast_nets.len();
        let fast_clones: Vec<FastNet> = fast_nets.iter().map(|n| (*n).clone()).collect();
        let (tx, rx) = mpsc::channel::<ServerMsg>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<bool>(1);
        let metrics = Arc::new(SharedMetrics::default());
        let metrics_srv = Arc::clone(&metrics);

        let handle = thread::Builder::new()
            .name("labyrinth-metal-fp16-eval".to_string())
            .spawn(move || {
                let mut engines = Vec::with_capacity(fast_clones.len());
                for fc in &fast_clones {
                    let Some(engine) = MetalFastNetEngine::try_new(fc) else {
                        let _ = ready_tx.send(false);
                        return;
                    };
                    engines.push(engine);
                }
                // One tiny warmup dispatch on engine 0 to prime Apple Silicon GPU clocks & queue
                let dummy_state = [0.0f32; STATE_DIM];
                let dummy_act = [[0.0f32; ACTION_DIM]; 4];
                let _ = engines[0].eval_batch(&[MetalLeafInput {
                    state: &dummy_state,
                    actions: &dummy_act,
                    player_count: 2,
                }]);
                let _ = ready_tx.send(true);
                native_metal_server_loop_multi(&rx, &engines, &metrics_srv);
            })
            .expect("spawn labyrinth-metal-fp16-eval thread");

        if !ready_rx.recv().unwrap_or(false) {
            let _ = handle.join();
            return None;
        }

        Some(Self {
            tx: Some(tx),
            metrics,
            handle: Some(handle),
            unified_packed: true,
            num_models,
            backend_label: "Native Metal FP16 Packed-Token",
        })
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pub fn spawn_native_metal_fp16(fast_net: &FastNet) -> Self {
        Self::try_spawn_native_metal_fp16(fast_net)
            .expect("no Apple Silicon Metal GPU device found")
    }

    pub fn spawn_f32(fast_net: &FastNet) -> Self {
        Self::spawn_with_dtype(fast_net, &LabyrinthNetConfig::new(), FloatDType::F32)
    }

    pub fn spawn_f16(fast_net: &FastNet) -> Self {
        Self::spawn_with_dtype(fast_net, &LabyrinthNetConfig::new(), FloatDType::F16)
    }

    pub fn spawn_with_config(fast_net: &FastNet, cfg: &LabyrinthNetConfig) -> Self {
        Self::spawn_with_dtype(fast_net, cfg, FloatDType::F32)
    }

    pub fn spawn_with_dtype(
        fast_net: &FastNet,
        cfg: &LabyrinthNetConfig,
        dtype: FloatDType,
    ) -> Self {
        let fast_clone = fast_net.clone();
        let cfg_clone = cfg.clone();
        let (tx, rx) = mpsc::channel::<ServerMsg>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<()>(1);
        let metrics = Arc::new(SharedMetrics::default());
        let metrics_srv = Arc::clone(&metrics);

        let handle = thread::Builder::new()
            .name("labyrinth-gpu-eval".to_string())
            .spawn(move || {
                let device = Device::default();
                let model = LabyrinthNet::new(&cfg_clone, &device)
                    .load_from_fast_net_dtype(&fast_clone, &device, dtype);
                let mut stagings = [StagingBuffers::new_for_kb(0), StagingBuffers::new_for_kb(1)];

                for kb in 0..NUM_K_BUCKETS {
                    let k_pad = GPU_K_BUCKETS[kb];
                    let b_list: &[usize] = if kb == 0 {
                        &GPU_B_BUCKETS_K4
                    } else {
                        &GPU_B_BUCKETS_K64
                    };
                    let staging = &mut stagings[kb];
                    for &b_pad in b_list {
                        let s_len = b_pad * STATE_DIM;
                        let a_len = b_pad * k_pad * ACTION_DIM;
                        let am_len = b_pad * k_pad;
                        let pm_len = b_pad * MAX_PLAYERS;
                        staging.states[..s_len].fill(0.0);
                        staging.actions[..a_len].fill(0.0);
                        staging.action_mask[..am_len].fill(0.0);
                        staging.player_mask[..pm_len].fill(0.0);
                        for i in 0..b_pad {
                            staging.action_mask[i * k_pad] = 1.0;
                            staging.player_mask[i * MAX_PLAYERS] = 1.0;
                        }
                        let mut s_t =
                            Tensor::<1>::from_floats(&staging.states[..s_len], &device)
                                .reshape([b_pad, STATE_DIM]);
                        let mut a_t =
                            Tensor::<1>::from_floats(&staging.actions[..a_len], &device)
                                .reshape([b_pad, k_pad, ACTION_DIM]);
                        let mut am_t =
                            Tensor::<1>::from_floats(&staging.action_mask[..am_len], &device)
                                .reshape([b_pad, k_pad]);
                        let mut pm_t =
                            Tensor::<1>::from_floats(&staging.player_mask[..pm_len], &device)
                                .reshape([b_pad, MAX_PLAYERS]);
                        if dtype != FloatDType::F32 {
                            s_t = s_t.cast(dtype);
                            a_t = a_t.cast(dtype);
                            am_t = am_t.cast(dtype);
                            pm_t = pm_t.cast(dtype);
                        }
                        let (v_t, l_t) = model.forward_values_and_logits(s_t, a_t, am_t, pm_t);
                        let combined = if dtype == FloatDType::F32 {
                            Tensor::cat(vec![v_t, l_t], 1)
                        } else {
                            Tensor::cat(vec![v_t, l_t], 1).cast(FloatDType::F32)
                        };
                        let _ = combined.into_data();
                    }
                }
                let _ = ready_tx.send(());

                sticky_server_loop(
                    &rx,
                    &model,
                    &fast_clone,
                    &device,
                    dtype,
                    &mut stagings,
                    &metrics_srv,
                );
            })
            .expect("spawn labyrinth-gpu-eval thread");

        ready_rx.recv().expect("gpu server warmup failed");

        Self {
            tx: Some(tx),
            metrics,
            handle: Some(handle),
            unified_packed: false,
            num_models: 1,
            backend_label: if dtype == FloatDType::F32 {
                "Burn Metal F32"
            } else {
                "Burn Metal F16"
            },
        }
    }

    pub fn stats(&self) -> GpuEvalStats {
        GpuEvalStats {
            total_leaves: self.metrics.total_leaves.load(Ordering::Relaxed),
            total_tokens: self.metrics.total_tokens.load(Ordering::Relaxed),
            total_dispatches: self.metrics.total_dispatches.load(Ordering::Relaxed),
            total_pack_us: self.metrics.total_pack_us.load(Ordering::Relaxed),
            total_stage_us: self.metrics.total_stage_us.load(Ordering::Relaxed),
            total_gpu_us: self.metrics.total_gpu_us.load(Ordering::Relaxed),
            total_wait_us: self.metrics.total_wait_us.load(Ordering::Relaxed),
            k_bucket_leaves: [
                self.metrics.k_bucket_leaves[0].load(Ordering::Relaxed),
                self.metrics.k_bucket_leaves[1].load(Ordering::Relaxed),
            ],
            k_bucket_dispatches: [
                self.metrics.k_bucket_dispatches[0].load(Ordering::Relaxed),
                self.metrics.k_bucket_dispatches[1].load(Ordering::Relaxed),
            ],
        }
    }

    pub fn reset_stats(&self) {
        self.metrics.total_leaves.store(0, Ordering::Relaxed);
        self.metrics.total_tokens.store(0, Ordering::Relaxed);
        self.metrics.total_dispatches.store(0, Ordering::Relaxed);
        self.metrics.total_pack_us.store(0, Ordering::Relaxed);
        self.metrics.total_stage_us.store(0, Ordering::Relaxed);
        self.metrics.total_gpu_us.store(0, Ordering::Relaxed);
        self.metrics.total_wait_us.store(0, Ordering::Relaxed);
        for i in 0..NUM_K_BUCKETS {
            self.metrics.k_bucket_leaves[i].store(0, Ordering::Relaxed);
            self.metrics.k_bucket_dispatches[i].store(0, Ordering::Relaxed);
        }
    }

    /// Direct synchronous batch evaluation (primarily for parity tests and micro-benchmarks).
    pub fn eval_batch_blocking(
        &self,
        states: &[[f32; STATE_DIM]],
        actions: &[&[[f32; ACTION_DIM]]],
        player_count: usize,
    ) -> Vec<EvalOutput> {
        assert_eq!(
            states.len(),
            actions.len(),
            "eval_batch_blocking states/actions length mismatch"
        );
        if states.is_empty() {
            return Vec::new();
        }
        let (reply_tx, reply_rx) = mpsc::channel();
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if self.unified_packed {
            let est_tokens: usize = actions.iter().map(|a| a.len()).sum();
            let mut slab = PackedF16Slab::with_capacity(states.len(), est_tokens);
            for (s, a) in states.iter().zip(actions.iter()) {
                slab.push_leaf(s, a, player_count);
            }
            self.tx
                .as_ref()
                .expect("server alive")
                .send(ServerMsg::SubmitPackedF16(WorkerPackedF16Submission {
                    tag: 0,
                    model_id: 0,
                    slab,
                    reply_tx,
                }))
                .expect("send packed f16 to gpu server");
            let reply = reply_rx.recv().expect("gpu server reply");
            return reply.payload.into_eval_outputs();
        }
        let items: Vec<LeafItem> = states
            .iter()
            .zip(actions.iter())
            .map(|(s, a)| LeafItem {
                state: *s,
                actions: a.to_vec(),
                player_count,
            })
            .collect();
        self.tx
            .as_ref()
            .expect("server alive")
            .send(ServerMsg::Submit(WorkerSubmission {
                tag: 0,
                model_id: 0,
                items,
                reply_tx,
            }))
            .expect("send to gpu server");
        let reply = reply_rx.recv().expect("gpu server reply");
        reply.payload.into_eval_outputs()
    }

    /// Spawns a persistent worker pool of `num_workers` OS threads, each multiplexing
    /// `fibers_per_worker` cooperative game fibers against this `GpuEvalServer`.
    /// Submitting overlapping batches via `GpuStreamingPool::submit_batch` keeps the GPU
    /// continuously saturated across batch boundaries with zero tail-drain stalls!
    pub fn spawn_streaming_pool<J, Out, F, Fut>(
        &self,
        num_workers: usize,
        fibers_per_worker: usize,
        make_fiber: F,
    ) -> GpuStreamingPool<J, Out>
    where
        J: Send + 'static,
        Out: Send + 'static,
        F: Fn(J, LocalBankEval) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Out> + 'static,
    {
        let workers = num_workers.max(1);
        let fpw = fibers_per_worker.max(1);
        let server_tx = self.tx.as_ref().expect("gpu server active").clone();
        let metrics = Arc::clone(&self.metrics);
        let shared = Arc::new(StreamingQueue::<J, Out> {
            queue: Mutex::new(VecDeque::new()),
            cv: Condvar::new(),
            shutdown: AtomicBool::new(false),
        });
        let make_arc = Arc::new(make_fiber);
        let mut handles = Vec::with_capacity(workers);

        let unified_packed = self.unified_packed;
        let num_models = self.num_models;
        for wi in 0..workers {
            let tx = server_tx.clone();
            let q = Arc::clone(&shared);
            let m = Arc::clone(&metrics);
            let mf = Arc::clone(&make_arc);
            let h = thread::Builder::new()
                .name(format!("labyrinth-gpu-worker-{wi}"))
                .spawn(move || {
                    run_streaming_worker_loop(
                        &q,
                        workers,
                        fpw,
                        unified_packed,
                        num_models,
                        &tx,
                        &m,
                        mf.as_ref(),
                    );
                })
                .expect("spawn streaming gpu worker");
            handles.push(h);
        }

        GpuStreamingPool {
            shared,
            handles,
        }
    }

    /// Runs `jobs` concurrently across `num_workers` pinned CPU threads, each driving a decoupled
    /// event-driven pool of `2 * fibers_per_bank` cooperative game fibers!
    pub fn run_jobs_batched<J, Out, F, Fut>(
        &self,
        jobs: &[J],
        num_workers: usize,
        fibers_per_bank: usize,
        make_fiber: F,
    ) -> Vec<Out>
    where
        J: Sync,
        Out: Send,
        F: Fn(&J, LocalBankEval) -> Fut + Sync,
        Fut: Future<Output = Out>,
    {
        let total = jobs.len();
        if total == 0 {
            return Vec::new();
        }
        let workers = num_workers.max(1).min(total);
        let fibers_per_worker = (2 * fibers_per_bank)
            .min(total.div_ceil(workers))
            .max(1);
        let next_idx = AtomicUsize::new(0);
        let out_slots: Vec<std::sync::Mutex<Option<Out>>> =
            (0..total).map(|_| std::sync::Mutex::new(None)).collect();
        let server_tx = self.tx.as_ref().expect("gpu server active");
        let active_fibers = Arc::clone(&self.metrics);

        let unified_packed = self.unified_packed;
        let num_models = self.num_models;
        thread::scope(|scope| {
            for _ in 0..workers {
                let tx = server_tx.clone();
                let next_ref = &next_idx;
                let out_ref = &out_slots;
                let make_ref = &make_fiber;
                let metrics_ref = Arc::clone(&active_fibers);
                scope.spawn(move || {
                    run_worker_event_driven(
                        jobs,
                        next_ref,
                        out_ref,
                        fibers_per_worker,
                        unified_packed,
                        num_models,
                        &tx,
                        &metrics_ref,
                        make_ref,
                    );
                });
            }
        });

        out_slots
            .into_iter()
            .map(|m| {
                m.into_inner()
                    .expect("gpu job slot mutex not poisoned")
                    .expect("all jobs completed")
            })
            .collect()
    }
}

impl Drop for GpuEvalServer {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(ServerMsg::Shutdown);
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn enqueue_submission_multi(
    sub: WorkerSubmission,
    subs: &mut Vec<Option<ActiveSubmission>>,
    free_ids: &mut Vec<usize>,
    queues: &mut [VecDeque<QueuedLeaf>; NUM_K_BUCKETS],
) {
    let count = sub.items.len();
    if count == 0 {
        let _ = sub.reply_tx.send(WorkerReply {
            tag: sub.tag,
            payload: ReplyPayload::Vec(Vec::new()),
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            recycled_slab: None,
        });
        return;
    }
    let active = ActiveSubmission {
        tag: sub.tag,
        remaining: count,
        results: (0..count).map(|_| None).collect(),
        reply_tx: Some(sub.reply_tx),
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        recycled_slab: None,
    };
    let sub_id = if let Some(id) = free_ids.pop() {
        subs[id] = Some(active);
        id
    } else {
        let id = subs.len();
        subs.push(Some(active));
        id
    };
    for (local_idx, item) in sub.items.into_iter().enumerate() {
        let kb = k_bucket_index(item.actions.len());
        queues[kb].push_back(QueuedLeaf {
            sub_id,
            local_idx,
            item,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch_single_bucket(
    kb: usize,
    queue: &mut VecDeque<QueuedLeaf>,
    subs: &mut [Option<ActiveSubmission>],
    free_ids: &mut Vec<usize>,
    model: &LabyrinthNet,
    device: &Device,
    dtype: FloatDType,
    staging: &mut StagingBuffers,
    metrics: &SharedMetrics,
) {
    let actual_b = queue.len().min(GPU_MAX_BATCH_BY_KB[kb]);
    if actual_b == 0 {
        return;
    }
    let t_pack = Instant::now();
    let b_pad = pad_batch_size_for_kb(kb, actual_b);
    let k_pad = GPU_K_BUCKETS[kb];

    let s_len = b_pad * STATE_DIM;
    let a_len = b_pad * k_pad * ACTION_DIM;
    let am_len = b_pad * k_pad;
    let pm_len = b_pad * MAX_PLAYERS;

    staging.states[..s_len].fill(0.0);
    staging.action_mask[..am_len].fill(0.0);
    staging.player_mask[..pm_len].fill(0.0);

    let mut batch: Vec<QueuedLeaf> = Vec::with_capacity(actual_b);
    for i in 0..actual_b {
        let Some(ql) = queue.pop_front() else {
            break;
        };
        let s_off = i * STATE_DIM;
        staging.states[s_off..s_off + STATE_DIM].copy_from_slice(&ql.item.state);

        let k = ql.item.actions.len();
        assert!(
            k <= k_pad,
            "GpuEvalServer action count {k} exceeds max k_pad {k_pad}"
        );
        let a_row_off = i * k_pad * ACTION_DIM;
        let am_row_off = i * k_pad;
        if k == 0 {
            staging.action_mask[am_row_off] = 1.0;
        } else {
            for (j, act) in ql.item.actions.iter().enumerate() {
                let off = a_row_off + j * ACTION_DIM;
                staging.actions[off..off + ACTION_DIM].copy_from_slice(act);
                staging.action_mask[am_row_off + j] = 1.0;
            }
        }

        let pm_off = i * MAX_PLAYERS;
        let pc = ql.item.player_count.clamp(1, MAX_PLAYERS);
        for p in 0..pc {
            staging.player_mask[pm_off + p] = 1.0;
        }
        batch.push(ql);
    }

    for i in actual_b..b_pad {
        staging.action_mask[i * k_pad] = 1.0;
        staging.player_mask[i * MAX_PLAYERS] = 1.0;
    }
    let pack_us = t_pack.elapsed().as_micros() as u64;
    metrics.total_pack_us.fetch_add(pack_us, Ordering::Relaxed);

    let t_enq = Instant::now();
    let mut s_t = Tensor::<1>::from_floats(&staging.states[..s_len], device)
        .reshape([b_pad, STATE_DIM]);
    let mut a_t = Tensor::<1>::from_floats(&staging.actions[..a_len], device)
        .reshape([b_pad, k_pad, ACTION_DIM]);
    let mut am_t = Tensor::<1>::from_floats(&staging.action_mask[..am_len], device)
        .reshape([b_pad, k_pad]);
    let mut pm_t = Tensor::<1>::from_floats(&staging.player_mask[..pm_len], device)
        .reshape([b_pad, MAX_PLAYERS]);
    if dtype != FloatDType::F32 {
        s_t = s_t.cast(dtype);
        a_t = a_t.cast(dtype);
        am_t = am_t.cast(dtype);
        pm_t = pm_t.cast(dtype);
    }

    let (v_t, l_t) = model.forward_values_and_logits(s_t, a_t, am_t, pm_t);
    let combined_t = if dtype == FloatDType::F32 {
        Tensor::cat(vec![v_t, l_t], 1)
    } else {
        Tensor::cat(vec![v_t, l_t], 1).cast(FloatDType::F32)
    };
    let stage_us = t_enq.elapsed().as_micros() as u64;
    metrics.total_stage_us.fetch_add(stage_us, Ordering::Relaxed);

    finish_in_flight(
        PendingGpuBatch {
            kb,
            k_pad,
            actual_b,
            combined_t,
            batch,
        },
        subs,
        free_ids,
        metrics,
    );
}

fn dispatch_cpu_stragglers(
    kb: usize,
    queue: &mut VecDeque<QueuedLeaf>,
    subs: &mut [Option<ActiveSubmission>],
    free_ids: &mut Vec<usize>,
    fast_net: &FastNet,
    metrics: &SharedMetrics,
) {
    let actual_b = queue.len().min(CPU_STRAGGLER_MAX_B);
    if actual_b == 0 {
        return;
    }
    let t0 = Instant::now();
    let mut batch: Vec<QueuedLeaf> = Vec::with_capacity(actual_b);
    for _ in 0..actual_b {
        if let Some(ql) = queue.pop_front() {
            batch.push(ql);
        }
    }
    metrics
        .total_leaves
        .fetch_add(batch.len() as u64, Ordering::Relaxed);
    metrics.total_dispatches.fetch_add(1, Ordering::Relaxed);
    metrics.k_bucket_leaves[kb].fetch_add(batch.len() as u64, Ordering::Relaxed);
    metrics.k_bucket_dispatches[kb].fetch_add(1, Ordering::Relaxed);

    for ql in batch {
        let (ego_v, raw_logits, _) = fast_net.evaluate_with_logits(
            &ql.item.state,
            &ql.item.actions,
            ql.item.player_count.clamp(1, MAX_PLAYERS),
        );
        let slot = subs[ql.sub_id].as_mut().expect("active submission");
        slot.results[ql.local_idx] = Some((ego_v, raw_logits));
        slot.remaining -= 1;
        if slot.remaining == 0 {
            let done = subs[ql.sub_id].take().expect("active submission");
            free_ids.push(ql.sub_id);
            let outputs: Vec<RawEvalOutput> = done
                .results
                .into_iter()
                .map(|r| r.expect("filled result"))
                .collect();
            if let Some(reply_tx) = done.reply_tx {
                let _ = reply_tx.send(WorkerReply {
                    tag: done.tag,
                    payload: ReplyPayload::Vec(outputs),
                    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                    recycled_slab: done.recycled_slab,
                });
            }
        }
    }
    metrics
        .total_gpu_us
        .fetch_add(t0.elapsed().as_micros() as u64, Ordering::Relaxed);
}

fn sticky_server_loop(
    rx: &mpsc::Receiver<ServerMsg>,
    model: &LabyrinthNet,
    fast_net: &FastNet,
    device: &Device,
    dtype: FloatDType,
    stagings: &mut [StagingBuffers; NUM_K_BUCKETS],
    metrics: &SharedMetrics,
) {
    let _alive_guard = ServerAliveGuard(metrics);
    let mut queues: [VecDeque<QueuedLeaf>; NUM_K_BUCKETS] = [
        VecDeque::with_capacity(4096),
        VecDeque::with_capacity(2048),
    ];
    let mut subs: Vec<Option<ActiveSubmission>> = Vec::with_capacity(512);
    let mut free_ids: Vec<usize> = Vec::with_capacity(512);
    let mut shutting_down = false;
    let mut active_kb: usize = 0;
    let mut streak: u8 = 0;

    let any_ready_immediate = |qs: &[VecDeque<QueuedLeaf>; NUM_K_BUCKETS]| -> bool {
        if qs[0].len() >= GPU_DISPATCH_IMMEDIATE_BY_KB[0]
            || qs[1].len() >= GPU_DISPATCH_IMMEDIATE_BY_KB[1]
        {
            return true;
        }
        // Dynamic coalesce threshold gated on live active fibers: never sleep 800us waiting
        // for leaves from fibers that have already finished!
        let live = metrics.active_fibers.load(Ordering::Relaxed);
        if live > 0 {
            let total_q = qs[0].len() + qs[1].len();
            if total_q >= (live.saturating_mul(3) / 4).max(1) {
                return true;
            }
        }
        false
    };

    loop {
        while let Ok(msg) = rx.try_recv() {
            match msg {
                ServerMsg::Submit(sub) => {
                    enqueue_submission_multi(sub, &mut subs, &mut free_ids, &mut queues);
                }
                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                ServerMsg::SubmitPackedF16(_) => {
                    unreachable!("PackedF16 submission sent to Burn server loop");
                }
                ServerMsg::Shutdown => {
                    shutting_down = true;
                }
            }
        }

        if queues[0].is_empty() && queues[1].is_empty() {
            if shutting_down {
                break;
            }
            let tw = Instant::now();
            match rx.recv() {
                Ok(ServerMsg::Submit(sub)) => {
                    metrics
                        .total_wait_us
                        .fetch_add(tw.elapsed().as_micros() as u64, Ordering::Relaxed);
                    enqueue_submission_multi(sub, &mut subs, &mut free_ids, &mut queues);
                }
                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                Ok(ServerMsg::SubmitPackedF16(_)) => {
                    unreachable!("PackedF16 submission sent to Burn server loop");
                }
                Ok(ServerMsg::Shutdown) => {
                    shutting_down = true;
                }
                Err(_) => break,
            }
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    ServerMsg::Submit(sub) => {
                        enqueue_submission_multi(sub, &mut subs, &mut free_ids, &mut queues);
                    }
                    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                    ServerMsg::SubmitPackedF16(_) => {
                        unreachable!("PackedF16 submission sent to Burn server loop");
                    }
                    ServerMsg::Shutdown => shutting_down = true,
                }
            }
            if shutting_down && queues[0].is_empty() && queues[1].is_empty() {
                break;
            }
        }

        if !any_ready_immediate(&queues) && !shutting_down {
            let tw = Instant::now();
            let deadline = tw + Duration::from_micros(GPU_COALESCE_US);
            while !any_ready_immediate(&queues) {
                let rem = deadline.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    break;
                }
                match rx.recv_timeout(rem) {
                    Ok(ServerMsg::Submit(sub)) => {
                        enqueue_submission_multi(sub, &mut subs, &mut free_ids, &mut queues);
                        while let Ok(msg) = rx.try_recv() {
                            match msg {
                                ServerMsg::Submit(s2) => {
                                    enqueue_submission_multi(
                                        s2,
                                        &mut subs,
                                        &mut free_ids,
                                        &mut queues,
                                    );
                                }
                                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                                ServerMsg::SubmitPackedF16(_) => {
                                    unreachable!("PackedF16 submission sent to Burn server loop");
                                }
                                ServerMsg::Shutdown => shutting_down = true,
                            }
                        }
                    }
                    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                    Ok(ServerMsg::SubmitPackedF16(_)) => {
                        unreachable!("PackedF16 submission sent to Burn server loop");
                    }
                    Ok(ServerMsg::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                        shutting_down = true;
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                }
            }
            metrics
                .total_wait_us
                .fetch_add(tw.elapsed().as_micros() as u64, Ordering::Relaxed);
        }

        // Sticky K-bucket selection: keep draining `active_kb` up to MAX_STICKY_STREAK times
        // while it has a strong batch (scaled to live fibers) to avoid Fusion's 1.6ms K-switch tax!
        let other_kb = 1 - active_kb;
        let live_fibers = metrics.active_fibers.load(Ordering::Relaxed);
        let base_sticky_min = if active_kb == 0 { 512 } else { 256 };
        let sticky_min = if live_fibers > 0 {
            base_sticky_min.min((live_fibers / 2).max(16))
        } else {
            base_sticky_min
        };
        let chosen_kb = if !queues[active_kb].is_empty()
            && (queues[other_kb].is_empty()
                || (streak < MAX_STICKY_STREAK && queues[active_kb].len() >= sticky_min))
        {
            active_kb
        } else if !queues[other_kb].is_empty() {
            other_kb
        } else {
            active_kb
        };

        if !queues[chosen_kb].is_empty() {
            if dtype == FloatDType::F32
                && live_fibers > 0
                && live_fibers <= CPU_STRAGGLER_MAX_FIBERS
                && queues[chosen_kb].len() <= CPU_STRAGGLER_MAX_B
            {
                dispatch_cpu_stragglers(
                    chosen_kb,
                    &mut queues[chosen_kb],
                    &mut subs,
                    &mut free_ids,
                    fast_net,
                    metrics,
                );
            } else {
                dispatch_single_bucket(
                    chosen_kb,
                    &mut queues[chosen_kb],
                    &mut subs,
                    &mut free_ids,
                    model,
                    device,
                    dtype,
                    &mut stagings[chosen_kb],
                    metrics,
                );
                if chosen_kb == active_kb {
                    streak = streak.saturating_add(1);
                } else {
                    active_kb = chosen_kb;
                    streak = 1;
                }
            }
        }
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const METAL_DISPATCH_MAX_B: usize = 2048;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const METAL_DISPATCH_MAX_T: usize = 65_536;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const METAL_IMMEDIATE_B: usize = 1024;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const METAL_OVERLAP_MIN_B: usize = 768;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const METAL_COALESCE_US: u64 = 650;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
struct QueuedF16Slab {
    sub_id: usize,
    cursor: usize,
    slab: Rc<PackedF16Slab>,
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
struct DispatchedSlabSlice {
    sub_id: usize,
    start: usize,
    end: usize,
    slab: Rc<PackedF16Slab>,
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
struct SlabRoute {
    sub_id: usize,
    start: usize,
    count: usize,
}

/// Invariant-preserving queue of worker-packed FP16 slabs: tracks `total_leaves` atomically with
/// every push/pop so callers can never confuse slab count with leaf count.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
struct F16SlabQueue {
    slabs: VecDeque<QueuedF16Slab>,
    total_leaves: usize,
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
impl F16SlabQueue {
    fn with_capacity(cap: usize) -> Self {
        Self {
            slabs: VecDeque::with_capacity(cap),
            total_leaves: 0,
        }
    }

    #[inline]
    fn total_leaves(&self) -> usize {
        self.total_leaves
    }

    #[inline]
    fn is_empty(&self) -> bool {
        self.total_leaves == 0
    }

    fn push(&mut self, sub_id: usize, slab: PackedF16Slab) {
        let len = slab.len();
        if len == 0 {
            return;
        }
        self.total_leaves += len;
        self.slabs.push_back(QueuedF16Slab {
            sub_id,
            cursor: 0,
            slab: Rc::new(slab),
        });
    }

    fn pop_batch(&mut self) -> Vec<DispatchedSlabSlice> {
        let max_b = METAL_DISPATCH_MAX_B.min(METAL_MAX_B);
        let max_t = METAL_DISPATCH_MAX_T.min(METAL_MAX_T);
        let mut out = Vec::with_capacity(16);
        let mut b_acc = 0usize;
        let mut t_acc = 0usize;

        while b_acc < max_b {
            let Some(front) = self.slabs.front_mut() else {
                break;
            };
            let slab_len = front.slab.len();
            let start = front.cursor;
            let b_rem = max_b - b_acc;
            let mut take = 0usize;
            let mut t_take = 0usize;
            while take < b_rem && start + take < slab_len {
                let k = usize::from(front.slab.tok_lens[start + take]);
                if (b_acc > 0 || take > 0) && t_acc + t_take + k > max_t {
                    break;
                }
                t_take += k;
                take += 1;
            }
            if take == 0 {
                break;
            }
            let end = start + take;
            self.total_leaves -= take;
            b_acc += take;
            t_acc += t_take;
            if end == slab_len {
                let full = self.slabs.pop_front().expect("front slab present");
                out.push(DispatchedSlabSlice {
                    sub_id: full.sub_id,
                    start,
                    end,
                    slab: full.slab,
                });
            } else {
                let sub_id = front.sub_id;
                let slab = Rc::clone(&front.slab);
                front.cursor = end;
                out.push(DispatchedSlabSlice {
                    sub_id,
                    start,
                    end,
                    slab,
                });
                break;
            }
        }
        out
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
struct PendingMetalBatch {
    model_id: usize,
    slot_idx: usize,
    b_len: usize,
    inflight: MetalInFlight,
    routes: Vec<SlabRoute>,
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn enqueue_packed_f16_submission(
    mut sub: WorkerPackedF16Submission,
    subs: &mut Vec<Option<ActiveSubmission>>,
    free_ids: &mut Vec<usize>,
    queues: &mut [F16SlabQueue],
) {
    let count = sub.slab.len();
    if count == 0 {
        sub.slab.clear();
        let _ = sub.reply_tx.send(WorkerReply {
            tag: sub.tag,
            payload: ReplyPayload::Vec(Vec::new()),
            recycled_slab: Some(sub.slab),
        });
        return;
    }
    let active = ActiveSubmission {
        tag: sub.tag,
        remaining: count,
        results: (0..count).map(|_| None).collect(),
        reply_tx: Some(sub.reply_tx),
        recycled_slab: None,
    };
    let sub_id = if let Some(id) = free_ids.pop() {
        subs[id] = Some(active);
        id
    } else {
        let id = subs.len();
        subs.push(Some(active));
        id
    };
    let m_idx = usize::from(sub.model_id).min(queues.len() - 1);
    queues[m_idx].push(sub_id, sub.slab);
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn enqueue_f32_fallback_into_f16_queue(
    sub: WorkerSubmission,
    subs: &mut Vec<Option<ActiveSubmission>>,
    free_ids: &mut Vec<usize>,
    queues: &mut [F16SlabQueue],
) {
    let est_tokens: usize = sub.items.iter().map(|it| it.actions.len()).sum();
    let mut slab = PackedF16Slab::with_capacity(sub.items.len(), est_tokens);
    for it in &sub.items {
        slab.push_leaf(&it.state, &it.actions, it.player_count);
    }
    enqueue_packed_f16_submission(
        WorkerPackedF16Submission {
            tag: sub.tag,
            model_id: sub.model_id,
            slab,
            reply_tx: sub.reply_tx,
        },
        subs,
        free_ids,
        queues,
    );
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn submit_metal_batch(
    engine: &MetalFastNetEngine,
    model_id: usize,
    slot_idx: usize,
    batch: Vec<DispatchedSlabSlice>,
    subs: &mut [Option<ActiveSubmission>],
    metrics: &SharedMetrics,
) -> PendingMetalBatch {
    let t_pack = Instant::now();
    let slices: Vec<MetalF16SlabSlice<'_>> = batch
        .iter()
        .map(|s| s.slab.slice(s.start, s.end))
        .collect();
    let inflight = engine.submit_slot_f16_slabs(slot_idx, &slices);
    let mut b_len = 0usize;
    let routes: Vec<SlabRoute> = batch
        .iter()
        .map(|s| {
            let count = s.end - s.start;
            b_len += count;
            SlabRoute {
                sub_id: s.sub_id,
                start: s.start,
                count,
            }
        })
        .collect();
    drop(slices);
    // Recycle completed slabs back to their originating worker via ActiveSubmission -> WorkerReply
    // so steady-state execution does ZERO cross-thread `LARGE` free()/madvise() on the Metal thread!
    for s in batch {
        if s.end == s.slab.len()
            && let Ok(mut slab) = Rc::try_unwrap(s.slab)
            && let Some(active) = subs[s.sub_id].as_mut()
        {
            slab.clear();
            active.recycled_slab = Some(slab);
        }
    }
    metrics
        .total_pack_us
        .fetch_add(t_pack.elapsed().as_micros() as u64, Ordering::Relaxed);
    PendingMetalBatch {
        model_id,
        slot_idx,
        b_len,
        inflight,
        routes,
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn finish_metal_batch(
    engine: &MetalFastNetEngine,
    pending: PendingMetalBatch,
    subs: &mut [Option<ActiveSubmission>],
    free_ids: &mut Vec<usize>,
    metrics: &SharedMetrics,
) {
    // Measure pure blocking GPU wait + direct unified-memory route slicing (zero intermediate Vec copy!)
    let t_wait = Instant::now();
    let b_len = pending.b_len as u64;
    let routes = pending.routes;
    let (gpu_us, total_tokens, kb_counts) =
        engine.finish_slot_with_slices(pending.inflight, |v_slice, l_slice, tok_lens| {
            let gpu_us = t_wait.elapsed().as_micros() as u64;
            let mut kb_counts = [0u64; NUM_K_BUCKETS];
            let mut b_off = 0usize;
            let mut t_off = 0usize;
            for route in routes {
                let route_b_end = b_off + route.count;
                let mut route_tokens = 0usize;
                for &k in &tok_lens[b_off..route_b_end] {
                    kb_counts[k_bucket_index(k)] += 1;
                    route_tokens += k;
                }
                let route_t_end = t_off + route_tokens;

                let is_whole_submission = {
                    let slot = subs[route.sub_id].as_ref().expect("active submission");
                    route.start == 0
                        && route.count == slot.remaining
                        && slot.results.len() == route.count
                };

                if is_whole_submission {
                    let done = subs[route.sub_id].take().expect("active submission");
                    free_ids.push(route.sub_id);
                    if let Some(reply_tx) = done.reply_tx {
                        let mut v_probs = Vec::with_capacity(route.count);
                        for bi in b_off..route_b_end {
                            let mut vp = [0.0f32; MAX_PLAYERS];
                            vp.copy_from_slice(
                                &v_slice[bi * MAX_PLAYERS..(bi + 1) * MAX_PLAYERS],
                            );
                            v_probs.push(vp);
                        }
                        let sub_tok_lens: Vec<u16> = tok_lens[b_off..route_b_end]
                            .iter()
                            .map(|&k| k as u16)
                            .collect();
                        let sub_flat = MetalFlatOutputs {
                            v_probs,
                            logits_flat: l_slice[t_off..route_t_end].to_vec(),
                            tok_lens: sub_tok_lens,
                        };
                        let _ = reply_tx.send(WorkerReply {
                            tag: done.tag,
                            payload: ReplyPayload::Flat(sub_flat),
                            recycled_slab: done.recycled_slab,
                        });
                    }
                } else {
                    let slot = subs[route.sub_id].as_mut().expect("active submission");
                    let mut cur_t = t_off;
                    for (local_i, cell) in slot.results[route.start..route.start + route.count]
                        .iter_mut()
                        .enumerate()
                    {
                        let bi = b_off + local_i;
                        let k = tok_lens[bi];
                        let mut vp = [0.0f32; MAX_PLAYERS];
                        vp.copy_from_slice(&v_slice[bi * MAX_PLAYERS..(bi + 1) * MAX_PLAYERS]);
                        let logits = if k > 0 {
                            let v = l_slice[cur_t..cur_t + k].to_vec();
                            cur_t += k;
                            v
                        } else {
                            Vec::new()
                        };
                        *cell = Some((vp, logits));
                    }
                    debug_assert_eq!(cur_t, route_t_end);
                    slot.remaining -= route.count;
                    if slot.remaining == 0 {
                        let done = subs[route.sub_id].take().expect("active submission");
                        free_ids.push(route.sub_id);
                        let done_outputs: Vec<RawEvalOutput> = done
                            .results
                            .into_iter()
                            .map(|r| r.expect("filled result"))
                            .collect();
                        if let Some(reply_tx) = done.reply_tx {
                            let _ = reply_tx.send(WorkerReply {
                                tag: done.tag,
                                payload: ReplyPayload::Vec(done_outputs),
                                recycled_slab: done.recycled_slab,
                            });
                        }
                    }
                }
                b_off = route_b_end;
                t_off = route_t_end;
            }
            debug_assert_eq!(b_off, tok_lens.len());
            debug_assert_eq!(t_off, l_slice.len());
            (gpu_us, l_slice.len() as u64, kb_counts)
        });
    metrics.total_leaves.fetch_add(b_len, Ordering::Relaxed);
    metrics.total_tokens.fetch_add(total_tokens, Ordering::Relaxed);
    metrics.total_dispatches.fetch_add(1, Ordering::Relaxed);
    metrics.total_gpu_us.fetch_add(gpu_us, Ordering::Relaxed);
    metrics.k_bucket_dispatches[0].fetch_add(1, Ordering::Relaxed);
    metrics.k_bucket_leaves[0].fetch_add(kb_counts[0], Ordering::Relaxed);
    metrics.k_bucket_leaves[1].fetch_add(kb_counts[1], Ordering::Relaxed);
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn native_metal_server_loop_multi(
    rx: &mpsc::Receiver<ServerMsg>,
    engines: &[MetalFastNetEngine],
    metrics: &SharedMetrics,
) {
    let _alive_guard = ServerAliveGuard(metrics);
    let n_models = engines.len();
    let mut queues: Vec<F16SlabQueue> = (0..n_models)
        .map(|_| F16SlabQueue::with_capacity(256))
        .collect();
    let mut next_slot_by_model: Vec<usize> = vec![0; n_models];
    let mut subs: Vec<Option<ActiveSubmission>> = Vec::with_capacity(512);
    let mut free_ids: Vec<usize> = Vec::with_capacity(512);
    let mut shutting_down = false;
    let mut in_flight: Option<PendingMetalBatch> = None;

    let total_queued = |qs: &[F16SlabQueue]| -> usize {
        qs.iter().map(F16SlabQueue::total_leaves).sum()
    };
    let best_model_queue = |qs: &[F16SlabQueue]| -> Option<usize> {
        qs.iter()
            .enumerate()
            .filter(|(_, q)| !q.is_empty())
            .max_by_key(|(_, q)| q.total_leaves())
            .map(|(i, _)| i)
    };
    let ready_immediate = |qs: &[F16SlabQueue]| -> bool {
        let max_q = qs.iter().map(F16SlabQueue::total_leaves).max().unwrap_or(0);
        if max_q >= METAL_IMMEDIATE_B {
            return true;
        }
        let live = metrics.active_fibers.load(Ordering::Relaxed);
        if live == 0 {
            return false;
        }
        let q_leaves = total_queued(qs);
        max_q >= (live.saturating_mul(3) / 4).max(1) || q_leaves >= live
    };

    let handle_msg = |msg: ServerMsg,
                      subs: &mut Vec<Option<ActiveSubmission>>,
                      free_ids: &mut Vec<usize>,
                      queues: &mut [F16SlabQueue],
                      shutting_down: &mut bool| {
        match msg {
            ServerMsg::SubmitPackedF16(sub) => {
                enqueue_packed_f16_submission(sub, subs, free_ids, queues);
            }
            ServerMsg::Submit(sub) => {
                enqueue_f32_fallback_into_f16_queue(sub, subs, free_ids, queues);
            }
            ServerMsg::Shutdown => {
                *shutting_down = true;
            }
        }
    };

    loop {
        while let Ok(msg) = rx.try_recv() {
            handle_msg(msg, &mut subs, &mut free_ids, &mut queues, &mut shutting_down);
        }

        if total_queued(&queues) == 0 {
            if let Some(prev) = in_flight.take() {
                finish_metal_batch(
                    &engines[prev.model_id],
                    prev,
                    &mut subs,
                    &mut free_ids,
                    metrics,
                );
                continue;
            }
            if shutting_down {
                break;
            }
            let tw = Instant::now();
            match rx.recv() {
                Ok(msg) => {
                    metrics
                        .total_wait_us
                        .fetch_add(tw.elapsed().as_micros() as u64, Ordering::Relaxed);
                    handle_msg(msg, &mut subs, &mut free_ids, &mut queues, &mut shutting_down);
                }
                Err(_) => break,
            }
            while let Ok(msg) = rx.try_recv() {
                handle_msg(msg, &mut subs, &mut free_ids, &mut queues, &mut shutting_down);
            }
            if shutting_down && total_queued(&queues) == 0 {
                break;
            }
        }

        if let Some(prev) = in_flight.take() {
            let live = metrics.active_fibers.load(Ordering::Relaxed);
            let overlap_thresh = if live > 0 {
                METAL_OVERLAP_MIN_B.min((live / 3).max(1))
            } else {
                METAL_OVERLAP_MIN_B
            };
            if let Some(next_m) = best_model_queue(&queues)
                && (queues[next_m].total_leaves() >= overlap_thresh || shutting_down)
            {
                let next_slot = if next_m == prev.model_id {
                    1 - prev.slot_idx
                } else {
                    next_slot_by_model[next_m]
                };
                next_slot_by_model[next_m] = 1 - next_slot;
                let batch = queues[next_m].pop_batch();
                let next_pending = submit_metal_batch(
                    &engines[next_m],
                    next_m,
                    next_slot,
                    batch,
                    &mut subs,
                    metrics,
                );
                finish_metal_batch(
                    &engines[prev.model_id],
                    prev,
                    &mut subs,
                    &mut free_ids,
                    metrics,
                );
                in_flight = Some(next_pending);
            } else {
                finish_metal_batch(
                    &engines[prev.model_id],
                    prev,
                    &mut subs,
                    &mut free_ids,
                    metrics,
                );
            }
            continue;
        }

        if !ready_immediate(&queues) && !shutting_down {
            let tw = Instant::now();
            let deadline = tw + Duration::from_micros(METAL_COALESCE_US);
            while !ready_immediate(&queues) {
                let rem = deadline.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    break;
                }
                match rx.recv_timeout(rem) {
                    Ok(msg) => {
                        handle_msg(msg, &mut subs, &mut free_ids, &mut queues, &mut shutting_down);
                        while let Ok(m2) = rx.try_recv() {
                            handle_msg(
                                m2,
                                &mut subs,
                                &mut free_ids,
                                &mut queues,
                                &mut shutting_down,
                            );
                        }
                        if shutting_down {
                            break;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        shutting_down = true;
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                }
            }
            metrics
                .total_wait_us
                .fetch_add(tw.elapsed().as_micros() as u64, Ordering::Relaxed);
        }

        if let Some(m_idx) = best_model_queue(&queues) {
            let slot = next_slot_by_model[m_idx];
            next_slot_by_model[m_idx] = 1 - slot;
            let batch = queues[m_idx].pop_batch();
            in_flight = Some(submit_metal_batch(
                &engines[m_idx],
                m_idx,
                slot,
                batch,
                &mut subs,
                metrics,
            ));
        }
    }

    if let Some(prev) = in_flight.take() {
        finish_metal_batch(
            &engines[prev.model_id],
            prev,
            &mut subs,
            &mut free_ids,
            metrics,
        );
    }
}

fn finish_in_flight(
    pending: PendingGpuBatch,
    subs: &mut [Option<ActiveSubmission>],
    free_ids: &mut Vec<usize>,
    metrics: &SharedMetrics,
) {
    let t_sync = Instant::now();
    let flat = pending
        .combined_t
        .into_data()
        .try_to_vec::<f32>()
        .expect("gpu combined f32");
    let gpu_us = t_sync.elapsed().as_micros() as u64;
    let stride = MAX_PLAYERS + pending.k_pad;

    metrics
        .total_leaves
        .fetch_add(pending.actual_b as u64, Ordering::Relaxed);
    metrics.total_dispatches.fetch_add(1, Ordering::Relaxed);
    metrics.total_gpu_us.fetch_add(gpu_us, Ordering::Relaxed);
    metrics.k_bucket_leaves[pending.kb].fetch_add(pending.actual_b as u64, Ordering::Relaxed);
    metrics.k_bucket_dispatches[pending.kb].fetch_add(1, Ordering::Relaxed);

    for (i, ql) in pending.batch.into_iter().enumerate() {
        let row_off = i * stride;
        let mut ego_v = [0.0f32; MAX_PLAYERS];
        ego_v.copy_from_slice(&flat[row_off..row_off + MAX_PLAYERS]);

        let k = ql.item.actions.len().min(pending.k_pad);
        let raw_logits = if k == 0 {
            Vec::new()
        } else {
            let l_off = row_off + MAX_PLAYERS;
            flat[l_off..l_off + k].to_vec()
        };

        let slot = subs[ql.sub_id].as_mut().expect("active submission");
        slot.results[ql.local_idx] = Some((ego_v, raw_logits));
        slot.remaining -= 1;
        if slot.remaining == 0 {
            let done = subs[ql.sub_id].take().expect("active submission");
            free_ids.push(ql.sub_id);
            let outputs: Vec<RawEvalOutput> = done
                .results
                .into_iter()
                .map(|r| r.expect("filled result"))
                .collect();
            if let Some(reply_tx) = done.reply_tx {
                let _ = reply_tx.send(WorkerReply {
                    tag: done.tag,
                    payload: ReplyPayload::Vec(outputs),
                    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                    recycled_slab: done.recycled_slab,
                });
            }
        }
    }
}

// ================================================================================================
// Single-threaded per-worker decoupled event-driven cooperative fiber pool (zero locks, zero tokio!)
// ================================================================================================

struct PendingLeafRef {
    fiber_slot: usize,
    leaf_idx: usize,
}

struct FiberEvalSlot {
    remaining: usize,
    results: Vec<Option<EvalOutput>>,
}

struct BankCollector {
    current_slot: usize,
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    unified_packed: bool,
    num_models: usize,
    pending_items: [Vec<LeafItem>; NUM_K_BUCKETS],
    pending_refs: [Vec<PendingLeafRef>; NUM_K_BUCKETS],
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pending_slabs: Vec<PackedF16Slab>,
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pending_slab_refs: Vec<Vec<PendingLeafRef>>,
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    recycled_slabs: Vec<PackedF16Slab>,
    fiber_slots: Vec<Option<FiberEvalSlot>>,
    ready_outputs: Vec<Option<Vec<EvalOutput>>>,
}

impl BankCollector {
    fn new(num_slots: usize, unified_packed: bool, num_models: usize) -> Self {
        let nm = num_models.max(1);
        Self {
            current_slot: 0,
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            unified_packed,
            num_models: nm,
            pending_items: if unified_packed {
                [Vec::new(), Vec::new()]
            } else {
                [Vec::with_capacity(256), Vec::with_capacity(256)]
            },
            pending_refs: if unified_packed {
                [Vec::new(), Vec::new()]
            } else {
                [Vec::with_capacity(256), Vec::with_capacity(256)]
            },
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            pending_slabs: if unified_packed {
                (0..nm)
                    .map(|m| {
                        let cap = if m == 0 { WORKER_FLUSH_CHUNK } else { 32 };
                        PackedF16Slab::with_capacity(cap, cap * 32)
                    })
                    .collect()
            } else {
                Vec::new()
            },
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            pending_slab_refs: if unified_packed {
                (0..nm)
                    .map(|m| Vec::with_capacity(if m == 0 { WORKER_FLUSH_CHUNK } else { 32 }))
                    .collect()
            } else {
                Vec::new()
            },
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            recycled_slabs: Vec::with_capacity(4),
            fiber_slots: (0..num_slots).map(|_| None).collect(),
            ready_outputs: (0..num_slots).map(|_| None).collect(),
        }
    }

    #[inline]
    fn pending_len(&self) -> usize {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if self.unified_packed {
            return self.pending_slabs.iter().map(PackedF16Slab::len).sum();
        }
        self.pending_items[0].len() + self.pending_items[1].len()
    }
}

#[derive(Clone)]
pub struct LocalBankEval {
    collector: Rc<RefCell<BankCollector>>,
    model_id: u8,
}

impl LocalBankEval {
    #[must_use]
    pub fn with_model(&self, model_id: usize) -> Self {
        let nm = self.collector.borrow().num_models;
        assert!(
            model_id < nm,
            "LocalBankEval::with_model({model_id}) out of range (num_models={nm})"
        );
        Self {
            collector: Rc::clone(&self.collector),
            model_id: model_id as u8,
        }
    }
}

enum PendingEvalInput {
    Empty,
    Items(Vec<LeafItem>),
    Owned {
        states: Vec<[f32; STATE_DIM]>,
        actions: Vec<Vec<[f32; ACTION_DIM]>>,
        player_count: usize,
    },
}

struct BankEvalFuture {
    collector: Rc<RefCell<BankCollector>>,
    model_id: u8,
    parked_slot: Option<usize>,
    pending_input: PendingEvalInput,
}

impl Unpin for BankEvalFuture {}

impl Future for BankEvalFuture {
    type Output = Vec<EvalOutput>;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let mut col = this.collector.borrow_mut();
        if let Some(slot) = this.parked_slot {
            if let Some(out) = col.ready_outputs[slot].take() {
                this.parked_slot = None;
                return Poll::Ready(out);
            }
            return Poll::Pending;
        }
        let input = std::mem::replace(&mut this.pending_input, PendingEvalInput::Empty);
        let count = match &input {
            PendingEvalInput::Empty => 0,
            PendingEvalInput::Items(items) => items.len(),
            PendingEvalInput::Owned { states, .. } => states.len(),
        };
        if count == 0 {
            return Poll::Ready(Vec::new());
        }
        let slot = col.current_slot;
        col.fiber_slots[slot] = Some(FiberEvalSlot {
            remaining: count,
            results: (0..count).map(|_| None).collect(),
        });
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if col.unified_packed {
            let m_idx = usize::from(this.model_id);
            match input {
                PendingEvalInput::Empty => {}
                PendingEvalInput::Items(items) => {
                    for (leaf_idx, item) in items.iter().enumerate() {
                        col.pending_slabs[m_idx].push_leaf(
                            &item.state,
                            &item.actions,
                            item.player_count,
                        );
                        col.pending_slab_refs[m_idx].push(PendingLeafRef {
                            fiber_slot: slot,
                            leaf_idx,
                        });
                    }
                }
                PendingEvalInput::Owned {
                    states,
                    actions,
                    player_count,
                } => {
                    for (leaf_idx, (state, acts)) in
                        states.iter().zip(actions.iter()).enumerate()
                    {
                        col.pending_slabs[m_idx].push_leaf(state, acts, player_count);
                        col.pending_slab_refs[m_idx].push(PendingLeafRef {
                            fiber_slot: slot,
                            leaf_idx,
                        });
                    }
                }
            }
            this.parked_slot = Some(slot);
            return Poll::Pending;
        }
        let items: Vec<LeafItem> = match input {
            PendingEvalInput::Empty => Vec::new(),
            PendingEvalInput::Items(items) => items,
            PendingEvalInput::Owned {
                states,
                actions,
                player_count,
            } => states
                .into_iter()
                .zip(actions)
                .map(|(state, actions)| LeafItem {
                    state,
                    actions,
                    player_count,
                })
                .collect(),
        };
        for (leaf_idx, item) in items.into_iter().enumerate() {
            let kb = k_bucket_index(item.actions.len());
            col.pending_items[kb].push(item);
            col.pending_refs[kb].push(PendingLeafRef {
                fiber_slot: slot,
                leaf_idx,
            });
        }
        this.parked_slot = Some(slot);
        Poll::Pending
    }
}

impl AsyncLeafEvaluator for LocalBankEval {
    fn eval_batch<'a>(
        &'a self,
        states: &'a [[f32; STATE_DIM]],
        actions: &'a [&'a [[f32; ACTION_DIM]]],
        player_count: usize,
    ) -> impl Future<Output = Vec<EvalOutput>> + 'a {
        assert_eq!(
            states.len(),
            actions.len(),
            "LocalBankEval::eval_batch states/actions length mismatch"
        );
        let items: Vec<LeafItem> = states
            .iter()
            .zip(actions.iter())
            .map(|(s, a)| LeafItem {
                state: *s,
                actions: a.to_vec(),
                player_count,
            })
            .collect();
        BankEvalFuture {
            collector: Rc::clone(&self.collector),
            model_id: self.model_id,
            parked_slot: None,
            pending_input: PendingEvalInput::Items(items),
        }
    }

    fn eval_batch_owned(
        &self,
        states: Vec<[f32; STATE_DIM]>,
        actions: Vec<Vec<[f32; ACTION_DIM]>>,
        player_count: usize,
    ) -> impl Future<Output = Vec<EvalOutput>> + '_ {
        assert_eq!(
            states.len(),
            actions.len(),
            "LocalBankEval::eval_batch_owned states/actions length mismatch"
        );
        BankEvalFuture {
            collector: Rc::clone(&self.collector),
            model_id: self.model_id,
            parked_slot: None,
            pending_input: PendingEvalInput::Owned {
                states,
                actions,
                player_count,
            },
        }
    }
}

fn noop_waker() -> Waker {
    Waker::noop().clone()
}

type FiberSlot<'a, Out> = Option<(usize, Pin<Box<dyn Future<Output = Out> + 'a>>)>;

const WORKER_FLUSH_CHUNK: usize = 128;

fn flush_worker_pending(
    collector: &Rc<RefCell<BankCollector>>,
    unified_packed: bool,
    server_tx: &mpsc::Sender<ServerMsg>,
    reply_tx: &mpsc::Sender<WorkerReply>,
    in_flight_refs: &mut Vec<Option<Vec<PendingLeafRef>>>,
    free_tags: &mut Vec<usize>,
    in_flight_count: &mut usize,
) -> bool {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    if unified_packed {
        let mut to_send: Vec<(u8, PackedF16Slab, Vec<PendingLeafRef>)> = Vec::new();
        {
            let mut col = collector.borrow_mut();
            let nm = col.pending_slabs.len();
            for m in 0..nm {
                if col.pending_slabs[m].is_empty() {
                    continue;
                }
                let next_slab = col.recycled_slabs.pop().unwrap_or_else(|| {
                    let cap = if m == 0 { WORKER_FLUSH_CHUNK } else { 32 };
                    PackedF16Slab::with_capacity(cap, cap * 32)
                });
                let slab = std::mem::replace(&mut col.pending_slabs[m], next_slab);
                let refs = std::mem::replace(
                    &mut col.pending_slab_refs[m],
                    Vec::with_capacity(if m == 0 { WORKER_FLUSH_CHUNK } else { 32 }),
                );
                to_send.push((m as u8, slab, refs));
            }
        }
        for (model_id, slab, refs) in to_send {
            let tag = if let Some(t) = free_tags.pop() {
                in_flight_refs[t] = Some(refs);
                t
            } else {
                let t = in_flight_refs.len();
                in_flight_refs.push(Some(refs));
                t
            };
            *in_flight_count += 1;
            if server_tx
                .send(ServerMsg::SubmitPackedF16(WorkerPackedF16Submission {
                    tag,
                    model_id,
                    slab,
                    reply_tx: reply_tx.clone(),
                }))
                .is_err()
            {
                return false;
            }
        }
        return true;
    }
    let _ = unified_packed;
    for kb in 0..NUM_K_BUCKETS {
        let (items, refs) = {
            let mut col = collector.borrow_mut();
            if col.pending_items[kb].is_empty() {
                continue;
            }
            (
                std::mem::take(&mut col.pending_items[kb]),
                std::mem::take(&mut col.pending_refs[kb]),
            )
        };
        let tag = if let Some(t) = free_tags.pop() {
            in_flight_refs[t] = Some(refs);
            t
        } else {
            let t = in_flight_refs.len();
            in_flight_refs.push(Some(refs));
            t
        };
        *in_flight_count += 1;
        if server_tx
            .send(ServerMsg::Submit(WorkerSubmission {
                tag,
                model_id: 0,
                items,
                reply_tx: reply_tx.clone(),
            }))
            .is_err()
        {
            return false;
        }
    }
    true
}

fn deliver_reply_to_collector(
    col: &mut BankCollector,
    refs: Vec<PendingLeafRef>,
    payload: ReplyPayload,
    ready_slots: &mut Vec<usize>,
) {
    let mut push_one = |lref: PendingLeafRef, ego_v: [f32; MAX_PLAYERS], logits: Vec<f32>| {
        let priors = softmax_from_logits(&logits);
        let fslot = col.fiber_slots[lref.fiber_slot]
            .as_mut()
            .expect("active fiber eval slot");
        fslot.results[lref.leaf_idx] = Some((ego_v, logits, priors));
        fslot.remaining -= 1;
        if fslot.remaining == 0 {
            let done = col.fiber_slots[lref.fiber_slot]
                .take()
                .expect("completed fiber eval slot");
            let out_vec: Vec<EvalOutput> = done
                .results
                .into_iter()
                .map(|r| r.expect("filled fiber output"))
                .collect();
            col.ready_outputs[lref.fiber_slot] = Some(out_vec);
            ready_slots.push(lref.fiber_slot);
        }
    };
    match payload {
        ReplyPayload::Vec(outputs) => {
            for (lref, (ego_v, logits)) in refs.into_iter().zip(outputs) {
                push_one(lref, ego_v, logits);
            }
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        ReplyPayload::Flat(flat) => {
            let mut offset = 0usize;
            for ((lref, ego_v), k_u16) in refs
                .into_iter()
                .zip(flat.v_probs)
                .zip(flat.tok_lens)
            {
                let k = usize::from(k_u16);
                let logits = if k > 0 {
                    let v = flat.logits_flat[offset..offset + k].to_vec();
                    offset += k;
                    v
                } else {
                    Vec::new()
                };
                push_one(lref, ego_v, logits);
            }
            debug_assert_eq!(offset, flat.logits_flat.len());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_worker_event_driven<'a, J, Out, F, Fut>(
    jobs: &'a [J],
    next_idx: &AtomicUsize,
    out_slots: &[std::sync::Mutex<Option<Out>>],
    num_fibers: usize,
    unified_packed: bool,
    num_models: usize,
    server_tx: &mpsc::Sender<ServerMsg>,
    metrics: &SharedMetrics,
    make_fiber: &'a F,
) where
    F: Fn(&'a J, LocalBankEval) -> Fut,
    Fut: Future<Output = Out> + 'a,
{
    let active_fibers = &metrics.active_fibers;
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let collector = Rc::new(RefCell::new(BankCollector::new(
        num_fibers,
        unified_packed,
        num_models,
    )));
    let mut fibers: Vec<FiberSlot<'a, Out>> = (0..num_fibers).map(|_| None).collect();
    let mut ready_slots: Vec<usize> = Vec::with_capacity(num_fibers);

    let spawn_into_slot = |fibers: &mut [FiberSlot<'a, Out>],
                           collector: &Rc<RefCell<BankCollector>>,
                           slot: usize|
     -> bool {
        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
        if idx >= jobs.len() {
            return false;
        }
        let eval = LocalBankEval {
            collector: Rc::clone(collector),
            model_id: 0,
        };
        let fut = Box::pin(make_fiber(&jobs[idx], eval));
        fibers[slot] = Some((idx, fut));
        active_fibers.fetch_add(1, Ordering::Relaxed);
        true
    };

    for slot in 0..num_fibers {
        if spawn_into_slot(&mut fibers, &collector, slot) {
            ready_slots.push(slot);
        } else {
            break;
        }
    }

    let (reply_tx, reply_rx) = mpsc::channel::<WorkerReply>();
    let mut in_flight_refs: Vec<Option<Vec<PendingLeafRef>>> = Vec::with_capacity(32);
    let mut free_tags: Vec<usize> = Vec::with_capacity(32);
    let mut in_flight_count: usize = 0;

    loop {
        // 1. Poll all currently ready fibers until each parks at its next GPU eval or completes
        for slot in ready_slots.drain(..) {
            loop {
                let Some((job_idx, ref mut fut)) = fibers[slot] else {
                    break;
                };
                collector.borrow_mut().current_slot = slot;
                match fut.as_mut().poll(&mut cx) {
                    Poll::Pending => {
                        let pending_len = collector.borrow().pending_len();
                        if pending_len >= WORKER_FLUSH_CHUNK
                            && !flush_worker_pending(
                                &collector,
                                unified_packed,
                                server_tx,
                                &reply_tx,
                                &mut in_flight_refs,
                                &mut free_tags,
                                &mut in_flight_count,
                            )
                        {
                            let live_left = fibers.iter().filter(|f| f.is_some()).count();
                            if live_left > 0 {
                                active_fibers.fetch_sub(live_left, Ordering::Relaxed);
                            }
                            return;
                        }
                        break;
                    }
                    Poll::Ready(out) => {
                        *out_slots[job_idx]
                            .lock()
                            .expect("gpu job slot mutex not poisoned") = Some(out);
                        fibers[slot] = None;
                        active_fibers.fetch_sub(1, Ordering::Relaxed);
                        if !spawn_into_slot(&mut fibers, &collector, slot) {
                            break;
                        }
                    }
                }
            }
        }

        // 2. Submit remaining newly parked leaves
        if !flush_worker_pending(
            &collector,
            unified_packed,
            server_tx,
            &reply_tx,
            &mut in_flight_refs,
            &mut free_tags,
            &mut in_flight_count,
        ) {
            let live_left = fibers.iter().filter(|f| f.is_some()).count();
            if live_left > 0 {
                active_fibers.fetch_sub(live_left, Ordering::Relaxed);
            }
            return;
        }

        if in_flight_count == 0 {
            break;
        }

        // 3. Wait for whichever bucket finishes first, plus drain any other ready replies
        let Some(first) = recv_reply_or_server_dead(&reply_rx, &metrics.server_alive) else {
            let live_left = fibers.iter().filter(|f| f.is_some()).count();
            if live_left > 0 {
                active_fibers.fetch_sub(live_left, Ordering::Relaxed);
            }
            return;
        };
        let mut replies = vec![first];
        while let Ok(more) = reply_rx.try_recv() {
            replies.push(more);
        }

        let mut col = collector.borrow_mut();
        for reply in replies {
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            if let Some(mut slab) = reply.recycled_slab
                && col.recycled_slabs.len() < 4
            {
                slab.clear();
                col.recycled_slabs.push(slab);
            }
            in_flight_count -= 1;
            let refs = in_flight_refs[reply.tag]
                .take()
                .expect("leaf refs for tag");
            free_tags.push(reply.tag);
            deliver_reply_to_collector(&mut col, refs, reply.payload, &mut ready_slots);
        }
    }
}

struct BatchState<Out> {
    slots: Mutex<Vec<Option<Out>>>,
    remaining: AtomicUsize,
    done_tx: Mutex<Option<mpsc::SyncSender<()>>>,
}

struct QueuedBatchJob<J, Out> {
    job: J,
    batch: Arc<BatchState<Out>>,
    local_idx: usize,
}

struct StreamingQueue<J, Out> {
    queue: Mutex<VecDeque<QueuedBatchJob<J, Out>>>,
    cv: Condvar,
    shutdown: AtomicBool,
}

pub struct BatchHandle<Out> {
    state: Arc<BatchState<Out>>,
    done_rx: mpsc::Receiver<()>,
}

impl<Out> BatchHandle<Out> {
    /// Blocks until every job in this submitted batch completes, even while newer batches
    /// continue streaming on the same persistent fiber pool.
    pub fn join(self) -> Vec<Out> {
        if self.state.remaining.load(Ordering::Acquire) > 0 {
            let _ = self.done_rx.recv();
        }
        let mut guard = self.state.slots.lock().expect("batch slots mutex");
        std::mem::take(&mut *guard)
            .into_iter()
            .map(|o| o.expect("completed batch slot"))
            .collect()
    }
}

pub struct GpuStreamingPool<J: Send + 'static, Out: Send + 'static> {
    shared: Arc<StreamingQueue<J, Out>>,
    handles: Vec<JoinHandle<()>>,
}

impl<J: Send + 'static, Out: Send + 'static> GpuStreamingPool<J, Out> {
    pub fn submit_batch(&self, jobs: Vec<J>) -> BatchHandle<Out> {
        let total = jobs.len();
        let (done_tx, done_rx) = mpsc::sync_channel::<()>(1);
        let state = Arc::new(BatchState {
            slots: Mutex::new((0..total).map(|_| None).collect()),
            remaining: AtomicUsize::new(total),
            done_tx: Mutex::new(Some(done_tx)),
        });
        if total == 0 {
            if let Some(tx) = state.done_tx.lock().expect("done_tx").take() {
                let _ = tx.send(());
            }
            return BatchHandle { state, done_rx };
        }
        {
            let mut q = self.shared.queue.lock().expect("streaming queue mutex");
            for (local_idx, job) in jobs.into_iter().enumerate() {
                q.push_back(QueuedBatchJob {
                    job,
                    batch: Arc::clone(&state),
                    local_idx,
                });
            }
        }
        self.shared.cv.notify_all();
        BatchHandle { state, done_rx }
    }
}

impl<J: Send + 'static, Out: Send + 'static> Drop for GpuStreamingPool<J, Out> {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Release);
        {
            // Drain any unstarted queued jobs cleanly so no abandoned BatchState can hang
            let mut q = self.shared.queue.lock().expect("streaming queue mutex");
            while let Some(item) = q.pop_front() {
                if item.batch.remaining.fetch_sub(1, Ordering::AcqRel) == 1
                    && let Some(tx) = item.batch.done_tx.lock().expect("done_tx").take()
                {
                    let _ = tx.send(());
                }
            }
        }
        self.shared.cv.notify_all();
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

type StreamFiberSlot<Out> = Option<(
    Arc<BatchState<Out>>,
    usize,
    Pin<Box<dyn Future<Output = Out>>>,
)>;

fn cleanup_abandoned_stream_fibers<Out>(
    fibers: &mut [StreamFiberSlot<Out>],
    active_fibers: &AtomicUsize,
) {
    let mut dropped = 0usize;
    for slot in fibers.iter_mut() {
        if let Some((batch, _, _)) = slot.take() {
            dropped += 1;
            if batch.remaining.fetch_sub(1, Ordering::AcqRel) == 1
                && let Some(tx) = batch.done_tx.lock().expect("done_tx").take()
            {
                let _ = tx.send(());
            }
        }
    }
    if dropped > 0 {
        active_fibers.fetch_sub(dropped, Ordering::Relaxed);
    }
}

#[allow(clippy::too_many_arguments)]
fn run_streaming_worker_loop<J, Out, F, Fut>(
    shared: &StreamingQueue<J, Out>,
    num_workers: usize,
    num_fibers: usize,
    unified_packed: bool,
    num_models: usize,
    server_tx: &mpsc::Sender<ServerMsg>,
    metrics: &SharedMetrics,
    make_fiber: &F,
) where
    F: Fn(J, LocalBankEval) -> Fut,
    Fut: Future<Output = Out> + 'static,
{
    let active_fibers = &metrics.active_fibers;
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let collector = Rc::new(RefCell::new(BankCollector::new(
        num_fibers,
        unified_packed,
        num_models,
    )));
    let mut fibers: Vec<StreamFiberSlot<Out>> = (0..num_fibers).map(|_| None).collect();
    let mut empty_slots: Vec<usize> = (0..num_fibers).rev().collect();
    let mut ready_slots: Vec<usize> = Vec::with_capacity(num_fibers);

    let (reply_tx, reply_rx) = mpsc::channel::<WorkerReply>();
    let mut in_flight_refs: Vec<Option<Vec<PendingLeafRef>>> = Vec::with_capacity(32);
    let mut free_tags: Vec<usize> = Vec::with_capacity(32);
    let mut in_flight_count: usize = 0;

    // Fair-share refill: caps each worker to `(active + queued).div_ceil(num_workers)` so the
    // first thread to lock `shared.queue` NEVER hogs all jobs and starves sibling CPU cores!
    let fill_empty_slots = |fibers: &mut [StreamFiberSlot<Out>],
                            empty_slots: &mut Vec<usize>,
                            ready_slots: &mut Vec<usize>,
                            collector: &Rc<RefCell<BankCollector>>| {
        if empty_slots.is_empty() || shared.shutdown.load(Ordering::Acquire) {
            return;
        }
        let busy = num_fibers - empty_slots.len();
        let mut q = shared.queue.lock().expect("streaming queue mutex");
        if q.is_empty() {
            return;
        }
        let total_work = active_fibers.load(Ordering::Acquire) + q.len();
        let fair_target = total_work.div_ceil(num_workers.max(1)).min(num_fibers);
        let want = if busy == 0 {
            fair_target.max(1)
        } else {
            fair_target.saturating_sub(busy)
        }
        .min(empty_slots.len());
        let mut pulled = 0usize;
        while pulled < want {
            let Some(item) = q.pop_front() else {
                break;
            };
            let Some(slot) = empty_slots.pop() else {
                q.push_front(item);
                break;
            };
            active_fibers.fetch_add(1, Ordering::AcqRel);
            let eval = LocalBankEval {
                collector: Rc::clone(collector),
                model_id: 0,
            };
            let fut = Box::pin(make_fiber(item.job, eval));
            fibers[slot] = Some((item.batch, item.local_idx, fut));
            ready_slots.push(slot);
            pulled += 1;
        }
    };

    loop {
        fill_empty_slots(&mut fibers, &mut empty_slots, &mut ready_slots, &collector);

        // 1. Poll ready fibers until each parks at GPU eval or completes, flushing mid-poll chunks
        //    so GPU executes concurrently while this CPU thread continues encoding remaining fibers!
        while let Some(slot) = ready_slots.pop() {
            let poll_res = {
                let Some((_, _, ref mut fut)) = fibers[slot] else {
                    continue;
                };
                collector.borrow_mut().current_slot = slot;
                fut.as_mut().poll(&mut cx)
            };
            match poll_res {
                Poll::Pending => {
                    let pending_len = collector.borrow().pending_len();
                    if pending_len >= WORKER_FLUSH_CHUNK
                        && !flush_worker_pending(
                            &collector,
                            unified_packed,
                            server_tx,
                            &reply_tx,
                            &mut in_flight_refs,
                            &mut free_tags,
                            &mut in_flight_count,
                        )
                    {
                        cleanup_abandoned_stream_fibers(&mut fibers, active_fibers);
                        return;
                    }
                }
                Poll::Ready(out) => {
                    if let Some((batch, local_idx, _)) = fibers[slot].take() {
                        {
                            let mut slots = batch.slots.lock().expect("batch slots mutex");
                            slots[local_idx] = Some(out);
                        }
                        if batch.remaining.fetch_sub(1, Ordering::AcqRel) == 1
                            && let Some(tx) = batch.done_tx.lock().expect("done_tx").take()
                        {
                            let _ = tx.send(());
                        }
                    }
                    active_fibers.fetch_sub(1, Ordering::AcqRel);
                    empty_slots.push(slot);
                    // Immediately backfill this freed slot before polling remaining slots
                    fill_empty_slots(&mut fibers, &mut empty_slots, &mut ready_slots, &collector);
                }
            }
        }

        // 2. Flush any remaining parked leaves
        if !flush_worker_pending(
            &collector,
            unified_packed,
            server_tx,
            &reply_tx,
            &mut in_flight_refs,
            &mut free_tags,
            &mut in_flight_count,
        ) {
            cleanup_abandoned_stream_fibers(&mut fibers, active_fibers);
            return;
        }

        // 3. If nothing is in flight on this worker, wait cleanly on the queue Condvar
        if in_flight_count == 0 {
            let mut q = shared.queue.lock().expect("streaming queue mutex");
            while q.is_empty() {
                if shared.shutdown.load(Ordering::Acquire) {
                    return;
                }
                q = shared.cv.wait(q).expect("streaming queue condvar");
            }
            drop(q);
            continue;
        }

        // 4. Wait for GPU reply and wake completed fiber slots (liveness-guarded against server exit)
        let Some(first) = recv_reply_or_server_dead(&reply_rx, &metrics.server_alive) else {
            cleanup_abandoned_stream_fibers(&mut fibers, active_fibers);
            return;
        };
        let mut replies = vec![first];
        while let Ok(more) = reply_rx.try_recv() {
            replies.push(more);
        }

        let mut col = collector.borrow_mut();
        for reply in replies {
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            if let Some(mut slab) = reply.recycled_slab
                && col.recycled_slabs.len() < 4
            {
                slab.clear();
                col.recycled_slabs.push(slab);
            }
            in_flight_count -= 1;
            let refs = in_flight_refs[reply.tag]
                .take()
                .expect("leaf refs for tag");
            free_tags.push(reply.tag);
            deliver_reply_to_collector(&mut col, refs, reply.payload, &mut ready_slots);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lablife_ai::encoder::{encode_actions, encode_state, get_candidate_actions};
    use lablife_rules::engine::{apply_action_mut, create_game};
    use lablife_rules::types::RulesetConfig;

    #[test]
    fn reply_payload_softmax_sanitizes_non_finite_logits() {
        let ego = [0.5, 0.5, 0.0, 0.0, 0.0, 0.0];
        let payload = ReplyPayload::Vec(vec![
            (ego, vec![f32::NAN, f32::NAN]),
            (ego, vec![f32::NEG_INFINITY, f32::NEG_INFINITY]),
            (ego, vec![0.0, f32::NAN]),
            (ego, Vec::new()),
        ]);
        let outs = payload.into_eval_outputs();
        assert_eq!(outs[0].2, vec![0.5, 0.5]);
        assert_eq!(outs[1].2, vec![0.5, 0.5]);
        assert_eq!(outs[2].2, vec![1.0, 0.0]);
        assert_eq!(outs[3].2, Vec::<f32>::new());
        for (_, _, priors) in &outs[..3] {
            assert!(priors.iter().all(|p| p.is_finite() && *p >= 0.0));
            assert!((priors.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn gpu_f16_matches_fast_net_f32_zero_nan_on_late_game_states() {
        let device = Device::default();
        let net = LabyrinthNet::new(&LabyrinthNetConfig::new(), &device).to_fast_net();
        let server = GpuEvalServer::spawn_f16(&net);

        let mut states = Vec::new();
        let mut actions_owned = Vec::new();
        let mut rng = 0xCAFE_BABEu32;

        // Play several games deep into late game so scores, board size, and action counts vary widely
        for g in 0..8usize {
            let mut st =
                create_game(&format!("f16-parity-{g}"), 4, 20, RulesetConfig::canonical(), None)
                    .expect("valid f16 parity game");
            for step in 0..140 {
                if matches!(st.phase, lablife_rules::types::GamePhase::GameOver { .. }) {
                    break;
                }
                let cands = get_candidate_actions(&st, &mut rng);
                if cands.len() >= 2 && step % 5 == 0 && states.len() < 48 {
                    states.push(encode_state(&st));
                    actions_owned.push(encode_actions(&st, &cands));
                }
                let (ns, r) = lablife_core::next_rng(rng);
                rng = ns;
                let pick = cands[((r * cands.len() as f64) as usize).min(cands.len() - 1)];
                apply_action_mut(&mut st, pick).expect("apply f16 parity action");
            }
        }
        assert!(states.len() >= 24, "collected {} states", states.len());

        let slices: Vec<&[[f32; ACTION_DIM]]> = actions_owned.iter().map(Vec::as_slice).collect();
        let cpu_out = net.evaluate_batch(&states, &slices, 4);
        let gpu_out = server.eval_batch_blocking(&states, &slices, 4);
        assert_eq!(cpu_out.len(), gpu_out.len());

        let mut max_v_diff = 0.0f32;
        let mut max_p_diff = 0.0f32;
        let mut top1_matches = 0usize;
        for ((cv, cl, cp), (gv, gl, gp)) in cpu_out.iter().zip(gpu_out.iter()) {
            for p in 0..4 {
                assert!(gv[p].is_finite(), "NaN/Inf in GPU f16 value output!");
                max_v_diff = max_v_diff.max((cv[p] - gv[p]).abs());
            }
            for (&a, &b) in cl.iter().zip(gl.iter()) {
                assert!(b.is_finite(), "NaN/Inf in GPU f16 logit output!");
                let _ = a;
            }
            for (&a, &b) in cp.iter().zip(gp.iter()) {
                assert!(b.is_finite(), "NaN/Inf in GPU f16 prior output!");
                max_p_diff = max_p_diff.max((a - b).abs());
            }
            let c_top = cp
                .iter()
                .enumerate()
                .max_by(|x, y| x.1.total_cmp(y.1))
                .map(|x| x.0);
            let g_top = gp
                .iter()
                .enumerate()
                .max_by(|x, y| x.1.total_cmp(y.1))
                .map(|x| x.0);
            if c_top == g_top {
                top1_matches += 1;
            }
        }
        let agree = top1_matches as f32 / cpu_out.len() as f32;
        assert!(
            max_v_diff < 5e-3,
            "GPU f16 value drift too large: {max_v_diff}"
        );
        assert!(
            max_p_diff < 1e-2,
            "GPU f16 prior drift too large: {max_p_diff}"
        );
        assert!(
            agree >= 0.95,
            "GPU f16 top-1 agreement too low: {:.1}%",
            agree * 100.0
        );
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn native_metal_server_streaming_pool_smoke() {
        use crate::eval::{AsyncSeatAgent, play_single_arena_game_async_ex};
        use crate::v7_lab::{az_mcts_cfg, az_mcts_cfg_skill_clinch};
        use lablife_rules::types::{HazardMoveMode, TurnOrderMode};

        let bytes = std::fs::read("../../apps/playtest/public/models/alphazero-generalist-v11.laz")
            .expect("read alphazero-generalist-v11.laz");
        let net = FastNet::from_bytes(&bytes).expect("decode v11.laz");
        let server = GpuEvalServer::spawn(&net);
        let pool = server.spawn_streaming_pool(4, 32, |gi: usize, eval| async move {
            let mut rs = RulesetConfig::canonical();
            rs.match_points = 3;
            rs.mismatch_points = 0;
            rs.void_points = -1;
            rs.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            rs.hazard_move_mode = HazardMoveMode::Ricochet;
            let agents = vec![
                AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(32, 1, 0.0)),
                AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.05)),
                AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.05)),
                AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0)),
            ];
            play_single_arena_game_async_ex(
                "metal-smoke",
                &agents,
                &eval,
                18,
                &rs,
                None,
                None,
                gi,
                None,
                true,
            )
            .await
        });

        let h1 = pool.submit_batch((0..8).collect());
        let h2 = pool.submit_batch((8..16).collect());
        let r1 = h1.join();
        let r2 = h2.join();
        assert_eq!(r1.len(), 8);
        assert_eq!(r2.len(), 8);
        for s in r1.iter().chain(r2.iter()) {
            assert!(s.turns() > 0);
        }
        drop(pool);
        drop(server);
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    #[ignore = "manual end-to-end Native Metal FP16 MCTS throughput benchmark"]
    fn bench_native_metal_mcts_end_to_end() {
        use crate::eval::{AsyncSeatAgent, play_single_arena_game_async_ex};
        use crate::v7_lab::{az_mcts_cfg, az_mcts_cfg_skill_clinch};
        use lablife_rules::types::{HazardMoveMode, TurnOrderMode};

        let bytes = std::fs::read("../../apps/playtest/public/models/alphazero-generalist-v11.laz")
            .expect("read alphazero-generalist-v11.laz");
        let net = FastNet::from_bytes(&bytes).expect("decode v11.laz");
        let t_init = Instant::now();
        let server = GpuEvalServer::spawn(&net);
        eprintln!(
            "[bench-metal] server init in {:.2}s",
            t_init.elapsed().as_secs_f64()
        );
        let pool = server.spawn_streaming_pool(8, 320, |gi: usize, eval| async move {
            let mut rs = RulesetConfig::canonical();
            rs.match_points = 3;
            rs.mismatch_points = 0;
            rs.void_points = -1;
            rs.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            rs.hazard_move_mode = HazardMoveMode::Ricochet;
            let agents = if gi.is_multiple_of(2) {
                // Sym 4P Club(32)
                vec![AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.05)); 4]
            } else {
                // Mix 4P Expert(112)/Club(32)/Pol(0)
                vec![
                    AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(112, 1, 0.0)),
                    AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(32, 1, 0.0)),
                    AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(32, 1, 0.0)),
                    AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0)),
                ]
            };
            play_single_arena_game_async_ex(
                "metal-bench",
                &agents,
                &eval,
                18,
                &rs,
                None,
                None,
                gi,
                None,
                gi.is_multiple_of(2),
            )
            .await
        });

        let n_games = 256usize;
        let t0 = Instant::now();
        let h = pool.submit_batch((0..n_games).collect());
        let res = h.join();
        let sec = t0.elapsed().as_secs_f64();
        let st = server.stats();
        let avg_b = st.total_leaves as f64 / st.total_dispatches.max(1) as f64;
        eprintln!(
            "[bench-metal] {n_games} 4P Sym+Mix games in {sec:.2}s -> {:.1} g/s | {} leaves @ {:.0} evals/s | avg B={avg_b:.1} | pack={:.2}s gpu={:.2}s wait={:.2}s",
            res.len() as f64 / sec,
            st.total_leaves,
            st.total_leaves as f64 / sec,
            st.total_pack_us as f64 / 1e6,
            st.total_gpu_us as f64 / 1e6,
            st.total_wait_us as f64 / 1e6,
        );
        drop(pool);
        drop(server);
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    #[ignore = "Phase B empirical Tier-2 calibration on v10.laz across 24 diverse configs"]
    #[allow(clippy::items_after_statements)]
    fn calibrate_phase_b_tier2_multipliers() {
        use lablife_lab::surrogate::{NUM_METRICS, score_cell_ai};
        use crate::bayes_worker::dup_deal_len_for_players;
        use crate::eval::{ArenaMatchAccumulator, AsyncSeatAgent, play_single_arena_game_async_ex};
        use crate::v7_lab::{
            V7Axes, az_mcts_cfg, az_mcts_cfg_skill_clinch, try_build_ruleset_from_axes,
        };
        use lablife_core::DeckGenerationConfig;
        use lablife_rules::types::default_canonical_deck;
        use std::collections::HashMap;

        fn spearman_rho(xs: &[f64], ys: &[f64]) -> f64 {
            let n = xs.len();
            if n < 3 {
                return 1.0;
            }
            let ranks = |v: &[f64]| -> Vec<f64> {
                let mut idx: Vec<usize> = (0..n).collect();
                idx.sort_by(|&a, &b| v[a].total_cmp(&v[b]));
                let mut r = vec![0.0; n];
                let mut i = 0;
                while i < n {
                    let mut j = i;
                    while j + 1 < n && (v[idx[j + 1]] - v[idx[i]]).abs() < 1e-12 {
                        j += 1;
                    }
                    let avg_r = 0.5 * ((i + j) as f64);
                    for &k in &idx[i..=j] {
                        r[k] = avg_r;
                    }
                    i = j + 1;
                }
                r
            };
            let rx = ranks(xs);
            let ry = ranks(ys);
            let mx: f64 = rx.iter().sum::<f64>() / (n as f64);
            let my: f64 = ry.iter().sum::<f64>() / (n as f64);
            let mut cov = 0.0;
            let mut vx = 0.0;
            let mut vy = 0.0;
            for i in 0..n {
                let dx = rx[i] - mx;
                let dy = ry[i] - my;
                cov += dx * dy;
                vx += dx * dx;
                vy += dy * dy;
            }
            if vx <= 1e-12 || vy <= 1e-12 {
                1.0
            } else {
                cov / (vx * vy).sqrt()
            }
        }

        #[derive(Clone)]
        struct CalCfg {
            label: &'static str,
            players: usize,
            target: i16,
            ruleset: RulesetConfig,
        }

        let specs: Vec<(&'static str, usize, i16, V7Axes)> = vec![
            ("open-ch-5s-opt-fh1-hj3-4p", 4, 24, V7Axes { board: "open".into(), turn_order: "choice".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "ricochet-walls-stop-void".into(), luck: "draw3-keep3".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "hijack3".into(), know_how_override: "remove-only".into(), deck_exhaustion: "no-reshuffle-sd".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "once-per-turn".into(), goal_swap: "crossroads3".into(), ..V7Axes::default() }),
            ("open-ptm-5s-opt-fh1-c3-4p", 4, 24, V7Axes { board: "open".into(), turn_order: "play-then-move".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "stop".into(), luck: "top-deck-power".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "canon3".into(), know_how_override: "remove-and-draw".into(), deck_exhaustion: "reshuffle".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "once-per-turn".into(), goal_swap: "crossroads3".into(), ..V7Axes::default() }),
            ("open-ch-5s-opt-fh1-hj3-3p", 3, 28, V7Axes { board: "open".into(), turn_order: "choice".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "ricochet".into(), luck: "draw3-keep3".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "hijack3".into(), know_how_override: "remove-only".into(), deck_exhaustion: "reshuffle".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "once-per-turn".into(), goal_swap: "crossroads3".into(), ..V7Axes::default() }),
            ("open-ptm-5s-opt-fhex-hj3-2p", 2, 34, V7Axes { board: "open".into(), turn_order: "play-then-move".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "stop".into(), luck: "top-deck-power".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "hijack3".into(), know_how_override: "remove-only".into(), deck_exhaustion: "no-reshuffle-sd".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "exclude-turn-start".into(), goal_swap: "draw2-pick1".into(), ..V7Axes::default() }),
            ("open-ch-5s-mand-fhoff-c3-4p", 4, 18, V7Axes { board: "open".into(), turn_order: "choice".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "ricochet".into(), luck: "draw2-keep3".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "canon3".into(), know_how_override: "remove-only".into(), deck_exhaustion: "reshuffle".into(), move_steps: "5".into(), power_use: "mandatory".into(), fresh_hex: "off".into(), goal_swap: "blind-top".into(), ..V7Axes::default() }),
            ("open-ptm-5s-mand-fh1-khso-4p", 4, 24, V7Axes { board: "open".into(), turn_order: "play-then-move".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "ricochet-walls-stop-void".into(), luck: "draw2-keep3".into(), sanctuary_slot: "know-how".into(), sanctuary_mode: "self-only".into(), command: "pos3".into(), know_how_override: String::new(), deck_exhaustion: "reshuffle".into(), move_steps: "5".into(), power_use: "mandatory".into(), fresh_hex: "once-per-turn".into(), goal_swap: "draw2-pick1".into(), ..V7Axes::default() }),
            ("open-ch-5s-opt-fh1-all3-4p", 4, 20, V7Axes { board: "open".into(), turn_order: "choice".into(), hazards: "all-three".into(), void_rule: "optional-swap".into(), hazard_move: "stop".into(), luck: "draw3-keep3".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "hijack3".into(), know_how_override: "remove-only".into(), deck_exhaustion: "reshuffle".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "once-per-turn".into(), goal_swap: "crossroads3".into(), ..V7Axes::default() }),
            ("open-ch-5s-opt-fh1-devsp-4p", 4, 24, V7Axes { board: "open".into(), turn_order: "choice".into(), hazards: "physical-only".into(), void_rule: "auto-replace".into(), hazard_move: "stop".into(), luck: "replace-hand".into(), sanctuary_slot: "deviance".into(), sanctuary_mode: "self-and-perim".into(), command: "pos5".into(), know_how_override: "remove-and-draw".into(), deck_exhaustion: "no-reshuffle-sd".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "once-per-turn".into(), goal_swap: "blind-top".into(), ..V7Axes::default() }),
            ("open-mf-5s-mand-fhoff-c5-4p", 4, 14, V7Axes { board: "open".into(), turn_order: "move-first".into(), hazards: "all-three".into(), void_rule: "auto-replace".into(), hazard_move: "stop".into(), luck: "replace-hand".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "canon5".into(), know_how_override: "remove-only".into(), deck_exhaustion: "reshuffle".into(), move_steps: "5".into(), power_use: "mandatory".into(), fresh_hex: "off".into(), goal_swap: "blind-top".into(), ..V7Axes::default() }),
            ("open-ch-5s-opt-fh1-hj3-6p", 6, 21, V7Axes { board: "open".into(), turn_order: "choice".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "stop".into(), luck: "draw3-keep3".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "hijack3".into(), know_how_override: "remove-only".into(), deck_exhaustion: "no-reshuffle-sd".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "once-per-turn".into(), goal_swap: "crossroads3".into(), ..V7Axes::default() }),
            ("open-ptm-5s-opt-fh1-hj3-5p", 5, 22, V7Axes { board: "open".into(), turn_order: "play-then-move".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "ricochet".into(), luck: "top-deck-power".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "hijack3".into(), know_how_override: "remove-and-draw".into(), deck_exhaustion: "reshuffle".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "once-per-turn".into(), goal_swap: "draw2-pick1".into(), ..V7Axes::default() }),
            ("open-ch-5s-opt-fhex-pos3-3p", 3, 24, V7Axes { board: "open".into(), turn_order: "choice".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "stop".into(), luck: "draw2-keep3".into(), sanctuary_slot: "know-how".into(), sanctuary_mode: "self-or-perim".into(), command: "pos3".into(), know_how_override: String::new(), deck_exhaustion: "no-reshuffle-sd".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "exclude-turn-start".into(), goal_swap: "crossroads3".into(), ..V7Axes::default() }),
            ("pm18-ch-5s-mand-fh1-hj3-4p", 4, 24, V7Axes { board: "pm18".into(), turn_order: "choice".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "ricochet-walls-stop-void".into(), luck: "top-deck-power".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "hijack3".into(), know_how_override: "remove-and-draw".into(), deck_exhaustion: "no-reshuffle-sd".into(), move_steps: "5".into(), power_use: "mandatory".into(), fresh_hex: "once-per-turn".into(), goal_swap: "blind-top".into(), ..V7Axes::default() }),
            ("pm18-ptm-5s-opt-fh1-c3-3p", 3, 28, V7Axes { board: "pm18".into(), turn_order: "play-then-move".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "stop".into(), luck: "draw3-keep3".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "canon3".into(), know_how_override: "remove-only".into(), deck_exhaustion: "reshuffle".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "once-per-turn".into(), goal_swap: "draw2-pick1".into(), ..V7Axes::default() }),
            ("pm18-ch-5s-mand-fhoff-all3-6p", 6, 16, V7Axes { board: "pm18".into(), turn_order: "choice".into(), hazards: "all-three".into(), void_rule: "auto-replace".into(), hazard_move: "ricochet".into(), luck: "replace-hand".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "canon5".into(), know_how_override: "remove-only".into(), deck_exhaustion: "reshuffle".into(), move_steps: "5".into(), power_use: "mandatory".into(), fresh_hex: "off".into(), goal_swap: "blind-top".into(), ..V7Axes::default() }),
            ("pm9-ch-5s-opt-fh1-hj3-4p", 4, 24, V7Axes { board: "pm9".into(), turn_order: "choice".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "stop".into(), luck: "draw3-keep3".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "hijack3".into(), know_how_override: "remove-only".into(), deck_exhaustion: "no-reshuffle-sd".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "once-per-turn".into(), goal_swap: "crossroads3".into(), ..V7Axes::default() }),
            ("pm9-ptm-5s-opt-fh1-khso-2p", 2, 34, V7Axes { board: "pm9".into(), turn_order: "play-then-move".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "ricochet".into(), luck: "top-deck-power".into(), sanctuary_slot: "know-how".into(), sanctuary_mode: "self-only".into(), command: "hijack3".into(), know_how_override: String::new(), deck_exhaustion: "no-reshuffle-sd".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "once-per-turn".into(), goal_swap: "draw2-pick1".into(), ..V7Axes::default() }),
            ("pm9-ch-5s-mand-fhex-pos5-5p", 5, 20, V7Axes { board: "pm9".into(), turn_order: "choice".into(), hazards: "physical-only".into(), void_rule: "auto-replace".into(), hazard_move: "ricochet-walls-stop-void".into(), luck: "draw2-keep3".into(), sanctuary_slot: "deviance".into(), sanctuary_mode: "perim-only".into(), command: "pos5".into(), know_how_override: "remove-only".into(), deck_exhaustion: "reshuffle".into(), move_steps: "5".into(), power_use: "mandatory".into(), fresh_hex: "exclude-turn-start".into(), goal_swap: "blind-top".into(), ..V7Axes::default() }),
            ("open-ch-5s-opt-fh1-hj3-2p", 2, 36, V7Axes { board: "open".into(), turn_order: "choice".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "stop".into(), luck: "draw3-keep3".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "hijack3".into(), know_how_override: "remove-only".into(), deck_exhaustion: "no-reshuffle-sd".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "once-per-turn".into(), goal_swap: "crossroads3".into(), ..V7Axes::default() }),
            ("open-ptm-5s-opt-fhoff-c3-6p", 6, 18, V7Axes { board: "open".into(), turn_order: "play-then-move".into(), hazards: "physical-only".into(), void_rule: "optional-swap".into(), hazard_move: "stop".into(), luck: "draw2-keep3".into(), sanctuary_slot: "none".into(), sanctuary_mode: "none".into(), command: "canon3".into(), know_how_override: "remove-only".into(), deck_exhaustion: "reshuffle".into(), move_steps: "5".into(), power_use: "optional".into(), fresh_hex: "off".into(), goal_swap: "blind-top".into(), ..V7Axes::default() }),
        ];

        let cfgs: Vec<CalCfg> = specs
            .into_iter()
            .map(|(label, players, target, axes)| CalCfg {
                label,
                players,
                target,
                ruleset: try_build_ruleset_from_axes(&axes).expect("valid cal axes"),
            })
            .collect();

        let bytes = std::fs::read("../../apps/playtest/public/models/alphazero-generalist-v11.laz")
            .expect("read alphazero-generalist-v11.laz");
        let net = FastNet::from_bytes(&bytes).expect("decode v11.laz");
        let server = GpuEvalServer::spawn(&net);

        let mut crn_decks = HashMap::new();
        for p in [2usize, 3, 4, 5, 6] {
            for d in 0..15usize {
                let seed = format!("cal-crn-{p}p-g{d}");
                let deck = default_canonical_deck(&seed, DeckGenerationConfig::default())
                    .expect("crn deck")
                    .0;
                crn_decks.insert((p, d), deck);
            }
        }

        #[derive(Clone)]
        struct CalJob {
            ci: usize,
            target: i16,
            ruleset: RulesetConfig,
            deck: Option<Arc<[lablife_rules::types::CardDef]>>,
            game_idx: usize,
            deal_override: Option<usize>,
            collect_full: bool,
            is_6p_mix: bool,
            agents: Vec<AsyncSeatAgent>,
        }

        let pool = server.spawn_streaming_pool(10, 320, |job: CalJob, eval| async move {
            let mut stats = play_single_arena_game_async_ex(
                "cal",
                &job.agents,
                &eval,
                job.target,
                &job.ruleset,
                None,
                job.deck,
                job.game_idx,
                job.deal_override,
                job.collect_full,
            )
            .await;
            if job.is_6p_mix {
                stats.permute_agents(&[0, 3, 1, 4, 2, 5]);
            }
            (job.ci, stats)
        });

        // --- PART 1: Sym calibration (12 games x 20 configs = 240 games per variant) ---
        let n_sym = 12usize;
        let sym_variants: Vec<(&str, usize, bool)> = vec![
            ("Sym-32-base", 32, false),
            ("Sym-32-clinch", 32, true),
            ("Sym-24-base", 24, false),
            ("Sym-24-clinch", 24, true),
            ("Sym-16-clinch", 16, true),
        ];
        #[derive(Default)]
        struct SymSummary {
            turns: Vec<f64>,
            sd: Vec<f64>,
            kl: Vec<f64>,
            qs: Vec<f64>,
            late_lc: Vec<f64>,
            loss: Vec<f64>,
            partial_pm: Vec<f64>,
            sec: f64,
            leaves: u64,
        }
        let mut sym_results: Vec<(&str, SymSummary)> = Vec::new();
        for &(name, sims, clinch) in &sym_variants {
            let mut mcfg = az_mcts_cfg(sims, 1, 0.05);
            mcfg.fast_argmax_clinch = clinch;
            let agent = AsyncSeatAgent::AlphaZero(mcfg);
            let mut jobs = Vec::with_capacity(cfgs.len() * n_sym);
            for (ci, c) in cfgs.iter().enumerate() {
                for g in 0..n_sym {
                    jobs.push(CalJob {
                        ci,
                        target: c.target,
                        ruleset: c.ruleset.clone(),
                        deck: crn_decks.get(&(c.players, g)).cloned(),
                        game_idx: g,
                        deal_override: None,
                        collect_full: true,
                        is_6p_mix: false,
                        agents: vec![agent; c.players],
                    });
                }
            }
            let st0 = server.stats();
            let t0 = Instant::now();
            let res = pool.submit_batch(jobs).join();
            let sec = t0.elapsed().as_secs_f64();
            let leaves = server.stats().total_leaves - st0.total_leaves;

            let mut accs: Vec<ArenaMatchAccumulator> = cfgs
                .iter()
                .map(|c| ArenaMatchAccumulator::new(c.players))
                .collect();
            for (ci, s) in res {
                accs[ci].push(&s);
            }
            let mut sum = SymSummary {
                sec,
                leaves,
                ..SymSummary::default()
            };
            for (ci, acc) in accs.into_iter().enumerate() {
                let r = acc.finalize();
                let mut m = [0.0f64; NUM_METRICS];
                m[0] = 0.25;
                m[1] = 0.35;
                m[2] = f64::from(r.avg_kl_policy_prior);
                m[3] = f64::from(r.avg_q_spread);
                m[4] = f64::from(r.avg_turns);
                m[5] = f64::from(r.p95_turns);
                m[6] = f64::from(r.turns_cv);
                m[7] = f64::from(r.sd_rate + r.draw_rate);
                m[8] = f64::from(r.avg_late_lead_changes);
                m[9] = f64::from(r.second_half_close_tension);
                m[10] = f64::from(r.midpoint_leader_conversion_lift);
                m[11] = f64::from(r.avg_runner_up_margin);
                m[12] = f64::from(r.unclamped_punished_turn_rate);
                m[13] = f64::from(r.scoring_turn_rate);
                let eq = 1.0 / (cfgs[ci].players as f64);
                m[14] = r
                    .physical_seat_win_rates
                    .iter()
                    .map(|&w| (f64::from(w) - eq).abs())
                    .fold(0.0f64, f64::max);
                m[15] = 0.35;
                m[16] = 0.02;
                m[17] = 1.5;
                m[18] = f64::from(r.void_rate_when_goal_live);
                m[19] = f64::from(r.dead_end_dodge_rate);
                m[20] = f64::from(r.avg_dead_ends);
                m[21] = f64::from(r.avg_voids);
                let sc = score_cell_ai(&m, cfgs[ci].players);
                sum.turns.push(m[4]);
                sum.sd.push(m[7]);
                sum.kl.push(m[2]);
                sum.qs.push(m[3]);
                sum.late_lc.push(m[8]);
                sum.loss.push(m[12]);
                sum.partial_pm.push(sc.pm);
            }
            sym_results.push((name, sum));
        }

        let base_s = &sym_results[0].1;
        eprintln!("\n=== PART 1: SYM CALIBRATION (20 diverse v10 configs x {n_sym}g = 240g each) ===");
        for (name, s) in &sym_results {
            let n = cfgs.len() as f64;
            let dt = s.turns.iter().zip(&base_s.turns).map(|(a, b)| a - b).sum::<f64>() / n;
            let dkl = s.kl.iter().zip(&base_s.kl).map(|(a, b)| a - b).sum::<f64>() / n;
            let dqs = s.qs.iter().zip(&base_s.qs).map(|(a, b)| a - b).sum::<f64>() / n;
            let dpm = s.partial_pm.iter().zip(&base_s.partial_pm).map(|(a, b)| a - b).sum::<f64>() / n;
            let mae_pm = s.partial_pm.iter().zip(&base_s.partial_pm).map(|(a, b)| (a - b).abs()).sum::<f64>() / n;
            let rho_pm = spearman_rho(&base_s.partial_pm, &s.partial_pm);
            let rho_t = spearman_rho(&base_s.turns, &s.turns);
            let rho_kl = spearman_rho(&base_s.kl, &s.kl);
            eprintln!(
                "  {name:14} | {:.2}s ({:.2}x) | leaves={:7} ({:.2}x) | rho_pm={:.4} rho_T={:.4} rho_KL={:.4} | dPM={:+.2} (MAE={:.2}) dT={:+.2} dKL={:+.4} dQS={:+.4}",
                s.sec,
                base_s.sec / s.sec.max(1e-6),
                s.leaves,
                (base_s.leaves as f64) / (s.leaves.max(1) as f64),
                rho_pm,
                rho_t,
                rho_kl,
                dpm,
                mae_pm,
                dt,
                dkl,
                dqs,
            );
        }

        // --- PART 2: Skill (Ec/Mix) calibration (12 games x 20 configs) ---
        let skill_variants: Vec<(&str, usize, usize)> = vec![
            ("Skill-112/32", 112, 32),
            ("Skill-80/24", 80, 24),
            ("Skill-64/20", 64, 20),
            ("Skill-64/16", 64, 16),
        ];
        #[derive(Default)]
        struct SkillSummary {
            ec: Vec<f64>,
            cp: Vec<f64>,
            sec: f64,
            leaves: u64,
        }
        let mut skill_results: Vec<(&str, SkillSummary)> = Vec::new();
        for &(name, exp_s, clb_s) in &skill_variants {
            let exp0 = AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(exp_s, 1, 0.0));
            let clb0 = AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(clb_s, 1, 0.0));
            let pol0 = AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0));
            let mut jobs = Vec::new();
            for (ci, c) in cfgs.iter().enumerate() {
                let p = c.players;
                let n_g = if p == 5 { 15 } else { 12 };
                let dup_len = dup_deal_len_for_players(p);
                let agents = match p {
                    2 => vec![exp0, clb0],
                    3 => vec![exp0, clb0, pol0],
                    4 => vec![exp0, clb0, clb0, pol0],
                    5 => vec![exp0, clb0, clb0, pol0, pol0],
                    _ => vec![exp0, clb0, pol0, exp0, clb0, pol0],
                };
                for g in 0..n_g {
                    let deal_idx = g / dup_len;
                    jobs.push(CalJob {
                        ci,
                        target: c.target,
                        ruleset: c.ruleset.clone(),
                        deck: crn_decks.get(&(p, deal_idx)).cloned(),
                        game_idx: g,
                        deal_override: Some(deal_idx),
                        collect_full: false,
                        is_6p_mix: p == 6,
                        agents: agents.clone(),
                    });
                }
            }
            let st0 = server.stats();
            let t0 = Instant::now();
            let res = pool.submit_batch(jobs).join();
            let sec = t0.elapsed().as_secs_f64();
            let leaves = server.stats().total_leaves - st0.total_leaves;

            let mut accs: Vec<ArenaMatchAccumulator> = cfgs
                .iter()
                .map(|c| ArenaMatchAccumulator::new(c.players))
                .collect();
            for (ci, s) in res {
                accs[ci].push(&s);
            }
            let mut sum = SkillSummary {
                sec,
                leaves,
                ..SkillSummary::default()
            };
            for (ci, acc) in accs.into_iter().enumerate() {
                let r = acc.finalize();
                let p = cfgs[ci].players;
                let rs = &r.avg_rank_scores;
                let (ec, cp) = match p {
                    2 => (2.0 * f64::from(rs[0]) - 1.0, 0.35),
                    3 => (
                        (f64::from(rs[0]) - f64::from(rs[1])) / 0.50,
                        (f64::from(rs[1]) - f64::from(rs[2])) / 0.50,
                    ),
                    4 => {
                        let clb = f64::midpoint(f64::from(rs[1]), f64::from(rs[2]));
                        ((f64::from(rs[0]) - clb) / 0.50, (clb - f64::from(rs[3])) / 0.50)
                    }
                    5 => {
                        let clb = f64::midpoint(f64::from(rs[1]), f64::from(rs[2]));
                        let pol = f64::midpoint(f64::from(rs[3]), f64::from(rs[4]));
                        ((f64::from(rs[0]) - clb) / 0.375, (clb - pol) / 0.50)
                    }
                    _ => {
                        let e = f64::midpoint(f64::from(rs[0]), f64::from(rs[1]));
                        let clb = f64::midpoint(f64::from(rs[2]), f64::from(rs[3]));
                        let pol = f64::midpoint(f64::from(rs[4]), f64::from(rs[5]));
                        ((e - clb) / 0.40, (clb - pol) / 0.40)
                    }
                };
                sum.ec.push(ec);
                sum.cp.push(cp);
            }
            skill_results.push((name, sum));
        }

        let base_k = &skill_results[0].1;
        eprintln!("\n=== PART 2: SKILL (EC/MIX) CALIBRATION (20 diverse v10 configs x 12-15g each) ===");
        for (name, s) in &skill_results {
            let n = cfgs.len() as f64;
            let mean_ec = s.ec.iter().sum::<f64>() / n;
            let mean_cp = s.cp.iter().sum::<f64>() / n;
            let dec = s.ec.iter().zip(&base_k.ec).map(|(a, b)| a - b).sum::<f64>() / n;
            let dcp = s.cp.iter().zip(&base_k.cp).map(|(a, b)| a - b).sum::<f64>() / n;
            let rho_ec = spearman_rho(&base_k.ec, &s.ec);
            let rho_cp = spearman_rho(&base_k.cp, &s.cp);
            eprintln!(
                "  {name:14} | {:.2}s ({:.2}x) | leaves={:7} ({:.2}x) | mean_EC={:.3} ({:+.3}) mean_CP={:.3} ({:+.3}) | rho_EC={:.4} rho_CP={:.4}",
                s.sec,
                base_k.sec / s.sec.max(1e-6),
                s.leaves,
                (base_k.leaves as f64) / (s.leaves.max(1) as f64),
                mean_ec,
                dec,
                mean_cp,
                dcp,
                rho_ec,
                rho_cp,
            );
        }

        let _ = cfgs[0].label;
        drop(pool);
        drop(server);
    }
}
