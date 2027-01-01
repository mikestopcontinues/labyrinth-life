use super::backend::{BatchEvalBackend, ServerContext};
use super::protocol::{
    RawEvalOutput, ReplyPayload, ServerMsg, SharedMetrics, WorkerReply, WorkerSubmission,
    k_bucket_index,
};
use anyhow::Result;
use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use lablife_ai::fast_net::FastNet;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

fn eval_submission_cpu(
    sub: &WorkerSubmission,
    fast_nets: &[FastNet],
    metrics: &SharedMetrics,
    state_scratch: &mut Vec<[f32; STATE_DIM]>,
) {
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
    }

    // Group contiguous runs of identical `player_count` so `FastNet::evaluate_batch` can run
    // `MAX_LEAF_BATCH = 8` batched trunk GEMMs and reuse `MpRuleCache` FiLM across matching rules.
    let mut start = 0usize;
    let mut act_slices: Vec<&[[f32; ACTION_DIM]]> = Vec::with_capacity(count);
    while start < count {
        let pc = sub.items[start].player_count.clamp(1, MAX_PLAYERS);
        let mut end = start + 1;
        while end < count && sub.items[end].player_count.clamp(1, MAX_PLAYERS) == pc {
            end += 1;
        }
        state_scratch.clear();
        act_slices.clear();
        for item in &sub.items[start..end] {
            state_scratch.push(item.state);
            act_slices.push(item.actions.as_slice());
        }
        let batch_out = net.evaluate_batch(state_scratch, &act_slices, pc);
        for (ego_v, raw_logits, _) in batch_out {
            outputs.push((ego_v, raw_logits));
        }
        start = end;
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

/// Pure-CPU multi-model `FastNet` fallback backend used when `--features metal-train` is disabled.
pub(super) struct CpuFastNetBackend {
    fast_nets: Vec<FastNet>,
    queue: VecDeque<WorkerSubmission>,
    queued_leaves: usize,
    state_scratch: Vec<[f32; STATE_DIM]>,
}

impl CpuFastNetBackend {
    pub(super) fn new(fast_nets: Vec<FastNet>) -> Self {
        Self {
            fast_nets,
            queue: VecDeque::with_capacity(64),
            queued_leaves: 0,
            state_scratch: Vec::with_capacity(64),
        }
    }
}

impl BatchEvalBackend for CpuFastNetBackend {
    type Msg = ServerMsg;
    type Sub = ();
    type InFlight = ();

    fn log_tag(&self) -> &'static str {
        "cpu-eval"
    }

    fn submission_capacity(&self) -> usize {
        0
    }

    fn enqueue(&mut self, msg: ServerMsg, _ctx: &mut ServerContext<'_, Self::Sub>) -> bool {
        match msg {
            ServerMsg::Submit(sub) => {
                if sub.items.is_empty() {
                    let _ = sub.reply_tx.send(WorkerReply {
                        tag: sub.tag,
                        payload: ReplyPayload::Vec(Vec::new()),
                    });
                } else {
                    self.queued_leaves += sub.items.len();
                    self.queue.push_back(sub);
                }
                false
            }
            ServerMsg::Shutdown => true,
        }
    }

    fn queued_leaves(&self) -> usize {
        self.queued_leaves
    }

    fn ready_immediate(&self, _live_fibers: usize) -> bool {
        true
    }

    fn coalesce_window(&self) -> Duration {
        Duration::ZERO
    }

    fn submit_next(
        &mut self,
        ctx: &mut ServerContext<'_, Self::Sub>,
        _prev_in_flight: Option<&Self::InFlight>,
    ) -> Result<Option<Self::InFlight>> {
        if let Some(sub) = self.queue.pop_front() {
            self.queued_leaves = self.queued_leaves.saturating_sub(sub.items.len());
            eval_submission_cpu(&sub, &self.fast_nets, ctx.metrics, &mut self.state_scratch);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn cpu_backend_replies_immediately_on_empty_submission_without_queueing() {
        let mut backend = CpuFastNetBackend::new(Vec::new());
        let metrics = SharedMetrics::default();
        let mut ctx = ServerContext::new(&metrics, 0);
        let (reply_tx, reply_rx) = mpsc::channel();

        let shutdown = backend.enqueue(
            ServerMsg::Submit(WorkerSubmission {
                tag: 7,
                model_id: 0,
                items: Vec::new(),
                reply_tx,
            }),
            &mut ctx,
        );
        assert!(!shutdown);
        assert!(backend.queue.is_empty());
        assert_eq!(backend.queued_leaves(), 0);
        let reply = reply_rx
            .try_recv()
            .expect("empty submission must reply immediately");
        assert_eq!(reply.tag, 7);
        assert_eq!(reply.payload.into_eval_outputs().len(), 0);
    }
}
