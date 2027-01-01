use super::protocol::{ServerAliveGuard, SharedMetrics};
use anyhow::Result;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Shared per-server submission-slot table and metrics handle passed to [`BatchEvalBackend`].
///
/// Generic over `Sub` so backends with different output payloads (e.g., MP `softmax(N)` vs.
/// Solo dual `[tanh(z), sigmoid(pwin)]`) reuse the same coalesced server loop without coupling
/// payload types or tensor dimensions into the queue state machine.
#[cfg_attr(not(feature = "metal-train"), allow(dead_code))]
pub(super) struct ServerContext<'a, Sub> {
    pub(super) subs: Vec<Option<Sub>>,
    pub(super) free_ids: Vec<usize>,
    pub(super) metrics: &'a SharedMetrics,
}

#[cfg_attr(not(feature = "metal-train"), allow(dead_code))]
impl<'a, Sub> ServerContext<'a, Sub> {
    pub(super) fn new(metrics: &'a SharedMetrics, cap: usize) -> Self {
        Self {
            subs: Vec::with_capacity(cap),
            free_ids: Vec::with_capacity(cap),
            metrics,
        }
    }

    pub(super) fn register(&mut self, sub: Sub) -> usize {
        if let Some(id) = self.free_ids.pop() {
            self.subs[id] = Some(sub);
            id
        } else {
            let id = self.subs.len();
            self.subs.push(Some(sub));
            id
        }
    }

    pub(super) fn complete(&mut self, sub_id: usize) -> Option<Sub> {
        let done = self.subs[sub_id].take()?;
        self.free_ids.push(sub_id);
        Some(done)
    }
}

/// Coarse-grained (once-per-batch) backend strategy driving [`run_backend_loop`].
///
/// Statically monomorphized so pipelined Metal FP16, Burn K-bucket, and CPU `FastNet`
/// backends share one intake/coalesce/overlap/drain state machine with zero vtable overhead.
pub(super) trait BatchEvalBackend {
    /// Incoming request/shutdown message type.
    type Msg: Send + 'static;
    /// Per-submission routing/accumulation slot type owned by [`ServerContext`].
    type Sub;
    /// Opaque handle to a submitted in-flight GPU batch (`()` for synchronous backends).
    type InFlight;

    /// Short tag used in diagnostic log lines (e.g., `"metal-eval"`, `"gpu-eval"`).
    fn log_tag(&self) -> &'static str;

    /// Initial slot capacity hint for [`ServerContext`].
    fn submission_capacity(&self) -> usize {
        512
    }

    /// Enqueues one message; returns `true` when shutdown is requested.
    fn enqueue(&mut self, msg: Self::Msg, ctx: &mut ServerContext<'_, Self::Sub>) -> bool;

    /// Number of queued leaves currently waiting across all models/buckets.
    fn queued_leaves(&self) -> usize;

    /// Returns `true` when queued work meets the immediate-dispatch threshold.
    fn ready_immediate(&self, live_fibers: usize) -> bool;

    /// Coalescing timeout window before dispatching a partial batch (`Duration::ZERO` skips wait).
    fn coalesce_window(&self) -> Duration;

    /// Maximum number of batches allowed in flight simultaneously (including any newly submitted
    /// batch overlapping the oldest batch inside `finish_batch`). Default `1` disables overlap;
    /// `2` enables double-buffering; `3` enables triple-buffering.
    fn max_in_flight(&self) -> usize {
        1
    }

    /// Returns `true` when launching the next batch while `in_flight_len` batches are already
    /// executing is worthwhile.
    fn can_overlap(
        &self,
        _live_fibers: usize,
        _in_flight_len: usize,
        _shutting_down: bool,
    ) -> bool {
        false
    }

    /// Pops and submits the next coalesced batch.
    ///
    /// Returns `Ok(None)` when the backend completes execution synchronously inside this call.
    fn submit_next(
        &mut self,
        ctx: &mut ServerContext<'_, Self::Sub>,
        prev_in_flight: Option<&Self::InFlight>,
    ) -> Result<Option<Self::InFlight>>;

    /// Completes a previously submitted in-flight batch, updating metrics and sending replies.
    fn finish_batch(
        &mut self,
        pending: Self::InFlight,
        ctx: &mut ServerContext<'_, Self::Sub>,
    ) -> Result<()>;
}

/// Runs the unified intake, coalescing, optional multi-slot pipelined overlap, and graceful drain
/// loop for any [`BatchEvalBackend`].
pub(super) fn run_backend_loop<B: BatchEvalBackend>(
    rx: &mpsc::Receiver<B::Msg>,
    backend: &mut B,
    metrics: &SharedMetrics,
) {
    let _alive_guard = ServerAliveGuard(metrics);
    let mut ctx = ServerContext::new(metrics, backend.submission_capacity());
    let mut shutting_down = false;
    let max_in_flight = backend.max_in_flight().max(1);
    let mut in_flight: VecDeque<B::InFlight> = VecDeque::with_capacity(max_in_flight);

    loop {
        while let Ok(msg) = rx.try_recv() {
            if backend.enqueue(msg, &mut ctx) {
                shutting_down = true;
            }
        }

        if backend.queued_leaves() == 0 {
            if let Some(prev) = in_flight.pop_front() {
                if let Err(err) = backend.finish_batch(prev, &mut ctx) {
                    eprintln!("[{}] ERROR finishing batch: {err:#}", backend.log_tag());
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
                    if backend.enqueue(msg, &mut ctx) {
                        shutting_down = true;
                    }
                }
                Err(_) => break,
            }
            while let Ok(msg) = rx.try_recv() {
                if backend.enqueue(msg, &mut ctx) {
                    shutting_down = true;
                }
            }
            if shutting_down && backend.queued_leaves() == 0 {
                break;
            }
        }

        if !in_flight.is_empty() {
            let live = metrics.active_fibers.load(Ordering::Relaxed);
            if in_flight.len() < max_in_flight
                && backend.can_overlap(live, in_flight.len(), shutting_down)
            {
                match backend.submit_next(&mut ctx, in_flight.back()) {
                    Ok(Some(next_pending)) => {
                        in_flight.push_back(next_pending);
                        if in_flight.len() < max_in_flight {
                            continue;
                        }
                    }
                    Ok(None) => {}
                    Err(err) => {
                        eprintln!("[{}] ERROR submitting batch: {err:#}", backend.log_tag());
                        break;
                    }
                }
            }
            if let Some(prev) = in_flight.pop_front()
                && let Err(err) = backend.finish_batch(prev, &mut ctx)
            {
                eprintln!("[{}] ERROR finishing batch: {err:#}", backend.log_tag());
                break;
            }
            continue;
        }

        let window = backend.coalesce_window();
        if !window.is_zero()
            && !backend.ready_immediate(metrics.active_fibers.load(Ordering::Relaxed))
            && !shutting_down
        {
            let tw = Instant::now();
            let deadline = tw + window;
            while !backend.ready_immediate(metrics.active_fibers.load(Ordering::Relaxed)) {
                let rem = deadline.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    break;
                }
                match rx.recv_timeout(rem) {
                    Ok(msg) => {
                        if backend.enqueue(msg, &mut ctx) {
                            shutting_down = true;
                        }
                        while let Ok(m2) = rx.try_recv() {
                            if backend.enqueue(m2, &mut ctx) {
                                shutting_down = true;
                            }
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

        if backend.queued_leaves() > 0 {
            match backend.submit_next(&mut ctx, None) {
                Ok(Some(pending)) => in_flight.push_back(pending),
                Ok(None) => {}
                Err(err) => {
                    eprintln!("[{}] ERROR submitting batch: {err:#}", backend.log_tag());
                    break;
                }
            }
        }
    }

    while let Some(prev) = in_flight.pop_front() {
        if let Err(err) = backend.finish_batch(prev, &mut ctx) {
            eprintln!(
                "[{}] ERROR draining in-flight batch: {err:#}",
                backend.log_tag()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;

    struct FakePipelinedBackend {
        queue: VecDeque<usize>,
        next_slot: usize,
        max_slots: usize,
        active_now: usize,
        peak_in_flight: usize,
        submitted: Vec<(usize, usize)>,
        finished: Vec<(usize, usize)>,
        fail_on_submit_id: Option<usize>,
    }

    impl BatchEvalBackend for FakePipelinedBackend {
        type Msg = Option<usize>;
        type Sub = ();
        type InFlight = (usize, usize);

        fn log_tag(&self) -> &'static str {
            "fake"
        }

        fn enqueue(&mut self, msg: Self::Msg, _ctx: &mut ServerContext<'_, Self::Sub>) -> bool {
            if let Some(id) = msg {
                self.queue.push_back(id);
                false
            } else {
                true
            }
        }

        fn queued_leaves(&self) -> usize {
            self.queue.len()
        }

        fn ready_immediate(&self, _live_fibers: usize) -> bool {
            true
        }

        fn coalesce_window(&self) -> Duration {
            Duration::ZERO
        }

        fn max_in_flight(&self) -> usize {
            self.max_slots
        }

        fn can_overlap(
            &self,
            _live_fibers: usize,
            _in_flight_len: usize,
            _shutting_down: bool,
        ) -> bool {
            !self.queue.is_empty()
        }

        fn submit_next(
            &mut self,
            _ctx: &mut ServerContext<'_, Self::Sub>,
            _prev_in_flight: Option<&Self::InFlight>,
        ) -> Result<Option<Self::InFlight>> {
            let Some(id) = self.queue.pop_front() else {
                return Ok(None);
            };
            if self.fail_on_submit_id == Some(id) {
                bail!("injected submit failure on {id}");
            }
            let slot = self.next_slot;
            self.next_slot = (self.next_slot + 1) % self.max_slots;
            self.active_now += 1;
            self.peak_in_flight = self.peak_in_flight.max(self.active_now);
            self.submitted.push((id, slot));
            Ok(Some((id, slot)))
        }

        fn finish_batch(
            &mut self,
            pending: Self::InFlight,
            _ctx: &mut ServerContext<'_, Self::Sub>,
        ) -> Result<()> {
            self.active_now -= 1;
            self.finished.push(pending);
            Ok(())
        }
    }

    #[test]
    fn backend_loop_triple_buffers_fifo_and_drains_on_shutdown() {
        let (tx, rx) = mpsc::channel();
        for id in 0..6 {
            tx.send(Some(id)).expect("send item");
        }
        tx.send(None).expect("send shutdown");
        let metrics = SharedMetrics::default();
        let mut backend = FakePipelinedBackend {
            queue: VecDeque::new(),
            next_slot: 0,
            max_slots: 3,
            active_now: 0,
            peak_in_flight: 0,
            submitted: Vec::new(),
            finished: Vec::new(),
            fail_on_submit_id: None,
        };

        run_backend_loop(&rx, &mut backend, &metrics);

        assert_eq!(backend.peak_in_flight, 3);
        assert_eq!(backend.active_now, 0);
        assert_eq!(backend.submitted, backend.finished);
        assert_eq!(
            backend.finished,
            vec![(0, 0), (1, 1), (2, 2), (3, 0), (4, 1), (5, 2)]
        );
    }

    #[test]
    fn backend_loop_drains_all_in_flight_batches_on_submit_error() {
        let (tx, rx) = mpsc::channel();
        for id in 0..4 {
            tx.send(Some(id)).expect("send item");
        }
        tx.send(None).expect("send shutdown");
        let metrics = SharedMetrics::default();
        let mut backend = FakePipelinedBackend {
            queue: VecDeque::new(),
            next_slot: 0,
            max_slots: 3,
            active_now: 0,
            peak_in_flight: 0,
            submitted: Vec::new(),
            finished: Vec::new(),
            fail_on_submit_id: Some(2),
        };

        run_backend_loop(&rx, &mut backend, &metrics);

        assert_eq!(backend.active_now, 0);
        assert_eq!(backend.submitted, vec![(0, 0), (1, 1)]);
        assert_eq!(backend.finished, vec![(0, 0), (1, 1)]);
    }
}
