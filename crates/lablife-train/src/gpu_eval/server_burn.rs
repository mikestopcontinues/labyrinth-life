use super::backend::{BatchEvalBackend, ServerContext};
use super::protocol::{
    ActiveSubmission, CPU_STRAGGLER_MAX_B, CPU_STRAGGLER_MAX_FIBERS, GPU_B_BUCKETS_K4,
    GPU_B_BUCKETS_K64, GPU_COALESCE_US, GPU_DISPATCH_IMMEDIATE_BY_KB, GPU_K_BUCKETS,
    GPU_MAX_BATCH_BY_KB, MAX_STICKY_STREAK, NUM_K_BUCKETS, QueuedLeaf, RawEvalOutput, ReplyPayload,
    ServerMsg, StagingBuffers, WorkerReply, WorkerSubmission, k_bucket_index,
    pad_batch_size_for_kb,
};
use crate::model::{LabyrinthNet, LabyrinthNetConfig};
use anyhow::Result;
use burn::prelude::*;
use burn::tensor::FloatDType;
use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use lablife_ai::fast_net::FastNet;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

struct PendingGpuBatch {
    kb: usize,
    k_pad: usize,
    actual_b: usize,
    combined_t: Tensor<2>,
    batch: Vec<QueuedLeaf>,
}

/// Burn Metal F32/F16 sticky K-bucket backend with CPU straggler fallback.
pub(super) struct BurnMetalBackend {
    model: LabyrinthNet,
    fast_net: FastNet,
    device: Device,
    dtype: FloatDType,
    stagings: [StagingBuffers; NUM_K_BUCKETS],
    queues: [VecDeque<QueuedLeaf>; NUM_K_BUCKETS],
    active_kb: usize,
    streak: u8,
}

impl BurnMetalBackend {
    pub(super) fn new(fast_net: FastNet, cfg: &LabyrinthNetConfig, dtype: FloatDType) -> Self {
        let device = Device::default();
        let model =
            LabyrinthNet::new(cfg, &device).load_from_fast_net_dtype(&fast_net, &device, dtype);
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
                let mut s_t = Tensor::<1>::from_floats(&staging.states[..s_len], &device)
                    .reshape([b_pad, STATE_DIM]);
                let mut a_t = Tensor::<1>::from_floats(&staging.actions[..a_len], &device)
                    .reshape([b_pad, k_pad, ACTION_DIM]);
                let mut am_t = Tensor::<1>::from_floats(&staging.action_mask[..am_len], &device)
                    .reshape([b_pad, k_pad]);
                let mut pm_t = Tensor::<1>::from_floats(&staging.player_mask[..pm_len], &device)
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

        Self {
            model,
            fast_net,
            device,
            dtype,
            stagings,
            queues: [VecDeque::with_capacity(4096), VecDeque::with_capacity(2048)],
            active_kb: 0,
            streak: 0,
        }
    }

    fn enqueue_submission(
        &mut self,
        sub: WorkerSubmission,
        ctx: &mut ServerContext<'_, ActiveSubmission>,
    ) {
        let count = sub.items.len();
        if count == 0 {
            let _ = sub.reply_tx.send(WorkerReply {
                tag: sub.tag,
                payload: ReplyPayload::Vec(Vec::new()),
                #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
                recycled_slab: None,
            });
            return;
        }
        let sub_id = ctx.register(ActiveSubmission {
            tag: sub.tag,
            remaining: count,
            results: (0..count).map(|_| None).collect(),
            reply_tx: Some(sub.reply_tx),
            #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
            recycled_slab: None,
        });
        for (local_idx, item) in sub.items.into_iter().enumerate() {
            let kb = k_bucket_index(item.actions.len());
            self.queues[kb].push_back(QueuedLeaf {
                sub_id,
                local_idx,
                item,
            });
        }
    }

    fn dispatch_single_bucket(&mut self, kb: usize, ctx: &mut ServerContext<'_, ActiveSubmission>) {
        let queue = &mut self.queues[kb];
        let actual_b = queue.len().min(GPU_MAX_BATCH_BY_KB[kb]);
        if actual_b == 0 {
            return;
        }
        let staging = &mut self.stagings[kb];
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
            crate::trainer_guards::pack_row_actions_and_zero_tail(
                &mut staging.actions[a_row_off..a_row_off + k_pad * ACTION_DIM],
                &mut staging.action_mask[am_row_off..am_row_off + k_pad],
                &ql.item.actions,
            );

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
        staging.actions[actual_b * k_pad * ACTION_DIM..a_len].fill(0.0);
        ctx.metrics
            .total_pack_us
            .fetch_add(t_pack.elapsed().as_micros() as u64, Ordering::Relaxed);

        let t_enq = Instant::now();
        let mut s_t = Tensor::<1>::from_floats(&staging.states[..s_len], &self.device)
            .reshape([b_pad, STATE_DIM]);
        let mut a_t = Tensor::<1>::from_floats(&staging.actions[..a_len], &self.device)
            .reshape([b_pad, k_pad, ACTION_DIM]);
        let mut am_t = Tensor::<1>::from_floats(&staging.action_mask[..am_len], &self.device)
            .reshape([b_pad, k_pad]);
        let mut pm_t = Tensor::<1>::from_floats(&staging.player_mask[..pm_len], &self.device)
            .reshape([b_pad, MAX_PLAYERS]);
        if self.dtype != FloatDType::F32 {
            s_t = s_t.cast(self.dtype);
            a_t = a_t.cast(self.dtype);
            am_t = am_t.cast(self.dtype);
            pm_t = pm_t.cast(self.dtype);
        }

        let (v_t, l_t) = self.model.forward_values_and_logits(s_t, a_t, am_t, pm_t);
        let combined_t = if self.dtype == FloatDType::F32 {
            Tensor::cat(vec![v_t, l_t], 1)
        } else {
            Tensor::cat(vec![v_t, l_t], 1).cast(FloatDType::F32)
        };
        ctx.metrics
            .total_stage_us
            .fetch_add(t_enq.elapsed().as_micros() as u64, Ordering::Relaxed);

        finish_in_flight(
            PendingGpuBatch {
                kb,
                k_pad,
                actual_b,
                combined_t,
                batch,
            },
            ctx,
        );
    }

    fn dispatch_cpu_stragglers(
        &mut self,
        kb: usize,
        ctx: &mut ServerContext<'_, ActiveSubmission>,
    ) {
        let queue = &mut self.queues[kb];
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
        ctx.metrics
            .total_leaves
            .fetch_add(batch.len() as u64, Ordering::Relaxed);
        ctx.metrics.total_dispatches.fetch_add(1, Ordering::Relaxed);
        ctx.metrics.k_bucket_leaves[kb].fetch_add(batch.len() as u64, Ordering::Relaxed);
        ctx.metrics.k_bucket_dispatches[kb].fetch_add(1, Ordering::Relaxed);

        for ql in batch {
            let (ego_v, raw_logits, _) = self.fast_net.evaluate_with_logits(
                &ql.item.state,
                &ql.item.actions,
                ql.item.player_count.clamp(1, MAX_PLAYERS),
            );
            record_and_maybe_reply(ctx, ql.sub_id, ql.local_idx, (ego_v, raw_logits));
        }
        ctx.metrics
            .total_gpu_us
            .fetch_add(t0.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
}

fn record_and_maybe_reply(
    ctx: &mut ServerContext<'_, ActiveSubmission>,
    sub_id: usize,
    local_idx: usize,
    output: RawEvalOutput,
) {
    let Some(slot) = ctx.subs[sub_id].as_mut() else {
        debug_assert!(false, "missing active submission {sub_id}");
        return;
    };
    slot.results[local_idx] = Some(output);
    slot.remaining -= 1;
    if slot.remaining == 0
        && let Some(done) = ctx.complete(sub_id)
    {
        let expected_len = done.results.len();
        let outputs: Vec<RawEvalOutput> = done.results.into_iter().flatten().collect();
        debug_assert_eq!(outputs.len(), expected_len);
        if let Some(reply_tx) = done.reply_tx {
            let _ = reply_tx.send(WorkerReply {
                tag: done.tag,
                payload: ReplyPayload::Vec(outputs),
                #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
                recycled_slab: done.recycled_slab,
            });
        }
    }
}

fn finish_in_flight(pending: PendingGpuBatch, ctx: &mut ServerContext<'_, ActiveSubmission>) {
    let t_sync = Instant::now();
    let flat = match pending.combined_t.into_data().try_to_vec::<f32>() {
        Ok(v) => v,
        Err(err) => {
            eprintln!("[gpu-eval] ERROR reading Burn combined f32 tensor: {err:?}");
            return;
        }
    };
    let gpu_us = t_sync.elapsed().as_micros() as u64;
    let stride = MAX_PLAYERS + pending.k_pad;

    ctx.metrics
        .total_leaves
        .fetch_add(pending.actual_b as u64, Ordering::Relaxed);
    ctx.metrics.total_dispatches.fetch_add(1, Ordering::Relaxed);
    ctx.metrics
        .total_gpu_us
        .fetch_add(gpu_us, Ordering::Relaxed);
    ctx.metrics.k_bucket_leaves[pending.kb].fetch_add(pending.actual_b as u64, Ordering::Relaxed);
    ctx.metrics.k_bucket_dispatches[pending.kb].fetch_add(1, Ordering::Relaxed);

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
        record_and_maybe_reply(ctx, ql.sub_id, ql.local_idx, (ego_v, raw_logits));
    }
}

impl BatchEvalBackend for BurnMetalBackend {
    type Msg = ServerMsg;
    type Sub = ActiveSubmission;
    type InFlight = ();

    fn log_tag(&self) -> &'static str {
        "gpu-eval"
    }

    fn enqueue(&mut self, msg: ServerMsg, ctx: &mut ServerContext<'_, Self::Sub>) -> bool {
        match msg {
            ServerMsg::Submit(sub) => {
                self.enqueue_submission(sub, ctx);
                false
            }
            #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
            ServerMsg::SubmitPackedF16(_) => {
                eprintln!("[gpu-eval] unexpected PackedF16 submission on Burn server loop");
                true
            }
            ServerMsg::Shutdown => true,
        }
    }

    fn queued_leaves(&self) -> usize {
        self.queues[0].len() + self.queues[1].len()
    }

    fn ready_immediate(&self, live_fibers: usize) -> bool {
        if self.queues[0].len() >= GPU_DISPATCH_IMMEDIATE_BY_KB[0]
            || self.queues[1].len() >= GPU_DISPATCH_IMMEDIATE_BY_KB[1]
        {
            return true;
        }
        // Dynamic coalesce threshold gated on live active fibers: never sleep 800us waiting
        // for leaves from fibers that have already finished!
        live_fibers > 0 && self.queued_leaves() >= (live_fibers.saturating_mul(3) / 4).max(1)
    }

    fn coalesce_window(&self) -> Duration {
        Duration::from_micros(GPU_COALESCE_US)
    }

    fn submit_next(
        &mut self,
        ctx: &mut ServerContext<'_, Self::Sub>,
        _prev_in_flight: Option<&Self::InFlight>,
    ) -> Result<Option<Self::InFlight>> {
        // Sticky K-bucket selection: keep draining `active_kb` up to MAX_STICKY_STREAK times
        // while it has a strong batch (scaled to live fibers) to avoid Fusion's 1.6ms K-switch tax!
        let other_kb = 1 - self.active_kb;
        let live_fibers = ctx.metrics.active_fibers.load(Ordering::Relaxed);
        let base_sticky_min = if self.active_kb == 0 { 512 } else { 256 };
        let sticky_min = if live_fibers > 0 {
            base_sticky_min.min((live_fibers / 2).max(16))
        } else {
            base_sticky_min
        };
        let chosen_kb = if !self.queues[self.active_kb].is_empty()
            && (self.queues[other_kb].is_empty()
                || (self.streak < MAX_STICKY_STREAK
                    && self.queues[self.active_kb].len() >= sticky_min))
        {
            self.active_kb
        } else if !self.queues[other_kb].is_empty() {
            other_kb
        } else {
            self.active_kb
        };

        if !self.queues[chosen_kb].is_empty() {
            if self.dtype == FloatDType::F32
                && live_fibers > 0
                && live_fibers <= CPU_STRAGGLER_MAX_FIBERS
                && self.queues[chosen_kb].len() <= CPU_STRAGGLER_MAX_B
            {
                self.dispatch_cpu_stragglers(chosen_kb, ctx);
            } else {
                self.dispatch_single_bucket(chosen_kb, ctx);
                if chosen_kb == self.active_kb {
                    self.streak = self.streak.saturating_add(1);
                } else {
                    self.active_kb = chosen_kb;
                    self.streak = 1;
                }
            }
        }
        Ok(None)
    }

    fn finish_batch(
        &mut self,
        _pending: Self::InFlight,
        _ctx: &mut ServerContext<'_, Self::Sub>,
    ) -> Result<()> {
        Ok(())
    }
}
