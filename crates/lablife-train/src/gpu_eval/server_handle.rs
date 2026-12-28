use super::fiber_eval::LocalBankEval;
use super::pool::{GpuStreamingPool, StreamingQueue, run_streaming_worker_loop, run_worker_event_driven};
use super::protocol::{
    GPU_B_BUCKETS_K4, GPU_B_BUCKETS_K64, GPU_K_BUCKETS, GpuEvalStats, LeafItem, NUM_K_BUCKETS,
    ServerMsg, SharedMetrics, StagingBuffers, WorkerSubmission,
};
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use super::protocol::{PackedF16Slab, WorkerPackedF16Submission};
use super::server_burn::sticky_server_loop;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use super::server_metal::native_metal_server_loop_multi;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use crate::metal_eval::{MetalFastNetEngine, MetalLeafInput};
use crate::model::{FastNet, LabyrinthNet, LabyrinthNetConfig};
use burn::prelude::*;
use burn::tensor::FloatDType;
use core::future::Future;
use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use lablife_ai::mcts::EvalOutput;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::{self, JoinHandle};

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
        assert!(
            !fast_nets.is_empty(),
            "GpuEvalServer requires at least one model"
        );
        assert!(
            fast_nets.len() <= 16,
            "GpuEvalServer supports up to 16 concurrent models"
        );
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if let Some(native) = Self::try_spawn_native_metal_fp16_multi(fast_nets) {
            return native;
        }
        assert_eq!(
            fast_nets.len(),
            1,
            "multi-model GpuEvalServer ({} models) requires native Metal FP16 backend",
            fast_nets.len()
        );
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

        GpuStreamingPool::from_parts(shared, handles)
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
