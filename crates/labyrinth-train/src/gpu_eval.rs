use crate::model::{FastNet, LabyrinthNet, LabyrinthNetConfig};
use burn::prelude::*;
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

// Empirically optimal M2 Max Metal f32 shapes (Burn 0.22.1 fusion + autotune):
// Avoids CubeCL's catastrophic B<=128 kernel cliff (where K=64 B=64 took 10.09ms vs 4.89ms for B=256!)
// and eliminates K<=16 tiny-bucket fragmentation (only 5% of leaves).
// Just 4 static shapes -> ~7s startup warmup and >100,000 evals/sec sustained!
pub const GPU_K_BUCKETS: [usize; 2] = [4, 64];
pub const GPU_B_BUCKETS: [usize; 2] = [256, 512];
pub const GPU_MAX_BATCH: usize = 512;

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

struct LeafItem {
    state: [f32; STATE_DIM],
    actions: Vec<[f32; ACTION_DIM]>,
    player_count: usize,
}

struct WorkerSubmission {
    items: Vec<LeafItem>,
    reply_tx: mpsc::SyncSender<Vec<EvalOutput>>,
}

enum ServerMsg {
    Submit(WorkerSubmission),
    Shutdown,
}

struct ActiveSubmission {
    remaining: usize,
    results: Vec<Option<EvalOutput>>,
    reply_tx: Option<mpsc::SyncSender<Vec<EvalOutput>>>,
}

struct QueuedLeaf {
    sub_id: usize,
    local_idx: usize,
    item: LeafItem,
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

/// Dedicated Burn Metal `f32` batched inference server.
/// Pre-warms 15 static `(B_pad, K_pad)` shapes (`B ∈ {32,64,128,256,512}` × `K ∈ {4,16,64}`)
/// so Metal fusion/autotune caches stay hot and every batch runs at peak GPU utilization.
pub struct GpuEvalServer {
    tx: Option<mpsc::Sender<ServerMsg>>,
    metrics: Arc<SharedMetrics>,
    handle: Option<JoinHandle<()>>,
}

impl GpuEvalServer {
    pub fn spawn(fast_net: &FastNet) -> Self {
        let cfg = LabyrinthNetConfig::new();
        Self::spawn_with_config(fast_net, cfg)
    }

    pub fn spawn_with_config(fast_net: &FastNet, cfg: LabyrinthNetConfig) -> Self {
        let fast_clone = fast_net.clone();
        let (tx, rx) = mpsc::channel::<ServerMsg>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<()>(1);
        let metrics = Arc::new(SharedMetrics::default());
        let metrics_srv = Arc::clone(&metrics);

        let handle = thread::Builder::new()
            .name("labyrinth-gpu-eval".to_string())
            .spawn(move || {
                let device = Device::default();
                let model = LabyrinthNet::new(&cfg, &device).load_from_fast_net(&fast_clone, &device);
                let mut staging = StagingBuffers::new();

                // Pre-warm all 15 static (B_pad, K_pad) shapes once at startup so Burn Fusion +
                // CubeCL autotune kernels are compiled and cached before measurements begin.
                for &k_pad in &GPU_K_BUCKETS {
                    for &b_pad in &GPU_B_BUCKETS {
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
                        let s_t = Tensor::<1>::from_floats(&staging.states[..s_len], &device)
                            .reshape([b_pad, STATE_DIM]);
                        let a_t = Tensor::<1>::from_floats(&staging.actions[..a_len], &device)
                            .reshape([b_pad, k_pad, ACTION_DIM]);
                        let am_t =
                            Tensor::<1>::from_floats(&staging.action_mask[..am_len], &device)
                                .reshape([b_pad, k_pad]);
                        let pm_t =
                            Tensor::<1>::from_floats(&staging.player_mask[..pm_len], &device)
                                .reshape([b_pad, MAX_PLAYERS]);
                        let (v_t, l_t) = model.forward_values_and_logits(s_t, a_t, am_t, pm_t);
                        let _ = v_t.into_data();
                        let _ = l_t.into_data();
                    }
                }
                let _ = ready_tx.send(());

                server_loop(&rx, &model, &device, &mut staging, &metrics_srv);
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
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.tx
            .as_ref()
            .expect("server alive")
            .send(ServerMsg::Submit(WorkerSubmission { items, reply_tx }))
            .expect("send to gpu server");
        reply_rx.recv().expect("gpu server reply")
    }

    /// Runs `jobs` concurrently across `num_workers` pinned CPU threads, each driving 2 banks of
    /// `fibers_per_bank` cooperative game fibers (`num_workers * 2 * fibers_per_bank` concurrent
    /// games in flight) for continuous, zero-barrier CPU/GPU double-buffering!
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
        // Clamp fibers_per_bank to the available work per worker bank so small jobs (< 2*W*fpb)
        // distribute evenly across all worker threads and both banks stay double-buffered!
        let fpb = fibers_per_bank
            .min(total.div_ceil(2 * workers))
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
                    run_worker_double_buffered(jobs, next_ref, out_ref, fpb, &tx, make_ref);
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
        let _ = sub.reply_tx.send(Vec::new());
        return;
    }
    let active = ActiveSubmission {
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
fn dispatch_bucket(
    kb: usize,
    queues: &mut [VecDeque<QueuedLeaf>; 2],
    subs: &mut [Option<ActiveSubmission>],
    free_ids: &mut Vec<usize>,
    model: &LabyrinthNet,
    device: &Device,
    staging: &mut StagingBuffers,
    metrics: &SharedMetrics,
) {
    let actual_b = queues[kb].len().min(GPU_MAX_BATCH);
    if actual_b == 0 {
        return;
    }
    let b_pad = pad_batch_size(actual_b);
    let k_pad = GPU_K_BUCKETS[kb];

    let s_len = b_pad * STATE_DIM;
    let a_len = b_pad * k_pad * ACTION_DIM;
    let am_len = b_pad * k_pad;
    let pm_len = b_pad * MAX_PLAYERS;

    staging.states[..s_len].fill(0.0);
    // Note: staging.actions is initialized to 0.0 once and only holds finite values; masked-out
    // slots (j >= k or padding rows >= actual_b) have action_mask = 0.0 and are never read.
    // Skipping a 14.7 MB memset on K=64, B=512 saves substantial unified-memory bandwidth!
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

    // Valid dummy masks for padding rows so softmax never sees all -1e9 -> NaN
    for i in actual_b..b_pad {
        staging.action_mask[i * k_pad] = 1.0;
        staging.player_mask[i * MAX_PLAYERS] = 1.0;
    }

    let t0 = Instant::now();
    let s_t = Tensor::<1>::from_floats(&staging.states[..s_len], device).reshape([b_pad, STATE_DIM]);
    let a_t = Tensor::<1>::from_floats(&staging.actions[..a_len], device)
        .reshape([b_pad, k_pad, ACTION_DIM]);
    let am_t = Tensor::<1>::from_floats(&staging.action_mask[..am_len], device)
        .reshape([b_pad, k_pad]);
    let pm_t = Tensor::<1>::from_floats(&staging.player_mask[..pm_len], device)
        .reshape([b_pad, MAX_PLAYERS]);

    let (v_t, l_t) = model.forward_values_and_logits(s_t, a_t, am_t, pm_t);
    let v_flat = v_t.into_data().try_to_vec::<f32>().expect("gpu v_probs f32");
    let l_flat = l_t.into_data().try_to_vec::<f32>().expect("gpu logits f32");
    let gpu_us = t0.elapsed().as_micros() as u64;

    metrics
        .total_leaves
        .fetch_add(actual_b as u64, Ordering::Relaxed);
    metrics.total_dispatches.fetch_add(1, Ordering::Relaxed);
    metrics.total_gpu_us.fetch_add(gpu_us, Ordering::Relaxed);
    metrics.k_bucket_leaves[kb].fetch_add(actual_b as u64, Ordering::Relaxed);
    metrics.k_bucket_dispatches[kb].fetch_add(1, Ordering::Relaxed);

    for (i, ql) in batch.into_iter().enumerate() {
        let v_off = i * MAX_PLAYERS;
        let mut ego_v = [0.0f32; MAX_PLAYERS];
        ego_v.copy_from_slice(&v_flat[v_off..v_off + MAX_PLAYERS]);

        let k = ql.item.actions.len().min(k_pad);
        let (raw_logits, priors) = if k == 0 {
            (Vec::new(), Vec::new())
        } else {
            let l_off = i * k_pad;
            let raw = l_flat[l_off..l_off + k].to_vec();
            let p = softmax_in_place(&raw);
            (raw, p)
        };

        let slot = subs[ql.sub_id].as_mut().expect("active submission");
        slot.results[ql.local_idx] = Some((ego_v, raw_logits, priors));
        slot.remaining -= 1;
        if slot.remaining == 0 {
            let done = subs[ql.sub_id].take().expect("active submission");
            free_ids.push(ql.sub_id);
            let out: Vec<EvalOutput> = done
                .results
                .into_iter()
                .map(|r| r.expect("filled result"))
                .collect();
            if let Some(reply_tx) = done.reply_tx {
                let _ = reply_tx.send(out);
            }
        }
    }
}

fn server_loop(
    rx: &mpsc::Receiver<ServerMsg>,
    model: &LabyrinthNet,
    device: &Device,
    staging: &mut StagingBuffers,
    metrics: &SharedMetrics,
) {
    let mut queues: [VecDeque<QueuedLeaf>; 2] = [
        VecDeque::with_capacity(2048),
        VecDeque::with_capacity(2048),
    ];
    let mut stale_rounds = [0u8; 2];
    let mut subs: Vec<Option<ActiveSubmission>> = Vec::with_capacity(128);
    let mut free_ids: Vec<usize> = Vec::with_capacity(128);
    let mut shutting_down = false;

    loop {
        let total_queued: usize = queues.iter().map(VecDeque::len).sum();
        if total_queued == 0 {
            if shutting_down {
                break;
            }
            match rx.recv() {
                Ok(ServerMsg::Submit(sub)) => {
                    enqueue_submission(sub, &mut subs, &mut free_ids, &mut queues);
                }
                Ok(ServerMsg::Shutdown) | Err(_) => break,
            }
        }

        // Drain all immediately queued submissions without waiting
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

        // Coalesce peer worker banks up to 1.0ms until a bucket reaches >= 512 leaves (full B=512),
        // or dispatch immediately with 0 wait once >= 512 is already queued!
        let max_len = queues.iter().map(VecDeque::len).max().unwrap_or(0);
        if max_len < GPU_MAX_BATCH && !shutting_down {
            let deadline = Instant::now() + Duration::from_micros(1000);
            while queues.iter().map(VecDeque::len).max().unwrap_or(0) < GPU_MAX_BATCH {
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

        // Pick bucket to dispatch: prevent starvation via stale_rounds >= 3, else largest bucket first.
        let mut chosen_kb: Option<usize> = None;
        for kb in 0..2 {
            if !queues[kb].is_empty() && stale_rounds[kb] >= 3 {
                chosen_kb = Some(kb);
                break;
            }
        }
        if chosen_kb.is_none() {
            chosen_kb = if queues[0].len() >= queues[1].len() && !queues[0].is_empty() {
                Some(0)
            } else if !queues[1].is_empty() {
                Some(1)
            } else {
                None
            };
        }

        if let Some(kb) = chosen_kb {
            dispatch_bucket(
                kb,
                &mut queues,
                &mut subs,
                &mut free_ids,
                model,
                device,
                staging,
                metrics,
            );
            stale_rounds[kb] = 0;
            let other = 1 - kb;
            if queues[other].is_empty() {
                stale_rounds[other] = 0;
            } else {
                stale_rounds[other] = stale_rounds[other].saturating_add(1);
            }
        }
    }
}

// ================================================================================================
// Single-threaded per-bank cooperative fiber evaluator (zero locks, zero tokio!)
// ================================================================================================

struct BankCollector {
    pending: Vec<LeafItem>,
    completed: Vec<Option<EvalOutput>>,
}

impl BankCollector {
    fn new() -> Self {
        Self {
            pending: Vec::with_capacity(128),
            completed: Vec::with_capacity(128),
        }
    }
}

/// Cloneable handle passed to each game fiber inside a worker bank.
#[derive(Clone)]
pub struct LocalBankEval {
    collector: Rc<RefCell<BankCollector>>,
}

struct BankEvalFuture {
    collector: Rc<RefCell<BankCollector>>,
    range: Option<(usize, usize)>,
    pending_items: Vec<LeafItem>,
}

impl Future for BankEvalFuture {
    type Output = Vec<EvalOutput>;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        if let Some((start, end)) = this.range {
            let mut col = this.collector.borrow_mut();
            let mut out = Vec::with_capacity(end - start);
            for slot in &mut col.completed[start..end] {
                out.push(slot.take().expect("bank eval result populated"));
            }
            Poll::Ready(out)
        } else {
            if this.pending_items.is_empty() {
                return Poll::Ready(Vec::new());
            }
            let mut col = this.collector.borrow_mut();
            let start = col.pending.len();
            col.pending.append(&mut this.pending_items);
            let end = col.pending.len();
            this.range = Some((start, end));
            Poll::Pending
        }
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
            range: None,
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

struct FiberBank<'a, Out> {
    collector: Rc<RefCell<BankCollector>>,
    fibers: Vec<FiberSlot<'a, Out>>,
    in_flight: Option<mpsc::Receiver<Vec<EvalOutput>>>,
    active_count: usize,
}

impl<Out> FiberBank<'_, Out> {
    fn new(capacity: usize) -> Self {
        let mut fibers = Vec::with_capacity(capacity);
        for _ in 0..capacity {
            fibers.push(None);
        }
        Self {
            collector: Rc::new(RefCell::new(BankCollector::new())),
            fibers,
            in_flight: None,
            active_count: 0,
        }
    }
}

fn run_worker_double_buffered<'a, J, Out, F, Fut>(
    jobs: &'a [J],
    next_idx: &AtomicUsize,
    out_slots: &[std::sync::Mutex<Option<Out>>],
    fibers_per_bank: usize,
    server_tx: &mpsc::Sender<ServerMsg>,
    make_fiber: &'a F,
) where
    F: Fn(&'a J, LocalBankEval) -> Fut,
    Fut: Future<Output = Out> + 'a,
{
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let mut banks = [
        FiberBank::<'a, Out>::new(fibers_per_bank),
        FiberBank::<'a, Out>::new(fibers_per_bank),
    ];

    let spawn_into_slot = |bank: &mut FiberBank<'a, Out>, slot: usize| -> bool {
        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
        if idx >= jobs.len() {
            return false;
        }
        let eval = LocalBankEval {
            collector: Rc::clone(&bank.collector),
        };
        let fut = Box::pin(make_fiber(&jobs[idx], eval));
        bank.fibers[slot] = Some((idx, fut));
        bank.active_count += 1;
        true
    };

    // Interleave initial seeding by slot across both banks so even small job counts keep both banks active
    for slot in 0..fibers_per_bank {
        let mut any = false;
        for bank in &mut banks {
            if spawn_into_slot(bank, slot) {
                any = true;
            }
        }
        if !any {
            break;
        }
    }

    while banks[0].active_count > 0 || banks[1].active_count > 0 {
        for bank in &mut banks {
            if bank.active_count == 0 {
                continue;
            }
            // Wait for this bank's previous GPU batch (overlapped with the other bank's CPU step!)
            if let Some(rx) = bank.in_flight.take() {
                let res = rx.recv().expect("gpu reply");
                let mut col = bank.collector.borrow_mut();
                col.completed.clear();
                col.completed.extend(res.into_iter().map(Some));
            }

            // Step every active fiber in this bank until it either parks at its next GPU eval or finishes
            for slot in 0..bank.fibers.len() {
                loop {
                    let Some((job_idx, ref mut fut)) = bank.fibers[slot] else {
                        break;
                    };
                    match fut.as_mut().poll(&mut cx) {
                        Poll::Pending => break,
                        Poll::Ready(out) => {
                            *out_slots[job_idx]
                                .lock()
                                .expect("gpu job slot mutex not poisoned") = Some(out);
                            bank.fibers[slot] = None;
                            bank.active_count -= 1;
                            if !spawn_into_slot(bank, slot) {
                                break;
                            }
                        }
                    }
                }
            }

            // Submit all newly parked leaves from this bank in ONE bulk message
            let items = {
                let mut col = bank.collector.borrow_mut();
                col.completed.clear();
                std::mem::take(&mut col.pending)
            };
            if !items.is_empty() {
                let (reply_tx, reply_rx) = mpsc::sync_channel(1);
                server_tx
                    .send(ServerMsg::Submit(WorkerSubmission { items, reply_tx }))
                    .expect("gpu server submit");
                bank.in_flight = Some(reply_rx);
            }
        }
    }
}
