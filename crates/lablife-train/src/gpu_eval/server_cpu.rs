use super::protocol::{
    RawEvalOutput, ReplyPayload, ServerAliveGuard, ServerMsg, SharedMetrics, WorkerReply,
    WorkerSubmission, k_bucket_index,
};
use lablife_ai::encoder::MAX_PLAYERS;
use lablife_ai::fast_net::FastNet;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Instant;

fn eval_submission_cpu(sub: &WorkerSubmission, fast_nets: &[FastNet], metrics: &SharedMetrics) {
    let count = sub.items.len();
    if count == 0 {
        let _ = sub.reply_tx.send(WorkerReply {
            tag: sub.tag,
            payload: ReplyPayload::Vec(Vec::new()),
        });
        return;
    }

    let model_idx = usize::from(sub.model_id).min(fast_nets.len().saturating_sub(1));
    let net = &fast_nets[model_idx];
    let t0 = Instant::now();
    let mut outputs: Vec<RawEvalOutput> = Vec::with_capacity(count);
    let mut tokens: u64 = 0;
    let mut kb_counts = [0u64; 2];

    for item in &sub.items {
        let k = item.actions.len();
        tokens += k as u64;
        kb_counts[k_bucket_index(k)] += 1;
        let (ego_v, raw_logits, _) = net.evaluate_with_logits(
            &item.state,
            &item.actions,
            item.player_count.clamp(1, MAX_PLAYERS),
        );
        outputs.push((ego_v, raw_logits));
    }

    let elapsed_us = t0.elapsed().as_micros() as u64;
    metrics
        .total_leaves
        .fetch_add(count as u64, Ordering::Relaxed);
    metrics.total_tokens.fetch_add(tokens, Ordering::Relaxed);
    metrics.total_dispatches.fetch_add(1, Ordering::Relaxed);
    metrics
        .total_gpu_us
        .fetch_add(elapsed_us, Ordering::Relaxed);
    metrics.k_bucket_leaves[0].fetch_add(kb_counts[0], Ordering::Relaxed);
    metrics.k_bucket_leaves[1].fetch_add(kb_counts[1], Ordering::Relaxed);
    if kb_counts[0] > 0 {
        metrics.k_bucket_dispatches[0].fetch_add(1, Ordering::Relaxed);
    }
    if kb_counts[1] > 0 {
        metrics.k_bucket_dispatches[1].fetch_add(1, Ordering::Relaxed);
    }

    let _ = sub.reply_tx.send(WorkerReply {
        tag: sub.tag,
        payload: ReplyPayload::Vec(outputs),
    });
}

/// Pure-CPU multi-model `FastNet` fallback loop used when `--features metal-train` is disabled.
pub(super) fn cpu_server_loop(
    rx: &mpsc::Receiver<ServerMsg>,
    fast_nets: &[FastNet],
    metrics: &SharedMetrics,
) {
    let _alive_guard = ServerAliveGuard(metrics);
    loop {
        let tw = Instant::now();
        match rx.recv() {
            Ok(ServerMsg::Submit(sub)) => {
                metrics
                    .total_wait_us
                    .fetch_add(tw.elapsed().as_micros() as u64, Ordering::Relaxed);
                eval_submission_cpu(&sub, fast_nets, metrics);
            }
            Ok(ServerMsg::Shutdown) | Err(_) => break,
        }
    }
}
