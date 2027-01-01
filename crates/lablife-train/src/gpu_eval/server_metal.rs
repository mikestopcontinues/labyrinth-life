use super::backend::{BatchEvalBackend, ServerContext};
use super::protocol::{
    ActiveSubmission, NUM_K_BUCKETS, PackedF16Slab, RawEvalOutput, ReplyPayload, ServerMsg,
    WorkerPackedF16Submission, WorkerReply, WorkerSubmission, k_bucket_index,
};
use super::slab_queue::{
    DispatchedSlabSlice, F16SlabQueue, METAL_COALESCE_US, METAL_IMMEDIATE_B, METAL_OVERLAP_MIN_B,
    SlabRoute,
};
use crate::metal_eval::{
    METAL_NUM_SLOTS, MetalF16SlabSlice, MetalFastNetEngine, MetalFlatOutputs, MetalInFlight,
};
use anyhow::{Result, bail};
use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use lablife_ai::fast_net::FastNet;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub(super) struct PendingMetalBatch {
    model_id: usize,
    b_len: usize,
    inflight: MetalInFlight,
    routes: Vec<SlabRoute>,
}

/// Pipelined triple-buffered Apple Silicon Metal FP16 Packed-Token backend.
///
/// Keeps per-slot `MTLCommandQueue`s (`METAL_NUM_SLOTS = 3`) unchanged so GPU execution ordering
/// matches the production-verified kernel schedule while overlapping CPU packing of slot `k+2`
/// with up to two executing/queued GPU slots.
pub(super) struct MetalFp16Backend {
    engines: Vec<MetalFastNetEngine>,
    queues: Vec<F16SlabQueue>,
    next_slot_by_model: Vec<usize>,
    batch_scratch: Vec<DispatchedSlabSlice>,
    route_pool: Vec<Vec<SlabRoute>>,
}

impl MetalFp16Backend {
    /// Initializes one Metal FP16 engine per model and primes GPU clocks via a tiny warmup.
    /// Returns `Ok(None)` gracefully if no Metal device is available (e.g., headless VM).
    pub(super) fn try_new_multi(fast_clones: &[FastNet]) -> Result<Option<Self>> {
        if fast_clones.is_empty() {
            bail!("MetalFp16Backend requires at least one model");
        }
        let mut engines = Vec::with_capacity(fast_clones.len());
        for fc in fast_clones {
            match MetalFastNetEngine::try_new(fc)? {
                Some(engine) => engines.push(engine),
                None => return Ok(None),
            }
        }
        let dummy_state = [0.0f32; STATE_DIM];
        let dummy_act = [[0.0f32; ACTION_DIM]; 4];
        engines[0].eval_batch(&[crate::metal_eval::MetalLeafInput {
            state: &dummy_state,
            actions: &dummy_act,
            player_count: 2,
        }])?;
        let n_models = engines.len();
        Ok(Some(Self {
            engines,
            queues: (0..n_models)
                .map(|_| F16SlabQueue::with_capacity(256))
                .collect(),
            next_slot_by_model: vec![0; n_models],
            batch_scratch: Vec::with_capacity(32),
            route_pool: Vec::with_capacity(METAL_NUM_SLOTS + 2),
        }))
    }

    fn best_model_queue(&self) -> Option<usize> {
        self.queues
            .iter()
            .enumerate()
            .filter(|(_, q)| !q.is_empty())
            .max_by_key(|(_, q)| q.total_leaves())
            .map(|(i, _)| i)
    }

    fn enqueue_packed_f16(
        &mut self,
        mut sub: WorkerPackedF16Submission,
        ctx: &mut ServerContext<'_, ActiveSubmission>,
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
        let sub_id = ctx.register(ActiveSubmission {
            tag: sub.tag,
            remaining: count,
            results: (0..count).map(|_| None).collect(),
            reply_tx: Some(sub.reply_tx),
            recycled_slab: None,
        });
        let m_idx = usize::from(sub.model_id).min(self.queues.len() - 1);
        self.queues[m_idx].push(sub_id, sub.slab);
    }

    fn enqueue_f32_fallback(
        &mut self,
        sub: WorkerSubmission,
        ctx: &mut ServerContext<'_, ActiveSubmission>,
    ) {
        let est_tokens: usize = sub.items.iter().map(|it| it.actions.len()).sum();
        let mut slab = PackedF16Slab::with_capacity(sub.items.len(), est_tokens);
        for it in &sub.items {
            slab.push_leaf(&it.state, &it.actions, it.player_count);
        }
        self.enqueue_packed_f16(
            WorkerPackedF16Submission {
                tag: sub.tag,
                model_id: sub.model_id,
                slab,
                reply_tx: sub.reply_tx,
            },
            ctx,
        );
    }
}

fn submit_metal_batch(
    engine: &MetalFastNetEngine,
    model_id: usize,
    slot_idx: usize,
    batch: &mut Vec<DispatchedSlabSlice>,
    route_pool: &mut Vec<Vec<SlabRoute>>,
    ctx: &mut ServerContext<'_, ActiveSubmission>,
) -> Result<PendingMetalBatch> {
    let t_pack = Instant::now();
    let slices: Vec<MetalF16SlabSlice<'_>> =
        batch.iter().map(|s| s.slab.slice(s.start, s.end)).collect();
    let inflight_res = engine.submit_slot_f16_slabs(slot_idx, &slices);
    let mut b_len = 0usize;
    let mut routes = route_pool.pop().unwrap_or_else(|| Vec::with_capacity(32));
    routes.clear();
    for s in batch.iter() {
        let count = s.end - s.start;
        b_len += count;
        routes.push(SlabRoute {
            sub_id: s.sub_id,
            start: s.start,
            count,
        });
    }
    drop(slices);
    let inflight = match inflight_res {
        Ok(f) => f,
        Err(err) => {
            batch.clear();
            if route_pool.len() < METAL_NUM_SLOTS + 2 {
                routes.clear();
                route_pool.push(routes);
            }
            return Err(err);
        }
    };
    // Recycle completed slabs back to their originating worker via ActiveSubmission -> WorkerReply
    // so steady-state execution does ZERO cross-thread `LARGE` free()/madvise() on the Metal thread!
    for s in batch.drain(..) {
        if s.end == s.slab.len()
            && let Ok(mut slab) = Rc::try_unwrap(s.slab)
            && let Some(active) = ctx.subs[s.sub_id].as_mut()
        {
            slab.clear();
            active.recycled_slab = Some(slab);
        }
    }
    ctx.metrics
        .total_pack_us
        .fetch_add(t_pack.elapsed().as_micros() as u64, Ordering::Relaxed);
    Ok(PendingMetalBatch {
        model_id,
        b_len,
        inflight,
        routes,
    })
}

fn finish_metal_batch(
    engine: &MetalFastNetEngine,
    pending: PendingMetalBatch,
    route_pool: &mut Vec<Vec<SlabRoute>>,
    ctx: &mut ServerContext<'_, ActiveSubmission>,
) -> Result<()> {
    let t_wait = Instant::now();
    let b_len = pending.b_len as u64;
    let mut routes = pending.routes;
    let (gpu_us, total_tokens, kb_counts) =
        engine.finish_slot_with_slices(pending.inflight, |v_slice, l_slice, tok_lens| {
            let gpu_us = t_wait.elapsed().as_micros() as u64;
            let mut kb_counts = [0u64; NUM_K_BUCKETS];
            let mut b_off = 0usize;
            let mut t_off = 0usize;
            for route in routes.drain(..) {
                let route_b_end = b_off + route.count;
                let mut route_tokens = 0usize;
                for &k in &tok_lens[b_off..route_b_end] {
                    kb_counts[k_bucket_index(k)] += 1;
                    route_tokens += k;
                }
                let route_t_end = t_off + route_tokens;

                let is_whole_submission = ctx.subs[route.sub_id].as_ref().is_some_and(|slot| {
                    route.start == 0
                        && route.count == slot.remaining
                        && slot.results.len() == route.count
                });

                if is_whole_submission {
                    if let Some(done) = ctx.complete(route.sub_id)
                        && let Some(reply_tx) = done.reply_tx
                    {
                        let mut v_probs = Vec::with_capacity(route.count);
                        for bi in b_off..route_b_end {
                            let mut vp = [0.0f32; MAX_PLAYERS];
                            vp.copy_from_slice(&v_slice[bi * MAX_PLAYERS..(bi + 1) * MAX_PLAYERS]);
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
                } else if let Some(slot) = ctx.subs[route.sub_id].as_mut() {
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
                    if slot.remaining == 0
                        && let Some(done) = ctx.complete(route.sub_id)
                    {
                        let expected_len = done.results.len();
                        let done_outputs: Vec<RawEvalOutput> =
                            done.results.into_iter().flatten().collect();
                        debug_assert_eq!(done_outputs.len(), expected_len);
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
        })?;
    if route_pool.len() < METAL_NUM_SLOTS + 2 {
        route_pool.push(routes);
    }
    ctx.metrics.total_leaves.fetch_add(b_len, Ordering::Relaxed);
    ctx.metrics
        .total_tokens
        .fetch_add(total_tokens, Ordering::Relaxed);
    ctx.metrics.total_dispatches.fetch_add(1, Ordering::Relaxed);
    ctx.metrics
        .total_gpu_us
        .fetch_add(gpu_us, Ordering::Relaxed);
    ctx.metrics.k_bucket_dispatches[0].fetch_add(1, Ordering::Relaxed);
    ctx.metrics.k_bucket_leaves[0].fetch_add(kb_counts[0], Ordering::Relaxed);
    ctx.metrics.k_bucket_leaves[1].fetch_add(kb_counts[1], Ordering::Relaxed);
    Ok(())
}

impl BatchEvalBackend for MetalFp16Backend {
    type Msg = ServerMsg;
    type Sub = ActiveSubmission;
    type InFlight = PendingMetalBatch;

    fn log_tag(&self) -> &'static str {
        "metal-eval"
    }

    fn enqueue(&mut self, msg: ServerMsg, ctx: &mut ServerContext<'_, Self::Sub>) -> bool {
        match msg {
            ServerMsg::SubmitPackedF16(sub) => {
                self.enqueue_packed_f16(sub, ctx);
                false
            }
            ServerMsg::Submit(sub) => {
                self.enqueue_f32_fallback(sub, ctx);
                false
            }
            ServerMsg::Shutdown => true,
        }
    }

    fn queued_leaves(&self) -> usize {
        self.queues.iter().map(F16SlabQueue::total_leaves).sum()
    }

    fn ready_immediate(&self, live_fibers: usize) -> bool {
        let max_q = self
            .queues
            .iter()
            .map(F16SlabQueue::total_leaves)
            .max()
            .unwrap_or(0);
        if max_q >= METAL_IMMEDIATE_B {
            return true;
        }
        if live_fibers == 0 {
            return false;
        }
        max_q >= (live_fibers.saturating_mul(3) / 4).max(1) || self.queued_leaves() >= live_fibers
    }

    fn coalesce_window(&self) -> Duration {
        Duration::from_micros(METAL_COALESCE_US)
    }

    fn max_in_flight(&self) -> usize {
        METAL_NUM_SLOTS
    }

    fn can_overlap(&self, live_fibers: usize, in_flight_len: usize, shutting_down: bool) -> bool {
        if shutting_down {
            return self.best_model_queue().is_some();
        }
        // When 1 batch is executing, overlap as soon as `METAL_OVERLAP_MIN_B` (512, already on
        // 64x64 GEMM tiles) is queued. Once 2 batches are queued, wait for a full
        // `METAL_IMMEDIATE_B` (1024) batch before occupying the 3rd slot.
        let base = if in_flight_len >= 2 {
            METAL_IMMEDIATE_B
        } else {
            METAL_OVERLAP_MIN_B
        };
        let overlap_thresh = if live_fibers > 0 {
            base.min((live_fibers / 3).max(1))
        } else {
            base
        };
        self.best_model_queue()
            .is_some_and(|m| self.queues[m].total_leaves() >= overlap_thresh)
    }

    fn submit_next(
        &mut self,
        ctx: &mut ServerContext<'_, Self::Sub>,
        _prev_in_flight: Option<&Self::InFlight>,
    ) -> Result<Option<Self::InFlight>> {
        let Some(next_m) = self.best_model_queue() else {
            return Ok(None);
        };
        let hint = self.next_slot_by_model[next_m];
        let Some(next_slot) = self.engines[next_m].next_free_slot(hint) else {
            bail!("no free Metal ring slot available for model {next_m}");
        };
        self.next_slot_by_model[next_m] = (next_slot + 1) % METAL_NUM_SLOTS;
        self.queues[next_m].pop_batch_into(&mut self.batch_scratch);
        submit_metal_batch(
            &self.engines[next_m],
            next_m,
            next_slot,
            &mut self.batch_scratch,
            &mut self.route_pool,
            ctx,
        )
        .map(Some)
    }

    fn finish_batch(
        &mut self,
        pending: Self::InFlight,
        ctx: &mut ServerContext<'_, Self::Sub>,
    ) -> Result<()> {
        finish_metal_batch(
            &self.engines[pending.model_id],
            pending,
            &mut self.route_pool,
            ctx,
        )
    }
}
