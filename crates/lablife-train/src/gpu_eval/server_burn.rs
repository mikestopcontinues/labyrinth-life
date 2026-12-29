use super::protocol::{
    ActiveSubmission, CPU_STRAGGLER_MAX_B, CPU_STRAGGLER_MAX_FIBERS, GPU_COALESCE_US,
    GPU_DISPATCH_IMMEDIATE_BY_KB, GPU_K_BUCKETS, GPU_MAX_BATCH_BY_KB, MAX_STICKY_STREAK,
    NUM_K_BUCKETS, QueuedLeaf, RawEvalOutput, ReplyPayload, ServerAliveGuard, ServerMsg,
    SharedMetrics, StagingBuffers, WorkerReply, WorkerSubmission, k_bucket_index,
    pad_batch_size_for_kb,
};
use crate::model::LabyrinthNet;
use burn::prelude::*;
use burn::tensor::FloatDType;
use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use lablife_ai::fast_net::FastNet;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct PendingGpuBatch {
    kb: usize,
    k_pad: usize,
    actual_b: usize,
    combined_t: Tensor<2>,
    batch: Vec<QueuedLeaf>,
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
            #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
            recycled_slab: None,
        });
        return;
    }
    let active = ActiveSubmission {
        tag: sub.tag,
        remaining: count,
        results: (0..count).map(|_| None).collect(),
        reply_tx: Some(sub.reply_tx),
        #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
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
    let pack_us = t_pack.elapsed().as_micros() as u64;
    metrics.total_pack_us.fetch_add(pack_us, Ordering::Relaxed);

    let t_enq = Instant::now();
    let mut s_t =
        Tensor::<1>::from_floats(&staging.states[..s_len], device).reshape([b_pad, STATE_DIM]);
    let mut a_t = Tensor::<1>::from_floats(&staging.actions[..a_len], device)
        .reshape([b_pad, k_pad, ACTION_DIM]);
    let mut am_t =
        Tensor::<1>::from_floats(&staging.action_mask[..am_len], device).reshape([b_pad, k_pad]);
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
    metrics
        .total_stage_us
        .fetch_add(stage_us, Ordering::Relaxed);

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
        let Some(slot) = subs[ql.sub_id].as_mut() else {
            debug_assert!(false, "missing active submission {}", ql.sub_id);
            continue;
        };
        slot.results[ql.local_idx] = Some((ego_v, raw_logits));
        slot.remaining -= 1;
        if slot.remaining == 0
            && let Some(done) = subs[ql.sub_id].take()
        {
            free_ids.push(ql.sub_id);
            let expected_len = done.results.len();
            let outputs: Vec<RawEvalOutput> = done.results.into_iter().flatten().collect();
            debug_assert_eq!(outputs.len(), expected_len);
            if let Some(reply_tx) = done.reply_tx {
                let _ = reply_tx.send(WorkerReply {
                    tag: done.tag,
                    payload: ReplyPayload::Vec(outputs),
                    #[cfg(all(
                        feature = "metal-train",
                        target_os = "macos",
                        target_arch = "aarch64"
                    ))]
                    recycled_slab: done.recycled_slab,
                });
            }
        }
    }
    metrics
        .total_gpu_us
        .fetch_add(t0.elapsed().as_micros() as u64, Ordering::Relaxed);
}

pub(super) fn sticky_server_loop(
    rx: &mpsc::Receiver<ServerMsg>,
    model: &LabyrinthNet,
    fast_net: &FastNet,
    device: &Device,
    dtype: FloatDType,
    stagings: &mut [StagingBuffers; NUM_K_BUCKETS],
    metrics: &SharedMetrics,
) {
    let _alive_guard = ServerAliveGuard(metrics);
    let mut queues: [VecDeque<QueuedLeaf>; NUM_K_BUCKETS] =
        [VecDeque::with_capacity(4096), VecDeque::with_capacity(2048)];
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
                #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
                ServerMsg::SubmitPackedF16(_) => {
                    eprintln!("[gpu-eval] unexpected PackedF16 submission on Burn server loop");
                    shutting_down = true;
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
                #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
                Ok(ServerMsg::SubmitPackedF16(_)) => {
                    eprintln!("[gpu-eval] unexpected PackedF16 submission on Burn server loop");
                    shutting_down = true;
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
                    #[cfg(all(
                        feature = "metal-train",
                        target_os = "macos",
                        target_arch = "aarch64"
                    ))]
                    ServerMsg::SubmitPackedF16(_) => {
                        eprintln!("[gpu-eval] unexpected PackedF16 submission on Burn server loop");
                        shutting_down = true;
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
                                #[cfg(all(
                                    feature = "metal-train",
                                    target_os = "macos",
                                    target_arch = "aarch64"
                                ))]
                                ServerMsg::SubmitPackedF16(_) => {
                                    eprintln!(
                                        "[gpu-eval] unexpected PackedF16 submission on Burn server loop"
                                    );
                                    shutting_down = true;
                                }
                                ServerMsg::Shutdown => shutting_down = true,
                            }
                        }
                    }
                    #[cfg(all(
                        feature = "metal-train",
                        target_os = "macos",
                        target_arch = "aarch64"
                    ))]
                    Ok(ServerMsg::SubmitPackedF16(_)) => {
                        eprintln!("[gpu-eval] unexpected PackedF16 submission on Burn server loop");
                        shutting_down = true;
                        break;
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

fn finish_in_flight(
    pending: PendingGpuBatch,
    subs: &mut [Option<ActiveSubmission>],
    free_ids: &mut Vec<usize>,
    metrics: &SharedMetrics,
) {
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

        let Some(slot) = subs[ql.sub_id].as_mut() else {
            debug_assert!(false, "missing active submission {}", ql.sub_id);
            continue;
        };
        slot.results[ql.local_idx] = Some((ego_v, raw_logits));
        slot.remaining -= 1;
        if slot.remaining == 0
            && let Some(done) = subs[ql.sub_id].take()
        {
            free_ids.push(ql.sub_id);
            let expected_len = done.results.len();
            let outputs: Vec<RawEvalOutput> = done.results.into_iter().flatten().collect();
            debug_assert_eq!(outputs.len(), expected_len);
            if let Some(reply_tx) = done.reply_tx {
                let _ = reply_tx.send(WorkerReply {
                    tag: done.tag,
                    payload: ReplyPayload::Vec(outputs),
                    #[cfg(all(
                        feature = "metal-train",
                        target_os = "macos",
                        target_arch = "aarch64"
                    ))]
                    recycled_slab: done.recycled_slab,
                });
            }
        }
    }
}
