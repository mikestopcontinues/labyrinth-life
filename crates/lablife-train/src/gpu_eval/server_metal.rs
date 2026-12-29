use super::protocol::{
    ActiveSubmission, NUM_K_BUCKETS, PackedF16Slab, RawEvalOutput, ReplyPayload, ServerAliveGuard,
    ServerMsg, SharedMetrics, WorkerPackedF16Submission, WorkerReply, WorkerSubmission,
    k_bucket_index,
};
use super::slab_queue::{
    DispatchedSlabSlice, F16SlabQueue, METAL_COALESCE_US, METAL_IMMEDIATE_B, METAL_OVERLAP_MIN_B,
    SlabRoute,
};
use crate::metal_eval::{MetalF16SlabSlice, MetalFastNetEngine, MetalFlatOutputs, MetalInFlight};
use anyhow::Result;
use lablife_ai::encoder::MAX_PLAYERS;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct PendingMetalBatch {
    model_id: usize,
    slot_idx: usize,
    b_len: usize,
    inflight: MetalInFlight,
    routes: Vec<SlabRoute>,
}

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

fn submit_metal_batch(
    engine: &MetalFastNetEngine,
    model_id: usize,
    slot_idx: usize,
    batch: Vec<DispatchedSlabSlice>,
    subs: &mut [Option<ActiveSubmission>],
    metrics: &SharedMetrics,
) -> Result<PendingMetalBatch> {
    let t_pack = Instant::now();
    let slices: Vec<MetalF16SlabSlice<'_>> =
        batch.iter().map(|s| s.slab.slice(s.start, s.end)).collect();
    let inflight = engine.submit_slot_f16_slabs(slot_idx, &slices)?;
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
    Ok(PendingMetalBatch {
        model_id,
        slot_idx,
        b_len,
        inflight,
        routes,
    })
}

fn finish_metal_batch(
    engine: &MetalFastNetEngine,
    pending: PendingMetalBatch,
    subs: &mut [Option<ActiveSubmission>],
    free_ids: &mut Vec<usize>,
    metrics: &SharedMetrics,
) -> Result<()> {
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

                let is_whole_submission = subs[route.sub_id].as_ref().is_some_and(|slot| {
                    route.start == 0
                        && route.count == slot.remaining
                        && slot.results.len() == route.count
                });

                if is_whole_submission {
                    if let Some(done) = subs[route.sub_id].take() {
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
                    }
                } else if let Some(slot) = subs[route.sub_id].as_mut() {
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
                        && let Some(done) = subs[route.sub_id].take()
                    {
                        free_ids.push(route.sub_id);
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
    metrics.total_leaves.fetch_add(b_len, Ordering::Relaxed);
    metrics
        .total_tokens
        .fetch_add(total_tokens, Ordering::Relaxed);
    metrics.total_dispatches.fetch_add(1, Ordering::Relaxed);
    metrics.total_gpu_us.fetch_add(gpu_us, Ordering::Relaxed);
    metrics.k_bucket_dispatches[0].fetch_add(1, Ordering::Relaxed);
    metrics.k_bucket_leaves[0].fetch_add(kb_counts[0], Ordering::Relaxed);
    metrics.k_bucket_leaves[1].fetch_add(kb_counts[1], Ordering::Relaxed);
    Ok(())
}

pub(super) fn native_metal_server_loop_multi(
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

    let total_queued =
        |qs: &[F16SlabQueue]| -> usize { qs.iter().map(F16SlabQueue::total_leaves).sum() };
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
            handle_msg(
                msg,
                &mut subs,
                &mut free_ids,
                &mut queues,
                &mut shutting_down,
            );
        }

        if total_queued(&queues) == 0 {
            if let Some(prev) = in_flight.take() {
                if let Err(err) = finish_metal_batch(
                    &engines[prev.model_id],
                    prev,
                    &mut subs,
                    &mut free_ids,
                    metrics,
                ) {
                    eprintln!("[metal-eval] ERROR finishing batch: {err:#}");
                    break;
                }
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
                    handle_msg(
                        msg,
                        &mut subs,
                        &mut free_ids,
                        &mut queues,
                        &mut shutting_down,
                    );
                }
                Err(_) => break,
            }
            while let Ok(msg) = rx.try_recv() {
                handle_msg(
                    msg,
                    &mut subs,
                    &mut free_ids,
                    &mut queues,
                    &mut shutting_down,
                );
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
                let next_pending = match submit_metal_batch(
                    &engines[next_m],
                    next_m,
                    next_slot,
                    batch,
                    &mut subs,
                    metrics,
                ) {
                    Ok(p) => p,
                    Err(err) => {
                        eprintln!("[metal-eval] ERROR submitting batch: {err:#}");
                        let _ = finish_metal_batch(
                            &engines[prev.model_id],
                            prev,
                            &mut subs,
                            &mut free_ids,
                            metrics,
                        );
                        break;
                    }
                };
                if let Err(err) = finish_metal_batch(
                    &engines[prev.model_id],
                    prev,
                    &mut subs,
                    &mut free_ids,
                    metrics,
                ) {
                    eprintln!("[metal-eval] ERROR finishing batch: {err:#}");
                    break;
                }
                in_flight = Some(next_pending);
            } else if let Err(err) = finish_metal_batch(
                &engines[prev.model_id],
                prev,
                &mut subs,
                &mut free_ids,
                metrics,
            ) {
                eprintln!("[metal-eval] ERROR finishing batch: {err:#}");
                break;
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
                        handle_msg(
                            msg,
                            &mut subs,
                            &mut free_ids,
                            &mut queues,
                            &mut shutting_down,
                        );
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
            match submit_metal_batch(&engines[m_idx], m_idx, slot, batch, &mut subs, metrics) {
                Ok(pending) => in_flight = Some(pending),
                Err(err) => {
                    eprintln!("[metal-eval] ERROR submitting batch: {err:#}");
                    break;
                }
            }
        }
    }

    if let Some(prev) = in_flight.take()
        && let Err(err) = finish_metal_batch(
            &engines[prev.model_id],
            prev,
            &mut subs,
            &mut free_ids,
            metrics,
        )
    {
        eprintln!("[metal-eval] ERROR draining in-flight batch: {err:#}");
    }
}
