use super::fiber_eval::{
    BankCollector, LocalBankEval, PendingLeafRef, WORKER_FLUSH_CHUNK, deliver_reply_to_collector,
    flush_worker_pending, noop_waker,
};
use super::protocol::{ServerMsg, SharedMetrics, WorkerReply, recv_reply_or_server_dead};
use anyhow::{Result, anyhow};
use core::cell::RefCell;
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, mpsc};
use std::thread::JoinHandle;

type FiberSlot<'a, Out> = Option<(usize, Pin<Box<dyn Future<Output = Out> + 'a>>)>;

#[allow(clippy::too_many_arguments)]
pub(super) fn run_worker_event_driven<'a, J, Out, F, Fut>(
    jobs: &'a [J],
    next_idx: &AtomicUsize,
    out_slots: &[std::sync::Mutex<Option<Out>>],
    num_fibers: usize,
    unified_packed: bool,
    num_models: usize,
    server_tx: &mpsc::Sender<ServerMsg>,
    metrics: &SharedMetrics,
    make_fiber: &'a F,
) where
    F: Fn(&'a J, LocalBankEval) -> Fut,
    Fut: Future<Output = Out> + 'a,
{
    let active_fibers = &metrics.active_fibers;
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let collector = Rc::new(RefCell::new(BankCollector::new(
        num_fibers,
        unified_packed,
        num_models,
    )));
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
        let eval = LocalBankEval::new(Rc::clone(collector));
        let fut = Box::pin(make_fiber(&jobs[idx], eval));
        fibers[slot] = Some((idx, fut));
        active_fibers.fetch_add(1, Ordering::Relaxed);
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
    let mut in_flight_refs: Vec<Option<Vec<PendingLeafRef>>> = Vec::with_capacity(32);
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
                    Poll::Pending => {
                        let pending_len = collector.borrow().pending_len();
                        if pending_len >= WORKER_FLUSH_CHUNK
                            && !flush_worker_pending(
                                &collector,
                                unified_packed,
                                server_tx,
                                &reply_tx,
                                &mut in_flight_refs,
                                &mut free_tags,
                                &mut in_flight_count,
                            )
                        {
                            let live_left = fibers.iter().filter(|f| f.is_some()).count();
                            if live_left > 0 {
                                active_fibers.fetch_sub(live_left, Ordering::Relaxed);
                            }
                            return;
                        }
                        break;
                    }
                    Poll::Ready(out) => {
                        *out_slots[job_idx]
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) = Some(out);
                        fibers[slot] = None;
                        active_fibers.fetch_sub(1, Ordering::Relaxed);
                        if !spawn_into_slot(&mut fibers, &collector, slot) {
                            break;
                        }
                    }
                }
            }
        }

        // 2. Submit remaining newly parked leaves
        if !flush_worker_pending(
            &collector,
            unified_packed,
            server_tx,
            &reply_tx,
            &mut in_flight_refs,
            &mut free_tags,
            &mut in_flight_count,
        ) {
            let live_left = fibers.iter().filter(|f| f.is_some()).count();
            if live_left > 0 {
                active_fibers.fetch_sub(live_left, Ordering::Relaxed);
            }
            return;
        }

        if in_flight_count == 0 {
            break;
        }

        // 3. Wait for whichever bucket finishes first, plus drain any other ready replies
        let Some(first) = recv_reply_or_server_dead(&reply_rx, &metrics.server_alive) else {
            let live_left = fibers.iter().filter(|f| f.is_some()).count();
            if live_left > 0 {
                active_fibers.fetch_sub(live_left, Ordering::Relaxed);
            }
            return;
        };
        let mut replies = vec![first];
        while let Ok(more) = reply_rx.try_recv() {
            replies.push(more);
        }

        let mut col = collector.borrow_mut();
        for reply in replies {
            #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
            if let Some(mut slab) = reply.recycled_slab
                && col.recycled_slabs.len() < 4
            {
                slab.clear();
                col.recycled_slabs.push(slab);
            }
            in_flight_count -= 1;
            if let Some(refs) = in_flight_refs[reply.tag].take() {
                free_tags.push(reply.tag);
                deliver_reply_to_collector(&mut col, refs, reply.payload, &mut ready_slots);
            } else {
                debug_assert!(false, "missing leaf refs for reply tag {}", reply.tag);
            }
        }
    }
}

pub(super) struct BatchState<Out> {
    slots: Mutex<Vec<Option<Out>>>,
    remaining: AtomicUsize,
    done_tx: Mutex<Option<mpsc::SyncSender<()>>>,
}

pub(super) struct QueuedBatchJob<J, Out> {
    job: J,
    batch: Arc<BatchState<Out>>,
    local_idx: usize,
}

pub(super) struct StreamingQueue<J, Out> {
    pub(super) queue: Mutex<VecDeque<QueuedBatchJob<J, Out>>>,
    pub(super) cv: Condvar,
    pub(super) shutdown: AtomicBool,
}

pub struct BatchHandle<Out> {
    state: Arc<BatchState<Out>>,
    done_rx: mpsc::Receiver<()>,
}

impl<Out> BatchHandle<Out> {
    /// Blocks until every job in this submitted batch completes, even while newer batches
    /// continue streaming on the same persistent fiber pool.
    pub fn join(self) -> Result<Vec<Out>> {
        if self.state.remaining.load(Ordering::Acquire) > 0 {
            let _ = self.done_rx.recv();
        }
        let mut guard = self
            .state
            .slots
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *guard)
            .into_iter()
            .enumerate()
            .map(|(idx, slot)| {
                slot.ok_or_else(|| {
                    anyhow!("GPU streaming batch job {idx} aborted before completion")
                })
            })
            .collect()
    }
}

pub struct GpuStreamingPool<J: Send + 'static, Out: Send + 'static> {
    shared: Arc<StreamingQueue<J, Out>>,
    handles: Vec<JoinHandle<()>>,
}

impl<J: Send + 'static, Out: Send + 'static> GpuStreamingPool<J, Out> {
    pub(super) fn from_parts(
        shared: Arc<StreamingQueue<J, Out>>,
        handles: Vec<JoinHandle<()>>,
    ) -> Self {
        Self { shared, handles }
    }

    pub fn submit_batch(&self, jobs: Vec<J>) -> BatchHandle<Out> {
        let total = jobs.len();
        let (done_tx, done_rx) = mpsc::sync_channel::<()>(1);
        let state = Arc::new(BatchState {
            slots: Mutex::new((0..total).map(|_| None).collect()),
            remaining: AtomicUsize::new(total),
            done_tx: Mutex::new(Some(done_tx)),
        });
        if total == 0 {
            if let Some(tx) = state
                .done_tx
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
            {
                let _ = tx.send(());
            }
            return BatchHandle { state, done_rx };
        }
        {
            let mut q = self
                .shared
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            for (local_idx, job) in jobs.into_iter().enumerate() {
                q.push_back(QueuedBatchJob {
                    job,
                    batch: Arc::clone(&state),
                    local_idx,
                });
            }
        }
        self.shared.cv.notify_all();
        BatchHandle { state, done_rx }
    }
}

impl<J: Send + 'static, Out: Send + 'static> Drop for GpuStreamingPool<J, Out> {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Release);
        {
            // Drain any unstarted queued jobs cleanly so no abandoned BatchState can hang
            let mut q = self
                .shared
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            while let Some(item) = q.pop_front() {
                if item.batch.remaining.fetch_sub(1, Ordering::AcqRel) == 1
                    && let Some(tx) = item
                        .batch
                        .done_tx
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .take()
                {
                    let _ = tx.send(());
                }
            }
        }
        self.shared.cv.notify_all();
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

type StreamFiberSlot<Out> = Option<(
    Arc<BatchState<Out>>,
    usize,
    Pin<Box<dyn Future<Output = Out>>>,
)>;

fn cleanup_abandoned_stream_fibers<Out>(
    fibers: &mut [StreamFiberSlot<Out>],
    active_fibers: &AtomicUsize,
) {
    let mut dropped = 0usize;
    for slot in fibers.iter_mut() {
        if let Some((batch, _, _)) = slot.take() {
            dropped += 1;
            if batch.remaining.fetch_sub(1, Ordering::AcqRel) == 1
                && let Some(tx) = batch
                    .done_tx
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take()
            {
                let _ = tx.send(());
            }
        }
    }
    if dropped > 0 {
        active_fibers.fetch_sub(dropped, Ordering::Relaxed);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_streaming_worker_loop<J, Out, F, Fut>(
    shared: &StreamingQueue<J, Out>,
    num_workers: usize,
    num_fibers: usize,
    unified_packed: bool,
    num_models: usize,
    server_tx: &mpsc::Sender<ServerMsg>,
    metrics: &SharedMetrics,
    make_fiber: &F,
) where
    F: Fn(J, LocalBankEval) -> Fut,
    Fut: Future<Output = Out> + 'static,
{
    let active_fibers = &metrics.active_fibers;
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let collector = Rc::new(RefCell::new(BankCollector::new(
        num_fibers,
        unified_packed,
        num_models,
    )));
    let mut fibers: Vec<StreamFiberSlot<Out>> = (0..num_fibers).map(|_| None).collect();
    let mut empty_slots: Vec<usize> = (0..num_fibers).rev().collect();
    let mut ready_slots: Vec<usize> = Vec::with_capacity(num_fibers);

    let (reply_tx, reply_rx) = mpsc::channel::<WorkerReply>();
    let mut in_flight_refs: Vec<Option<Vec<PendingLeafRef>>> = Vec::with_capacity(32);
    let mut free_tags: Vec<usize> = Vec::with_capacity(32);
    let mut in_flight_count: usize = 0;

    // Fair-share refill: caps each worker to `(active + queued).div_ceil(num_workers)` so the
    // first thread to lock `shared.queue` NEVER hogs all jobs and starves sibling CPU cores!
    let fill_empty_slots = |fibers: &mut [StreamFiberSlot<Out>],
                            empty_slots: &mut Vec<usize>,
                            ready_slots: &mut Vec<usize>,
                            collector: &Rc<RefCell<BankCollector>>| {
        if empty_slots.is_empty() || shared.shutdown.load(Ordering::Acquire) {
            return;
        }
        let busy = num_fibers - empty_slots.len();
        let mut q = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
        if q.is_empty() {
            return;
        }
        let total_work = active_fibers.load(Ordering::Acquire) + q.len();
        let fair_target = total_work.div_ceil(num_workers.max(1)).min(num_fibers);
        let want = if busy == 0 {
            fair_target.max(1)
        } else {
            fair_target.saturating_sub(busy)
        }
        .min(empty_slots.len());
        let mut pulled = 0usize;
        while pulled < want {
            let Some(item) = q.pop_front() else {
                break;
            };
            let Some(slot) = empty_slots.pop() else {
                q.push_front(item);
                break;
            };
            active_fibers.fetch_add(1, Ordering::AcqRel);
            let eval = LocalBankEval::new(Rc::clone(collector));
            let fut = Box::pin(make_fiber(item.job, eval));
            fibers[slot] = Some((item.batch, item.local_idx, fut));
            ready_slots.push(slot);
            pulled += 1;
        }
    };

    loop {
        fill_empty_slots(&mut fibers, &mut empty_slots, &mut ready_slots, &collector);

        // 1. Poll ready fibers until each parks at GPU eval or completes, flushing mid-poll chunks
        //    so GPU executes concurrently while this CPU thread continues encoding remaining fibers!
        while let Some(slot) = ready_slots.pop() {
            let poll_res = {
                let Some((_, _, ref mut fut)) = fibers[slot] else {
                    continue;
                };
                collector.borrow_mut().current_slot = slot;
                fut.as_mut().poll(&mut cx)
            };
            match poll_res {
                Poll::Pending => {
                    let pending_len = collector.borrow().pending_len();
                    if pending_len >= WORKER_FLUSH_CHUNK
                        && !flush_worker_pending(
                            &collector,
                            unified_packed,
                            server_tx,
                            &reply_tx,
                            &mut in_flight_refs,
                            &mut free_tags,
                            &mut in_flight_count,
                        )
                    {
                        cleanup_abandoned_stream_fibers(&mut fibers, active_fibers);
                        return;
                    }
                }
                Poll::Ready(out) => {
                    if let Some((batch, local_idx, _)) = fibers[slot].take() {
                        {
                            let mut slots =
                                batch.slots.lock().unwrap_or_else(PoisonError::into_inner);
                            slots[local_idx] = Some(out);
                        }
                        if batch.remaining.fetch_sub(1, Ordering::AcqRel) == 1
                            && let Some(tx) = batch
                                .done_tx
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .take()
                        {
                            let _ = tx.send(());
                        }
                    }
                    active_fibers.fetch_sub(1, Ordering::AcqRel);
                    empty_slots.push(slot);
                    // Immediately backfill this freed slot before polling remaining slots
                    fill_empty_slots(&mut fibers, &mut empty_slots, &mut ready_slots, &collector);
                }
            }
        }

        // 2. Flush any remaining parked leaves
        if !flush_worker_pending(
            &collector,
            unified_packed,
            server_tx,
            &reply_tx,
            &mut in_flight_refs,
            &mut free_tags,
            &mut in_flight_count,
        ) {
            cleanup_abandoned_stream_fibers(&mut fibers, active_fibers);
            return;
        }

        // 3. If nothing is in flight on this worker, wait cleanly on the queue Condvar
        if in_flight_count == 0 {
            let mut q = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
            while q.is_empty() {
                if shared.shutdown.load(Ordering::Acquire) {
                    return;
                }
                q = shared.cv.wait(q).unwrap_or_else(PoisonError::into_inner);
            }
            drop(q);
            continue;
        }

        // 4. Wait for GPU reply and wake completed fiber slots (liveness-guarded against server exit)
        let Some(first) = recv_reply_or_server_dead(&reply_rx, &metrics.server_alive) else {
            cleanup_abandoned_stream_fibers(&mut fibers, active_fibers);
            return;
        };
        let mut replies = vec![first];
        while let Ok(more) = reply_rx.try_recv() {
            replies.push(more);
        }

        let mut col = collector.borrow_mut();
        for reply in replies {
            #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
            if let Some(mut slab) = reply.recycled_slab
                && col.recycled_slabs.len() < 4
            {
                slab.clear();
                col.recycled_slabs.push(slab);
            }
            in_flight_count -= 1;
            if let Some(refs) = in_flight_refs[reply.tag].take() {
                free_tags.push(reply.tag);
                deliver_reply_to_collector(&mut col, refs, reply.payload, &mut ready_slots);
            } else {
                debug_assert!(false, "missing leaf refs for reply tag {}", reply.tag);
            }
        }
    }
}
