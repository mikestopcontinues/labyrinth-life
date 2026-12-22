#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use crate::metal_eval::{METAL_MAX_B, METAL_MAX_T, MetalFastNetEngine, MetalInFlight, MetalLeafInput};
use crate::model::{FastNet, LabyrinthNet, LabyrinthNetConfig};
use burn::prelude::*;
use burn::tensor::FloatDType;
use core::cell::RefCell;
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use labyrinth_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use labyrinth_ai::mcts::{AsyncLeafEvaluator, EvalOutput};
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

#[inline]
fn softmax_in_place(logits: &[f32]) -> Vec<f32> {
    let k = logits.len();
    if k == 0 {
        return Vec::new();
    }
    let mut max_l = f32::NEG_INFINITY;
    for &l in logits {
        if l > max_l {
            max_l = l;
        }
    }
    let mut priors = Vec::with_capacity(k);
    let mut sum = 0.0f32;
    for &l in logits {
        let e = (l - max_l).exp();
        priors.push(e);
        sum += e;
    }
    let inv = 1.0 / sum.max(1e-12);
    for p in &mut priors {
        *p *= inv;
    }
    priors
}

/// Raw GPU output per leaf: `(ego_v, raw_logits)` — `softmax_in_place` runs on worker CPU threads!
type RawEvalOutput = ([f32; MAX_PLAYERS], Vec<f32>);

struct LeafItem {
    state: [f32; STATE_DIM],
    actions: Vec<[f32; ACTION_DIM]>,
    player_count: usize,
}

struct WorkerReply {
    tag: usize,
    outputs: Vec<RawEvalOutput>,
}

struct WorkerSubmission {
    tag: usize,
    items: Vec<LeafItem>,
    reply_tx: mpsc::Sender<WorkerReply>,
}

enum ServerMsg {
    Submit(WorkerSubmission),
    Shutdown,
}

struct ActiveSubmission {
    tag: usize,
    remaining: usize,
    results: Vec<Option<RawEvalOutput>>,
    reply_tx: Option<mpsc::Sender<WorkerReply>>,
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
    backend_label: &'static str,
}

impl GpuEvalServer {
    pub fn spawn(fast_net: &FastNet) -> Self {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            if let Some(native) = Self::try_spawn_native_metal_fp16(fast_net) {
                return native;
            }
        }
        Self::spawn_with_dtype(fast_net, &LabyrinthNetConfig::new(), FloatDType::F32)
    }

    #[must_use]
    pub const fn backend_label(&self) -> &'static str {
        self.backend_label
    }

    /// Native Apple Silicon Metal FP16 Packed-Token inference server (`objc2-metal`):
    /// - Zero Burn/wgpu overhead, ~100ms startup (vs ~43s Burn warmup)
    /// - Zero K-bucket padding or switching: all leaves pack tightly into `[T, 128]`
    /// - Double-buffered ping-pong `MTLStorageModeShared` slots overlapping CPU pack/reply with GPU execution!
    ///
    /// Returns `None` gracefully if no Metal device is available (e.g., headless VM).
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pub fn try_spawn_native_metal_fp16(fast_net: &FastNet) -> Option<Self> {
        let fast_clone = fast_net.clone();
        let (tx, rx) = mpsc::channel::<ServerMsg>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<bool>(1);
        let metrics = Arc::new(SharedMetrics::default());
        let metrics_srv = Arc::clone(&metrics);

        let handle = thread::Builder::new()
            .name("labyrinth-metal-fp16-eval".to_string())
            .spawn(move || {
                let Some(engine) = MetalFastNetEngine::try_new(&fast_clone) else {
                    let _ = ready_tx.send(false);
                    return;
                };
                // One tiny warmup dispatch to prime Apple Silicon GPU clocks & command queue
                let dummy_state = [0.0f32; STATE_DIM];
                let dummy_act = [[0.0f32; ACTION_DIM]; 4];
                let _ = engine.eval_batch(&[MetalLeafInput {
                    state: &dummy_state,
                    actions: &dummy_act,
                    player_count: 2,
                }]);
                let _ = ready_tx.send(true);
                native_metal_server_loop(&rx, &engine, &metrics_srv);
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
        if states.is_empty() {
            return Vec::new();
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
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .as_ref()
            .expect("server alive")
            .send(ServerMsg::Submit(WorkerSubmission {
                tag: 0,
                items,
                reply_tx,
            }))
            .expect("send to gpu server");
        let reply = reply_rx.recv().expect("gpu server reply");
        reply
            .outputs
            .into_iter()
            .map(|(ego_v, logits)| {
                let priors = softmax_in_place(&logits);
                (ego_v, logits, priors)
            })
            .collect()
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
        for wi in 0..workers {
            let tx = server_tx.clone();
            let q = Arc::clone(&shared);
            let m = Arc::clone(&metrics);
            let mf = Arc::clone(&make_arc);
            let h = thread::Builder::new()
                .name(format!("labyrinth-gpu-worker-{wi}"))
                .spawn(move || {
                    run_streaming_worker_loop(&q, workers, fpw, unified_packed, &tx, &m, mf.as_ref());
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
            outputs: Vec::new(),
        });
        return;
    }
    let active = ActiveSubmission {
        tag: sub.tag,
        remaining: count,
        results: (0..count).map(|_| None).collect(),
        reply_tx: Some(sub.reply_tx),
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
                    outputs,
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
                                ServerMsg::Shutdown => shutting_down = true,
                            }
                        }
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
const METAL_DISPATCH_MAX_T: usize = 32_768;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const METAL_IMMEDIATE_B: usize = 1024;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const METAL_OVERLAP_MIN_B: usize = 512;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const METAL_COALESCE_US: u64 = 600;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
struct PendingMetalBatch {
    slot_idx: usize,
    inflight: MetalInFlight,
    routes: Vec<(usize, usize)>,
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn enqueue_submission_unified(
    sub: WorkerSubmission,
    subs: &mut Vec<Option<ActiveSubmission>>,
    free_ids: &mut Vec<usize>,
    queue: &mut VecDeque<QueuedLeaf>,
) {
    let count = sub.items.len();
    if count == 0 {
        let _ = sub.reply_tx.send(WorkerReply {
            tag: sub.tag,
            outputs: Vec::new(),
        });
        return;
    }
    let active = ActiveSubmission {
        tag: sub.tag,
        remaining: count,
        results: (0..count).map(|_| None).collect(),
        reply_tx: Some(sub.reply_tx),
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
        queue.push_back(QueuedLeaf {
            sub_id,
            local_idx,
            item,
        });
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn pop_metal_batch(queue: &mut VecDeque<QueuedLeaf>) -> Vec<QueuedLeaf> {
    let max_b = METAL_DISPATCH_MAX_B.min(METAL_MAX_B);
    let max_t = METAL_DISPATCH_MAX_T.min(METAL_MAX_T);
    let mut batch = Vec::with_capacity(queue.len().min(max_b));
    let mut t_acc = 0usize;
    while batch.len() < max_b {
        let Some(front) = queue.front() else {
            break;
        };
        let k = front.item.actions.len();
        if !batch.is_empty() && t_acc + k > max_t {
            break;
        }
        if let Some(ql) = queue.pop_front() {
            t_acc += k;
            batch.push(ql);
        }
    }
    batch
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn submit_metal_batch(
    engine: &MetalFastNetEngine,
    slot_idx: usize,
    batch: Vec<QueuedLeaf>,
    metrics: &SharedMetrics,
) -> PendingMetalBatch {
    let t_pack = Instant::now();
    let inputs: Vec<MetalLeafInput<'_>> = batch
        .iter()
        .map(|ql| MetalLeafInput {
            state: &ql.item.state,
            actions: &ql.item.actions,
            player_count: ql.item.player_count,
        })
        .collect();
    let inflight = engine.submit_slot(slot_idx, &inputs);
    let routes: Vec<(usize, usize)> = batch
        .iter()
        .map(|ql| (ql.sub_id, ql.local_idx))
        .collect();
    drop(inputs);
    drop(batch);
    metrics
        .total_pack_us
        .fetch_add(t_pack.elapsed().as_micros() as u64, Ordering::Relaxed);
    PendingMetalBatch {
        slot_idx,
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
    // Measure pure blocking GPU wait (never double-counting overlapped next-slot CPU packing!)
    let t_wait = Instant::now();
    let outputs = engine.finish_slot(pending.inflight);
    let gpu_us = t_wait.elapsed().as_micros() as u64;
    let b_len = pending.routes.len() as u64;
    metrics.total_leaves.fetch_add(b_len, Ordering::Relaxed);
    metrics.total_dispatches.fetch_add(1, Ordering::Relaxed);
    metrics.total_gpu_us.fetch_add(gpu_us, Ordering::Relaxed);
    metrics.k_bucket_leaves[0].fetch_add(b_len, Ordering::Relaxed);
    metrics.k_bucket_dispatches[0].fetch_add(1, Ordering::Relaxed);

    for ((sub_id, local_idx), (ego_v, raw_logits)) in pending.routes.into_iter().zip(outputs) {
        let slot = subs[sub_id].as_mut().expect("active submission");
        slot.results[local_idx] = Some((ego_v, raw_logits));
        slot.remaining -= 1;
        if slot.remaining == 0 {
            let done = subs[sub_id].take().expect("active submission");
            free_ids.push(sub_id);
            let done_outputs: Vec<RawEvalOutput> = done
                .results
                .into_iter()
                .map(|r| r.expect("filled result"))
                .collect();
            if let Some(reply_tx) = done.reply_tx {
                let _ = reply_tx.send(WorkerReply {
                    tag: done.tag,
                    outputs: done_outputs,
                });
            }
        }
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn native_metal_server_loop(
    rx: &mpsc::Receiver<ServerMsg>,
    engine: &MetalFastNetEngine,
    metrics: &SharedMetrics,
) {
    let _alive_guard = ServerAliveGuard(metrics);
    let mut queue: VecDeque<QueuedLeaf> = VecDeque::with_capacity(4096);
    let mut subs: Vec<Option<ActiveSubmission>> = Vec::with_capacity(512);
    let mut free_ids: Vec<usize> = Vec::with_capacity(512);
    let mut shutting_down = false;
    let mut in_flight: Option<PendingMetalBatch> = None;

    let ready_immediate = |q_len: usize| -> bool {
        if q_len >= METAL_IMMEDIATE_B {
            return true;
        }
        let live = metrics.active_fibers.load(Ordering::Relaxed);
        live > 0 && q_len >= (live.saturating_mul(3) / 4).max(1)
    };

    loop {
        while let Ok(msg) = rx.try_recv() {
            match msg {
                ServerMsg::Submit(sub) => {
                    enqueue_submission_unified(sub, &mut subs, &mut free_ids, &mut queue);
                }
                ServerMsg::Shutdown => {
                    shutting_down = true;
                }
            }
        }

        if queue.is_empty() {
            if let Some(prev) = in_flight.take() {
                finish_metal_batch(engine, prev, &mut subs, &mut free_ids, metrics);
                continue;
            }
            if shutting_down {
                break;
            }
            let tw = Instant::now();
            match rx.recv() {
                Ok(ServerMsg::Submit(sub)) => {
                    metrics
                        .total_wait_us
                        .fetch_add(tw.elapsed().as_micros() as u64, Ordering::Relaxed);
                    enqueue_submission_unified(sub, &mut subs, &mut free_ids, &mut queue);
                }
                Ok(ServerMsg::Shutdown) => {
                    shutting_down = true;
                }
                Err(_) => break,
            }
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    ServerMsg::Submit(sub) => {
                        enqueue_submission_unified(sub, &mut subs, &mut free_ids, &mut queue);
                    }
                    ServerMsg::Shutdown => shutting_down = true,
                }
            }
            if shutting_down && queue.is_empty() {
                break;
            }
        }

        if let Some(prev) = in_flight.take() {
            // Double-buffered overlap: if enough work is already queued, commit the opposite
            // Metal slot BEFORE waiting on `prev` so GPU never goes idle between batches!
            let live = metrics.active_fibers.load(Ordering::Relaxed);
            let overlap_thresh = METAL_OVERLAP_MIN_B.min((live / 3).max(1));
            if queue.len() >= overlap_thresh || shutting_down {
                let next_slot = 1 - prev.slot_idx;
                let batch = pop_metal_batch(&mut queue);
                let next_pending = submit_metal_batch(engine, next_slot, batch, metrics);
                finish_metal_batch(engine, prev, &mut subs, &mut free_ids, metrics);
                in_flight = Some(next_pending);
            } else {
                // Low-queue latency path: finish `prev` immediately so workers wake up & submit more leaves!
                finish_metal_batch(engine, prev, &mut subs, &mut free_ids, metrics);
            }
            continue;
        }

        // No batch currently in flight: briefly coalesce incoming leaves, then launch slot 0.
        if !ready_immediate(queue.len()) && !shutting_down {
            let tw = Instant::now();
            let deadline = tw + Duration::from_micros(METAL_COALESCE_US);
            while !ready_immediate(queue.len()) {
                let rem = deadline.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    break;
                }
                match rx.recv_timeout(rem) {
                    Ok(ServerMsg::Submit(sub)) => {
                        enqueue_submission_unified(sub, &mut subs, &mut free_ids, &mut queue);
                        while let Ok(msg) = rx.try_recv() {
                            match msg {
                                ServerMsg::Submit(s2) => {
                                    enqueue_submission_unified(
                                        s2,
                                        &mut subs,
                                        &mut free_ids,
                                        &mut queue,
                                    );
                                }
                                ServerMsg::Shutdown => shutting_down = true,
                            }
                        }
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

        if !queue.is_empty() {
            let batch = pop_metal_batch(&mut queue);
            in_flight = Some(submit_metal_batch(engine, 0, batch, metrics));
        }
    }

    if let Some(prev) = in_flight.take() {
        finish_metal_batch(engine, prev, &mut subs, &mut free_ids, metrics);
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
                    outputs,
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
    pending_items: [Vec<LeafItem>; NUM_K_BUCKETS],
    pending_refs: [Vec<PendingLeafRef>; NUM_K_BUCKETS],
    fiber_slots: Vec<Option<FiberEvalSlot>>,
    ready_outputs: Vec<Option<Vec<EvalOutput>>>,
}

impl BankCollector {
    fn new(num_slots: usize) -> Self {
        Self {
            current_slot: 0,
            pending_items: [Vec::with_capacity(256), Vec::with_capacity(256)],
            pending_refs: [Vec::with_capacity(256), Vec::with_capacity(256)],
            fiber_slots: (0..num_slots).map(|_| None).collect(),
            ready_outputs: (0..num_slots).map(|_| None).collect(),
        }
    }
}

#[derive(Clone)]
pub struct LocalBankEval {
    collector: Rc<RefCell<BankCollector>>,
}

struct BankEvalFuture {
    collector: Rc<RefCell<BankCollector>>,
    parked_slot: Option<usize>,
    pending_items: Vec<LeafItem>,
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
        let items = std::mem::take(&mut this.pending_items);
        let count = items.len();
        if count == 0 {
            return Poll::Ready(Vec::new());
        }
        // Route EVERY individual leaf to its exact K-bucket (`[4, 24, 64]`) so small K<=4
        // leaves never pay K=64 padding even inside mixed virtual-loss MCTS batches!
        let slot = col.current_slot;
        col.fiber_slots[slot] = Some(FiberEvalSlot {
            remaining: count,
            results: (0..count).map(|_| None).collect(),
        });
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
            parked_slot: None,
            pending_items: items,
        }
    }

    fn eval_batch_owned(
        &self,
        states: Vec<[f32; STATE_DIM]>,
        actions: Vec<Vec<[f32; ACTION_DIM]>>,
        player_count: usize,
    ) -> impl Future<Output = Vec<EvalOutput>> + '_ {
        let items: Vec<LeafItem> = states
            .into_iter()
            .zip(actions)
            .map(|(state, actions)| LeafItem {
                state,
                actions,
                player_count,
            })
            .collect();
        BankEvalFuture {
            collector: Rc::clone(&self.collector),
            parked_slot: None,
            pending_items: items,
        }
    }
}

fn noop_waker() -> Waker {
    fn no_op(_: *const ()) {}
    fn clone_noop(p: *const ()) -> RawWaker {
        RawWaker::new(p, &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone_noop, no_op, no_op, no_op);
    unsafe { Waker::from_raw(RawWaker::new(core::ptr::null(), &VTABLE)) }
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
    if unified_packed {
        let (items, refs) = {
            let mut col = collector.borrow_mut();
            let mut items = std::mem::take(&mut col.pending_items[0]);
            let mut refs = std::mem::take(&mut col.pending_refs[0]);
            items.append(&mut col.pending_items[1]);
            refs.append(&mut col.pending_refs[1]);
            (items, refs)
        };
        if items.is_empty() {
            return true;
        }
        let tag = if let Some(t) = free_tags.pop() {
            in_flight_refs[t] = Some(refs);
            t
        } else {
            let t = in_flight_refs.len();
            in_flight_refs.push(Some(refs));
            t
        };
        *in_flight_count += 1;
        server_tx
            .send(ServerMsg::Submit(WorkerSubmission {
                tag,
                items,
                reply_tx: reply_tx.clone(),
            }))
            .is_ok()
    } else {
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
}

#[allow(clippy::too_many_arguments)]
fn run_worker_event_driven<'a, J, Out, F, Fut>(
    jobs: &'a [J],
    next_idx: &AtomicUsize,
    out_slots: &[std::sync::Mutex<Option<Out>>],
    num_fibers: usize,
    unified_packed: bool,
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
    let collector = Rc::new(RefCell::new(BankCollector::new(num_fibers)));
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
                        let pending_len = {
                            let col = collector.borrow();
                            col.pending_items[0].len() + col.pending_items[1].len()
                        };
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
            in_flight_count -= 1;
            let refs = in_flight_refs[reply.tag]
                .take()
                .expect("leaf refs for tag");
            free_tags.push(reply.tag);
            for (lref, (ego_v, logits)) in refs.into_iter().zip(reply.outputs) {
                let priors = softmax_in_place(&logits);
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
            }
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
    let collector = Rc::new(RefCell::new(BankCollector::new(num_fibers)));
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
                    let pending_len = {
                        let col = collector.borrow();
                        col.pending_items[0].len() + col.pending_items[1].len()
                    };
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
            in_flight_count -= 1;
            let refs = in_flight_refs[reply.tag]
                .take()
                .expect("leaf refs for tag");
            free_tags.push(reply.tag);
            for (lref, (ego_v, logits)) in refs.into_iter().zip(reply.outputs) {
                let priors = softmax_in_place(&logits);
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
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use labyrinth_ai::encoder::{encode_actions, encode_state, get_candidate_actions};
    use labyrinth_rules::engine::{apply_action_mut, create_game};
    use labyrinth_rules::types::RulesetConfig;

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
                if matches!(st.phase, labyrinth_rules::types::GamePhase::GameOver { .. }) {
                    break;
                }
                let cands = get_candidate_actions(&st, &mut rng);
                if cands.len() >= 2 && step % 5 == 0 && states.len() < 48 {
                    states.push(encode_state(&st));
                    actions_owned.push(encode_actions(&st, &cands));
                }
                let (ns, r) = labyrinth_deck::next_rng(rng);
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
        use labyrinth_rules::types::{HazardMoveMode, TurnOrderMode};

        let bytes = std::fs::read("../../apps/playtest/public/models/alphazero-generalist-v9.laz")
            .expect("read alphazero-generalist-v9.laz");
        let net = FastNet::from_bytes(&bytes).expect("decode v9.laz");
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
        use labyrinth_rules::types::{HazardMoveMode, TurnOrderMode};

        let bytes = std::fs::read("../../apps/playtest/public/models/alphazero-generalist-v9.laz")
            .expect("read alphazero-generalist-v9.laz");
        let net = FastNet::from_bytes(&bytes).expect("decode v9.laz");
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
}
