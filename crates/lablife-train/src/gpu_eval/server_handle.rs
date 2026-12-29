use super::backend::{BatchEvalBackend, run_backend_loop};
use super::fiber_eval::LocalBankEval;
use super::pool::{
    GpuStreamingPool, StreamingQueue, run_streaming_worker_loop, run_worker_event_driven,
};
use super::protocol::{GpuEvalStats, LeafItem, NUM_K_BUCKETS, ServerMsg, SharedMetrics};
#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
use super::protocol::{PackedF16Slab, WorkerPackedF16Submission};
#[cfg(feature = "metal-train")]
use super::server_burn::BurnMetalBackend;
#[cfg(not(feature = "metal-train"))]
use super::server_cpu::CpuFastNetBackend;
#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
use super::server_metal::MetalFp16Backend;
#[cfg(feature = "metal-train")]
use crate::model::LabyrinthNetConfig;
use anyhow::{Context, Result, anyhow, bail};
#[cfg(feature = "metal-train")]
use burn::tensor::FloatDType;
use core::future::Future;
use lablife_ai::encoder::{ACTION_DIM, STATE_DIM};
use lablife_ai::fast_net::FastNet;
use lablife_ai::mcts::EvalOutput;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, mpsc};
use std::thread::{self, JoinHandle};

#[derive(Clone, Copy)]
struct BackendSpawnSpec {
    thread_name: &'static str,
    backend_label: &'static str,
    unified_packed: bool,
    num_models: usize,
}

/// Dedicated batched inference server backed by any [`BatchEvalBackend`] adapter:
/// - Under `--features metal-train` on Apple Silicon: `MetalFp16Backend` (up to 16 models)
///   or `BurnMetalBackend` F32/F16 sticky K-bucket server.
/// - Without `--features metal-train`: `CpuFastNetBackend` multi-model `FastNet` server.
pub struct GpuEvalServer {
    tx: Option<mpsc::Sender<ServerMsg>>,
    metrics: Arc<SharedMetrics>,
    handle: Option<JoinHandle<()>>,
    unified_packed: bool,
    num_models: usize,
    backend_label: &'static str,
}

impl GpuEvalServer {
    pub fn spawn(fast_net: &FastNet) -> Result<Self> {
        Self::spawn_multi(&[fast_net])
    }

    /// Spawns a multi-model inference server holding `fast_nets` (`1..=16` models) behind one
    /// unified dispatch queue. Workers select models via `LocalBankEval::with_model(model_id)`.
    pub fn spawn_multi(fast_nets: &[&FastNet]) -> Result<Self> {
        if fast_nets.is_empty() {
            bail!("GpuEvalServer requires at least one model");
        }
        if fast_nets.len() > 16 {
            bail!(
                "GpuEvalServer supports up to 16 concurrent models (got {})",
                fast_nets.len()
            );
        }
        #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
        if let Some(native) = Self::try_spawn_native_metal_fp16_multi(fast_nets)? {
            return Ok(native);
        }
        #[cfg(feature = "metal-train")]
        {
            if fast_nets.len() != 1 {
                bail!(
                    "multi-model GpuEvalServer ({} models) requires native Metal FP16 backend",
                    fast_nets.len()
                );
            }
            Self::spawn_with_dtype(fast_nets[0], &LabyrinthNetConfig::new(), FloatDType::F32)
        }
        #[cfg(not(feature = "metal-train"))]
        {
            let fast_clones: Vec<FastNet> = fast_nets.iter().map(|n| (*n).clone()).collect();
            let spec = BackendSpawnSpec {
                thread_name: "labyrinth-cpu-eval",
                backend_label: "CPU FastNet Batched",
                unified_packed: false,
                num_models: fast_clones.len(),
            };
            Self::spawn_backend(spec, move || Ok(Some(CpuFastNetBackend::new(fast_clones))))?
                .ok_or_else(|| anyhow!("CPU FastNet backend unexpectedly declined initialization"))
        }
    }

    fn spawn_backend<B>(
        spec: BackendSpawnSpec,
        init: impl FnOnce() -> Result<Option<B>> + Send + 'static,
    ) -> Result<Option<Self>>
    where
        B: BatchEvalBackend<Msg = ServerMsg>,
    {
        let (tx, rx) = mpsc::channel::<ServerMsg>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<bool, String>>(1);
        let metrics = Arc::new(SharedMetrics::default());
        let metrics_srv = Arc::clone(&metrics);
        let thread_name = spec.thread_name;

        let handle = thread::Builder::new()
            .name(thread_name.to_string())
            .spawn(move || {
                let mut backend = match init() {
                    Ok(Some(b)) => b,
                    Ok(None) => {
                        let _ = ready_tx.send(Ok(false));
                        return;
                    }
                    Err(err) => {
                        let _ = ready_tx.send(Err(format!("{err:#}")));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(true));
                run_backend_loop(&rx, &mut backend, &metrics_srv);
            })
            .with_context(|| format!("spawn {thread_name} thread"))?;

        match ready_rx.recv() {
            Ok(Ok(true)) => Ok(Some(Self {
                tx: Some(tx),
                metrics,
                handle: Some(handle),
                unified_packed: spec.unified_packed,
                num_models: spec.num_models,
                backend_label: spec.backend_label,
            })),
            Ok(Ok(false)) => {
                let _ = handle.join();
                Ok(None)
            }
            Ok(Err(msg)) => {
                let _ = handle.join();
                bail!("{msg}")
            }
            Err(err) => {
                let _ = handle.join();
                bail!("{thread_name} exited before warmup completed: {err}")
            }
        }
    }

    #[must_use]
    pub const fn backend_label(&self) -> &'static str {
        self.backend_label
    }

    #[must_use]
    pub const fn num_models(&self) -> usize {
        self.num_models
    }

    /// Native Apple Silicon Metal FP16 Packed-Token inference server (`objc2-metal`).
    ///
    /// Returns `Ok(None)` gracefully if no Metal device is available (e.g., headless VM).
    #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
    pub fn try_spawn_native_metal_fp16(fast_net: &FastNet) -> Result<Option<Self>> {
        Self::try_spawn_native_metal_fp16_multi(&[fast_net])
    }

    #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
    pub fn try_spawn_native_metal_fp16_multi(fast_nets: &[&FastNet]) -> Result<Option<Self>> {
        let fast_clones: Vec<FastNet> = fast_nets.iter().map(|n| (*n).clone()).collect();
        let spec = BackendSpawnSpec {
            thread_name: "labyrinth-metal-fp16-eval",
            backend_label: "Native Metal FP16 Packed-Token",
            unified_packed: true,
            num_models: fast_clones.len(),
        };
        Self::spawn_backend(spec, move || MetalFp16Backend::try_new_multi(&fast_clones))
    }

    #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
    pub fn spawn_native_metal_fp16(fast_net: &FastNet) -> Result<Self> {
        Self::try_spawn_native_metal_fp16(fast_net)?
            .ok_or_else(|| anyhow!("no Apple Silicon Metal GPU device found"))
    }

    #[cfg(feature = "metal-train")]
    pub fn spawn_f32(fast_net: &FastNet) -> Result<Self> {
        Self::spawn_with_dtype(fast_net, &LabyrinthNetConfig::new(), FloatDType::F32)
    }

    #[cfg(feature = "metal-train")]
    pub fn spawn_f16(fast_net: &FastNet) -> Result<Self> {
        Self::spawn_with_dtype(fast_net, &LabyrinthNetConfig::new(), FloatDType::F16)
    }

    #[cfg(feature = "metal-train")]
    pub fn spawn_with_config(fast_net: &FastNet, cfg: &LabyrinthNetConfig) -> Result<Self> {
        Self::spawn_with_dtype(fast_net, cfg, FloatDType::F32)
    }

    #[cfg(feature = "metal-train")]
    pub fn spawn_with_dtype(
        fast_net: &FastNet,
        cfg: &LabyrinthNetConfig,
        dtype: FloatDType,
    ) -> Result<Self> {
        let fast_clone = fast_net.clone();
        let cfg_clone = cfg.clone();
        let spec = BackendSpawnSpec {
            thread_name: "labyrinth-gpu-eval",
            backend_label: if dtype == FloatDType::F32 {
                "Burn Metal F32"
            } else {
                "Burn Metal F16"
            },
            unified_packed: false,
            num_models: 1,
        };
        Self::spawn_backend(spec, move || {
            Ok(Some(BurnMetalBackend::new(fast_clone, &cfg_clone, dtype)))
        })?
        .ok_or_else(|| anyhow!("Burn Metal backend unexpectedly declined initialization"))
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
    ) -> Result<Vec<EvalOutput>> {
        if states.len() != actions.len() {
            bail!(
                "eval_batch_blocking states/actions length mismatch: {} != {}",
                states.len(),
                actions.len()
            );
        }
        if states.is_empty() {
            return Ok(Vec::new());
        }
        let server_tx = self
            .tx
            .as_ref()
            .ok_or_else(|| anyhow!("eval server shut down"))?;
        let (reply_tx, reply_rx) = mpsc::channel();
        #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
        if self.unified_packed {
            let est_tokens: usize = actions.iter().map(|a| a.len()).sum();
            let mut slab = PackedF16Slab::with_capacity(states.len(), est_tokens);
            for (s, a) in states.iter().zip(actions.iter()) {
                slab.push_leaf(s, a, player_count);
            }
            server_tx
                .send(ServerMsg::SubmitPackedF16(WorkerPackedF16Submission {
                    tag: 0,
                    model_id: 0,
                    slab,
                    reply_tx,
                }))
                .map_err(|_| anyhow!("send packed f16 to gpu server failed"))?;
            let reply = reply_rx.recv().context("receive gpu server reply")?;
            return Ok(reply.payload.into_eval_outputs());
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
        server_tx
            .send(ServerMsg::Submit(super::protocol::WorkerSubmission {
                tag: 0,
                model_id: 0,
                items,
                reply_tx,
            }))
            .map_err(|_| anyhow!("send batch to eval server failed"))?;
        let reply = reply_rx.recv().context("receive eval server reply")?;
        Ok(reply.payload.into_eval_outputs())
    }

    /// Spawns a persistent worker pool of `num_workers` OS threads, each multiplexing
    /// `fibers_per_worker` cooperative game fibers against this `GpuEvalServer`.
    pub fn spawn_streaming_pool<J, Out, F, Fut>(
        &self,
        num_workers: usize,
        fibers_per_worker: usize,
        make_fiber: F,
    ) -> Result<GpuStreamingPool<J, Out>>
    where
        J: Send + 'static,
        Out: Send + 'static,
        F: Fn(J, LocalBankEval) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Out> + 'static,
    {
        let workers = num_workers.max(1);
        let fpw = fibers_per_worker.max(1);
        let server_tx = self
            .tx
            .as_ref()
            .ok_or_else(|| anyhow!("eval server shut down"))?
            .clone();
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
                .with_context(|| format!("spawn streaming eval worker {wi}"))?;
            handles.push(h);
        }

        Ok(GpuStreamingPool::from_parts(shared, handles))
    }

    /// Runs `jobs` concurrently across `num_workers` pinned CPU threads, each driving a decoupled
    /// event-driven pool of `2 * fibers_per_bank` cooperative game fibers!
    pub fn run_jobs_batched<J, Out, F, Fut>(
        &self,
        jobs: &[J],
        num_workers: usize,
        fibers_per_bank: usize,
        make_fiber: F,
    ) -> Result<Vec<Out>>
    where
        J: Sync,
        Out: Send,
        F: Fn(&J, LocalBankEval) -> Fut + Sync,
        Fut: Future<Output = Out>,
    {
        let total = jobs.len();
        if total == 0 {
            return Ok(Vec::new());
        }
        let workers = num_workers.max(1).min(total);
        let fibers_per_worker = (2 * fibers_per_bank).min(total.div_ceil(workers)).max(1);
        let next_idx = AtomicUsize::new(0);
        let out_slots: Vec<std::sync::Mutex<Option<Out>>> =
            (0..total).map(|_| std::sync::Mutex::new(None)).collect();
        let server_tx = self
            .tx
            .as_ref()
            .ok_or_else(|| anyhow!("eval server shut down"))?;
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
            .enumerate()
            .map(|(idx, m)| {
                m.into_inner()
                    .unwrap_or_else(PoisonError::into_inner)
                    .ok_or_else(|| anyhow!("batched eval job {idx} aborted before completion"))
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
