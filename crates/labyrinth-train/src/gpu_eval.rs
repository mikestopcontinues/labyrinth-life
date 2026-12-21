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
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

// Empirically optimal M2 Max Metal f16 shapes (Burn 0.22.1 fusion + autotune):
// Avoids CubeCL's catastrophic B<=128 kernel cliff and eliminates tiny-bucket fragmentation.
// Just 4 static shapes -> fast startup warmup and >120k-170k evals/sec in FP16!
pub const GPU_K_BUCKETS: [usize; 2] = [4, 64];
pub const GPU_B_BUCKETS: [usize; 2] = [256, 512];
pub const GPU_MAX_BATCH: usize = 512;
const GPU_DISPATCH_IMMEDIATE: usize = 416;
const GPU_COALESCE_US: u64 = 200;

#[inline]
fn k_bucket_index(k: usize) -> usize {
    usize::from(k > GPU_K_BUCKETS[0])
}

#[inline]
fn pad_batch_size(actual: usize) -> usize {
    for &b in &GPU_B_BUCKETS {
        if actual <= b {
            return b;
        }
    }
    GPU_MAX_BATCH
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
    /// When `Some(kb)`, all items in this submission belong to bucket `kb` (zero cross-bucket HOL!).
    forced_kb: Option<usize>,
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
    t0: Instant,
    combined_t: Tensor<2>,
    batch: Vec<QueuedLeaf>,
}

#[derive(Debug, Default)]
pub struct GpuEvalStats {
    pub total_leaves: u64,
    pub total_dispatches: u64,
    pub total_gpu_us: u64,
    pub k_bucket_leaves: [u64; 2],
    pub k_bucket_dispatches: [u64; 2],
}

struct SharedMetrics {
    total_leaves: AtomicU64,
    total_dispatches: AtomicU64,
    total_gpu_us: AtomicU64,
    k_bucket_leaves: [AtomicU64; 2],
    k_bucket_dispatches: [AtomicU64; 2],
}

impl Default for SharedMetrics {
    fn default() -> Self {
        Self {
            total_leaves: AtomicU64::new(0),
            total_dispatches: AtomicU64::new(0),
            total_gpu_us: AtomicU64::new(0),
            k_bucket_leaves: [AtomicU64::new(0), AtomicU64::new(0)],
            k_bucket_dispatches: [AtomicU64::new(0), AtomicU64::new(0)],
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
    fn new() -> Self {
        Self {
            states: vec![0.0f32; GPU_MAX_BATCH * STATE_DIM],
            actions: vec![0.0f32; GPU_MAX_BATCH * GPU_K_BUCKETS[1] * ACTION_DIM],
            action_mask: vec![0.0f32; GPU_MAX_BATCH * GPU_K_BUCKETS[1]],
            player_mask: vec![0.0f32; GPU_MAX_BATCH * MAX_PLAYERS],
        }
    }
}

/// Dedicated Burn Metal `f16` (or configurable dtype) batched inference server with:
/// - 1-deep async GPU flight pipelining (overlaps staging/enqueue of batch t+1 with Metal execution of t)
/// - Single `Tensor::cat` readback (1 GPU->CPU sync per batch instead of 2)
/// - Decoupled per-K-bucket worker submissions (zero cross-bucket head-of-line blocking)
/// - Worker-side `softmax_in_place` and owned zero-copy leaf handoff
pub struct GpuEvalServer {
    tx: Option<mpsc::Sender<ServerMsg>>,
    metrics: Arc<SharedMetrics>,
    handle: Option<JoinHandle<()>>,
}

impl GpuEvalServer {
    pub fn spawn(fast_net: &FastNet) -> Self {
        Self::spawn_with_dtype(fast_net, LabyrinthNetConfig::new(), FloatDType::F16)
    }

    pub fn spawn_f32(fast_net: &FastNet) -> Self {
        Self::spawn_with_dtype(fast_net, LabyrinthNetConfig::new(), FloatDType::F32)
    }

    pub fn spawn_with_config(fast_net: &FastNet, cfg: LabyrinthNetConfig) -> Self {
        Self::spawn_with_dtype(fast_net, cfg, FloatDType::F16)
    }

    pub fn spawn_with_dtype(
        fast_net: &FastNet,
        cfg: LabyrinthNetConfig,
        dtype: FloatDType,
    ) -> Self {
        let fast_clone = fast_net.clone();
        let (tx, rx) = mpsc::channel::<ServerMsg>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<()>(1);
        let metrics = Arc::new(SharedMetrics::default());
        let metrics_srv = Arc::clone(&metrics);

        let handle = thread::Builder::new()
            .name("labyrinth-gpu-eval".to_string())
            .spawn(move || {
                let device = Device::default();
                let model = LabyrinthNet::new(&cfg, &device)
                    .load_from_fast_net_dtype(&fast_clone, &device, dtype);
                let mut staging = [StagingBuffers::new(), StagingBuffers::new()];

                // Pre-warm all 4 static (B_pad, K_pad) shapes once at startup so Burn Fusion +
                // CubeCL autotune kernels are compiled and cached before measurements begin.
                for &k_pad in &GPU_K_BUCKETS {
                    for &b_pad in &GPU_B_BUCKETS {
                        let s_len = b_pad * STATE_DIM;
                        let a_len = b_pad * k_pad * ACTION_DIM;
                        let am_len = b_pad * k_pad;
                        let pm_len = b_pad * MAX_PLAYERS;
                        staging[0].states[..s_len].fill(0.0);
                        staging[0].actions[..a_len].fill(0.0);
                        staging[0].action_mask[..am_len].fill(0.0);
                        staging[0].player_mask[..pm_len].fill(0.0);
                        for i in 0..b_pad {
                            staging[0].action_mask[i * k_pad] = 1.0;
                            staging[0].player_mask[i * MAX_PLAYERS] = 1.0;
                        }
                        let s_t = Tensor::<1>::from_floats(&staging[0].states[..s_len], &device)
                            .reshape([b_pad, STATE_DIM])
                            .cast(dtype);
                        let a_t = Tensor::<1>::from_floats(&staging[0].actions[..a_len], &device)
                            .reshape([b_pad, k_pad, ACTION_DIM])
                            .cast(dtype);
                        let am_t =
                            Tensor::<1>::from_floats(&staging[0].action_mask[..am_len], &device)
                                .reshape([b_pad, k_pad])
                                .cast(dtype);
                        let pm_t =
                            Tensor::<1>::from_floats(&staging[0].player_mask[..pm_len], &device)
                                .reshape([b_pad, MAX_PLAYERS])
                                .cast(dtype);
                        let (v_t, l_t) = model.forward_values_and_logits(s_t, a_t, am_t, pm_t);
                        let combined = Tensor::cat(vec![v_t, l_t], 1).cast(FloatDType::F32);
                        let _ = combined.into_data();
                    }
                }
                let _ = ready_tx.send(());

                server_loop(&rx, &model, &device, dtype, &mut staging, &metrics_srv);
            })
            .expect("spawn labyrinth-gpu-eval thread");

        ready_rx.recv().expect("gpu server warmup failed");

        Self {
            tx: Some(tx),
            metrics,
            handle: Some(handle),
        }
    }

    pub fn stats(&self) -> GpuEvalStats {
        GpuEvalStats {
            total_leaves: self.metrics.total_leaves.load(Ordering::Relaxed),
            total_dispatches: self.metrics.total_dispatches.load(Ordering::Relaxed),
            total_gpu_us: self.metrics.total_gpu_us.load(Ordering::Relaxed),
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
        self.metrics.total_gpu_us.store(0, Ordering::Relaxed);
        for i in 0..2 {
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
                forced_kb: None,
                items,
                reply_tx,
            }))
            .expect("send to gpu server");
        let raw = reply_rx.recv().expect("gpu server reply");
        raw.outputs
            .into_iter()
            .map(|(ego_v, logits)| {
                let priors = softmax_in_place(&logits);
                (ego_v, logits, priors)
            })
            .collect()
    }

    /// Runs `jobs` concurrently across `num_workers` pinned CPU threads, each driving a decoupled
    /// event-driven pool of `2 * fibers_per_bank` cooperative game fibers so `K=4` and `K=64`
    /// batches complete independently with zero cross-bucket head-of-line blocking!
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

        thread::scope(|scope| {
            for _ in 0..workers {
                let tx = server_tx.clone();
                let next_ref = &next_idx;
                let out_ref = &out_slots;
                let make_ref = &make_fiber;
                scope.spawn(move || {
                    run_worker_event_driven(jobs, next_ref, out_ref, fibers_per_worker, &tx, make_ref);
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

fn enqueue_submission(
    sub: WorkerSubmission,
    subs: &mut Vec<Option<ActiveSubmission>>,
    free_ids: &mut Vec<usize>,
    queues: &mut [VecDeque<QueuedLeaf>; 2],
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
        let kb = sub.forced_kb.unwrap_or_else(|| k_bucket_index(item.actions.len()));
        queues[kb].push_back(QueuedLeaf {
            sub_id,
            local_idx,
            item,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn launch_bucket(
    kb: usize,
    queues: &mut [VecDeque<QueuedLeaf>; 2],
    model: &LabyrinthNet,
    device: &Device,
    dtype: FloatDType,
    staging: &mut StagingBuffers,
) -> Option<PendingGpuBatch> {
    let actual_b = queues[kb].len().min(GPU_MAX_BATCH);
    if actual_b == 0 {
        return None;
    }
    let b_pad = pad_batch_size(actual_b);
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
        let Some(ql) = queues[kb].pop_front() else {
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

    // Valid dummy masks for padding rows so softmax never sees all -1e4 -> NaN
    for i in actual_b..b_pad {
        staging.action_mask[i * k_pad] = 1.0;
        staging.player_mask[i * MAX_PLAYERS] = 1.0;
    }

    let t0 = Instant::now();
    let s_t = Tensor::<1>::from_floats(&staging.states[..s_len], device)
        .reshape([b_pad, STATE_DIM])
        .cast(dtype);
    let a_t = Tensor::<1>::from_floats(&staging.actions[..a_len], device)
        .reshape([b_pad, k_pad, ACTION_DIM])
        .cast(dtype);
    let am_t = Tensor::<1>::from_floats(&staging.action_mask[..am_len], device)
        .reshape([b_pad, k_pad])
        .cast(dtype);
    let pm_t = Tensor::<1>::from_floats(&staging.player_mask[..pm_len], device)
        .reshape([b_pad, MAX_PLAYERS])
        .cast(dtype);

    let (v_t, l_t) = model.forward_values_and_logits(s_t, a_t, am_t, pm_t);
    // Single combined tensor readback (1 GPU->CPU sync per batch!)
    let combined_t = Tensor::cat(vec![v_t, l_t], 1).cast(FloatDType::F32);

    Some(PendingGpuBatch {
        kb,
        k_pad,
        actual_b,
        t0,
        combined_t,
        batch,
    })
}

fn finish_in_flight(
    pending: PendingGpuBatch,
    subs: &mut [Option<ActiveSubmission>],
    free_ids: &mut Vec<usize>,
    metrics: &SharedMetrics,
) {
    let flat = pending
        .combined_t
        .into_data()
        .try_to_vec::<f32>()
        .expect("gpu combined f32");
    let gpu_us = pending.t0.elapsed().as_micros() as u64;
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

fn pick_bucket(queues: &[VecDeque<QueuedLeaf>; 2], stale_rounds: [u8; 2]) -> Option<usize> {
    for kb in 0..2 {
        if !queues[kb].is_empty() && stale_rounds[kb] >= 3 {
            return Some(kb);
        }
    }
    if queues[0].len() >= queues[1].len() && !queues[0].is_empty() {
        Some(0)
    } else if !queues[1].is_empty() {
        Some(1)
    } else {
        None
    }
}

fn server_loop(
    rx: &mpsc::Receiver<ServerMsg>,
    model: &LabyrinthNet,
    device: &Device,
    dtype: FloatDType,
    staging: &mut [StagingBuffers; 2],
    metrics: &SharedMetrics,
) {
    let mut queues: [VecDeque<QueuedLeaf>; 2] = [
        VecDeque::with_capacity(2048),
        VecDeque::with_capacity(2048),
    ];
    let mut stale_rounds = [0u8; 2];
    let mut subs: Vec<Option<ActiveSubmission>> = Vec::with_capacity(256);
    let mut free_ids: Vec<usize> = Vec::with_capacity(256);
    let mut shutting_down = false;
    let mut in_flight: Option<PendingGpuBatch> = None;
    let mut stage_idx: usize = 0;

    loop {
        // Drain all immediately queued submissions without blocking
        while let Ok(msg) = rx.try_recv() {
            match msg {
                ServerMsg::Submit(sub) => {
                    enqueue_submission(sub, &mut subs, &mut free_ids, &mut queues);
                }
                ServerMsg::Shutdown => {
                    shutting_down = true;
                }
            }
        }

        let max_len = queues.iter().map(VecDeque::len).max().unwrap_or(0);

        // If a batch is in flight and we don't have another big batch ready to overlap,
        // flush in_flight immediately so workers wake up with zero added latency!
        if max_len < GPU_DISPATCH_IMMEDIATE
            && let Some(prev) = in_flight.take()
        {
            finish_in_flight(prev, &mut subs, &mut free_ids, metrics);
            continue;
        }

        let total_queued: usize = queues.iter().map(VecDeque::len).sum();
        if total_queued == 0 {
            if let Some(prev) = in_flight.take() {
                finish_in_flight(prev, &mut subs, &mut free_ids, metrics);
                continue;
            }
            if shutting_down {
                break;
            }
            match rx.recv() {
                Ok(ServerMsg::Submit(sub)) => {
                    enqueue_submission(sub, &mut subs, &mut free_ids, &mut queues);
                }
                Ok(ServerMsg::Shutdown) | Err(_) => break,
            }
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    ServerMsg::Submit(sub) => {
                        enqueue_submission(sub, &mut subs, &mut free_ids, &mut queues);
                    }
                    ServerMsg::Shutdown => shutting_down = true,
                }
            }
        }

        // Short adaptive coalesce window (200us) only when idle and below immediate threshold
        let max_len = queues.iter().map(VecDeque::len).max().unwrap_or(0);
        if in_flight.is_none() && max_len < GPU_DISPATCH_IMMEDIATE && !shutting_down {
            let deadline = Instant::now() + Duration::from_micros(GPU_COALESCE_US);
            while queues.iter().map(VecDeque::len).max().unwrap_or(0) < GPU_DISPATCH_IMMEDIATE {
                let rem = deadline.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    break;
                }
                match rx.recv_timeout(rem) {
                    Ok(ServerMsg::Submit(sub)) => {
                        enqueue_submission(sub, &mut subs, &mut free_ids, &mut queues);
                        while let Ok(msg) = rx.try_recv() {
                            match msg {
                                ServerMsg::Submit(s2) => {
                                    enqueue_submission(s2, &mut subs, &mut free_ids, &mut queues);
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
        }

        if let Some(kb) = pick_bucket(&queues, stale_rounds) {
            // Launch batch t+1 onto Metal BEFORE awaiting batch t's readback (1-deep GPU overlap!)
            let next_batch = launch_bucket(
                kb,
                &mut queues,
                model,
                device,
                dtype,
                &mut staging[stage_idx],
            );
            stage_idx ^= 1;
            stale_rounds[kb] = 0;
            let other = 1 - kb;
            if queues[other].is_empty() {
                stale_rounds[other] = 0;
            } else {
                stale_rounds[other] = stale_rounds[other].saturating_add(1);
            }
            if let Some(prev) = in_flight.take() {
                finish_in_flight(prev, &mut subs, &mut free_ids, metrics);
            }
            in_flight = next_batch;
        } else if let Some(prev) = in_flight.take() {
            finish_in_flight(prev, &mut subs, &mut free_ids, metrics);
        }
    }

    if let Some(prev) = in_flight.take() {
        finish_in_flight(prev, &mut subs, &mut free_ids, metrics);
    }
}

// ================================================================================================
// Single-threaded per-worker decoupled event-driven cooperative fiber pool (zero locks, zero tokio!)
// ================================================================================================

struct PendingWaiter {
    fiber_slot: usize,
    start: usize,
    end: usize,
}

struct BankCollector {
    current_slot: usize,
    pending_items: [Vec<LeafItem>; 2],
    pending_waiters: [Vec<PendingWaiter>; 2],
    ready_outputs: Vec<Option<Vec<EvalOutput>>>,
}

impl BankCollector {
    fn new(num_slots: usize) -> Self {
        Self {
            current_slot: 0,
            pending_items: [Vec::with_capacity(256), Vec::with_capacity(512)],
            pending_waiters: [Vec::with_capacity(128), Vec::with_capacity(256)],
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
        if items.is_empty() {
            return Poll::Ready(Vec::new());
        }
        // Assign the fiber's entire batch to the max K-bucket needed by its leaves so each fiber
        // wakes up on ONE single bucket dispatch (zero cross-bucket HOL blocking!).
        let kb = items
            .iter()
            .map(|it| k_bucket_index(it.actions.len()))
            .max()
            .unwrap_or(0);
        let slot = col.current_slot;
        let start = col.pending_items[kb].len();
        col.pending_items[kb].extend(items);
        let end = col.pending_items[kb].len();
        col.pending_waiters[kb].push(PendingWaiter {
            fiber_slot: slot,
            start,
            end,
        });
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

fn run_worker_event_driven<'a, J, Out, F, Fut>(
    jobs: &'a [J],
    next_idx: &AtomicUsize,
    out_slots: &[std::sync::Mutex<Option<Out>>],
    num_fibers: usize,
    server_tx: &mpsc::Sender<ServerMsg>,
    make_fiber: &'a F,
) where
    F: Fn(&'a J, LocalBankEval) -> Fut,
    Fut: Future<Output = Out> + 'a,
{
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
    let mut in_flight_waiters: Vec<Option<Vec<PendingWaiter>>> = Vec::with_capacity(32);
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
                    Poll::Pending => break,
                    Poll::Ready(out) => {
                        *out_slots[job_idx]
                            .lock()
                            .expect("gpu job slot mutex not poisoned") = Some(out);
                        fibers[slot] = None;
                        if !spawn_into_slot(&mut fibers, &collector, slot) {
                            break;
                        }
                    }
                }
            }
        }

        // 2. Submit newly parked leaves per K-bucket (independent wakeups!)
        for kb in 0..2 {
            let (items, waiters) = {
                let mut col = collector.borrow_mut();
                if col.pending_items[kb].is_empty() {
                    continue;
                }
                (
                    std::mem::take(&mut col.pending_items[kb]),
                    std::mem::take(&mut col.pending_waiters[kb]),
                )
            };
            let tag = if let Some(t) = free_tags.pop() {
                in_flight_waiters[t] = Some(waiters);
                t
            } else {
                let t = in_flight_waiters.len();
                in_flight_waiters.push(Some(waiters));
                t
            };
            in_flight_count += 1;
            server_tx
                .send(ServerMsg::Submit(WorkerSubmission {
                    tag,
                    forced_kb: Some(kb),
                    items,
                    reply_tx: reply_tx.clone(),
                }))
                .expect("gpu server submit");
        }

        if in_flight_count == 0 {
            break;
        }

        // 3. Wait for whichever bucket finishes first, plus drain any other ready replies
        let first = reply_rx.recv().expect("gpu reply");
        let mut replies = vec![first];
        while let Ok(more) = reply_rx.try_recv() {
            replies.push(more);
        }

        let mut col = collector.borrow_mut();
        for reply in replies {
            in_flight_count -= 1;
            let waiters = in_flight_waiters[reply.tag]
                .take()
                .expect("waiters for tag");
            free_tags.push(reply.tag);
            let mut raw_iter: Vec<Option<RawEvalOutput>> =
                reply.outputs.into_iter().map(Some).collect();
            for w in waiters {
                let mut out_vec = Vec::with_capacity(w.end - w.start);
                for slot_out in &mut raw_iter[w.start..w.end] {
                    let (ego_v, logits) = slot_out.take().expect("raw output");
                    let priors = softmax_in_place(&logits);
                    out_vec.push((ego_v, logits, priors));
                }
                col.ready_outputs[w.fiber_slot] = Some(out_vec);
                ready_slots.push(w.fiber_slot);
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
        let server = GpuEvalServer::spawn(&net);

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
}
