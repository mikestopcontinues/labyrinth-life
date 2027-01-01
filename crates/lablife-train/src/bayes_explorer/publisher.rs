use super::bgg::compute_bgg_gradients;
use super::snapshot_meta::compute_and_publish;
use super::types::{
    BayesExploreCliConfig, BggGradVec, ConvergencePoint, PubRequest, SnapshotCtx, SnapshotPlan,
    lookup_manifest_model_info, record_cell,
};
use crate::bayes_worker::CellOutput;
use crate::explorer_publish::PublishTracker;
use anyhow::{Context, Result, anyhow};
use lablife_audience::{AvatarCohortDeck, BggCqrModelV3};
use lablife_lab::surrogate::BoardId;
use lablife_store::mp::SweepSqliteWriter;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, mpsc};

struct MailboxState {
    pending: Option<PubRequest>,
    shutdown: bool,
}

/// Bounded single-slot latest-wins coalescing mailbox for background SQLite publishes.
///
/// Guarantees at most one queued snapshot in memory regardless of GPU burst rate while
/// preserving chronological `delta_cells` across any coalesced requests and draining the
/// final queued snapshot before shutting down.
struct PublishMailbox {
    state: Mutex<MailboxState>,
    cv: Condvar,
    disconnected: AtomicBool,
}

impl PublishMailbox {
    fn new() -> Self {
        Self {
            state: Mutex::new(MailboxState {
                pending: None,
                shutdown: false,
            }),
            cv: Condvar::new(),
            disconnected: AtomicBool::new(false),
        }
    }

    /// Enqueues `req`, coalescing into any unstarted pending request by prepending older deltas.
    /// Returns `Ok(true)` when coalesced onto a pending request, `Ok(false)` when placed empty.
    fn push(&self, mut req: PubRequest) -> Result<bool> {
        if self.disconnected.load(Ordering::Acquire) {
            return Err(anyhow!("publisher thread disconnected"));
        }
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.shutdown || self.disconnected.load(Ordering::Acquire) {
            return Err(anyhow!("publisher mailbox closed"));
        }
        let coalesced = if let Some(mut prev) = guard.pending.take() {
            prev.delta_cells.append(&mut req.delta_cells);
            req.delta_cells = prev.delta_cells;
            true
        } else {
            false
        };
        guard.pending = Some(req);
        self.cv.notify_one();
        Ok(coalesced)
    }

    /// Waits for the next publish request. Always drains any pending request before returning `None`.
    fn pop(&self) -> Option<PubRequest> {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(req) = guard.pending.take() {
                return Some(req);
            }
            if guard.shutdown {
                return None;
            }
            guard = self.cv.wait(guard).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn shutdown(&self) {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.shutdown = true;
        self.cv.notify_all();
    }

    fn mark_disconnected(&self) {
        self.disconnected.store(true, Ordering::Release);
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.shutdown = true;
        self.cv.notify_all();
    }
}

struct DisconnectGuard(Arc<PublishMailbox>);
impl Drop for DisconnectGuard {
    fn drop(&mut self) {
        self.0.mark_disconnected();
    }
}

pub(super) struct PublisherThreadInit {
    pub(super) cfg: BayesExploreCliConfig,
    pub(super) sweep_cfg_json: String,
    pub(super) prep_pool: rayon::ThreadPool,
    pub(super) measured: BTreeMap<String, CellOutput>,
    pub(super) carry_over_by_board: HashMap<BoardId, Vec<String>>,
    pub(super) cohort_deck: AvatarCohortDeck,
    pub(super) cohort_ids: Vec<String>,
    pub(super) cqr_model: Option<Arc<BggCqrModelV3>>,
    pub(super) bgg_grad_by_p: HashMap<usize, BggGradVec>,
    pub(super) initial_grad_key: (String, usize),
    pub(super) raw_other_loops: Vec<serde_json::Value>,
    pub(super) convergence_history: Vec<ConvergencePoint>,
}

/// Handle to the dedicated non-blocking background SQLite/surrogate publisher thread.
pub(super) struct PublisherHandle {
    mailbox: Arc<PublishMailbox>,
    rx: mpsc::Receiver<Result<SnapshotPlan>>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Drop for PublisherHandle {
    fn drop(&mut self) {
        self.mailbox.shutdown();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl PublisherHandle {
    /// Spawns the dedicated non-blocking background publisher thread owning its own Tokio runtime,
    /// `SweepSqliteWriter`, `prep_pool`, and delta-updated `measured` map so the Metal GPU pipeline
    /// NEVER stalls waiting on surrogate refits or SQLite commits!
    pub(super) fn spawn(init: PublisherThreadInit) -> Result<Self> {
        let mailbox = Arc::new(PublishMailbox::new());
        let bg_mailbox = Arc::clone(&mailbox);
        let (plan_tx, rx) = mpsc::channel::<Result<SnapshotPlan>>();
        let join = std::thread::Builder::new()
            .name("labyrinth-bayes-publisher".to_owned())
            .spawn(move || {
                let _disconnect_guard = DisconnectGuard(Arc::clone(&bg_mailbox));
                let PublisherThreadInit {
                    cfg: cfg_bg,
                    sweep_cfg_json: sweep_cfg_json_bg,
                    prep_pool,
                    mut measured,
                    mut carry_over_by_board,
                    cohort_deck,
                    cohort_ids,
                    cqr_model,
                    mut bgg_grad_by_p,
                    initial_grad_key,
                    raw_other_loops,
                    mut convergence_history,
                } = init;
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = plan_tx.send(Err(anyhow!("publisher tokio runtime: {e}")));
                        return;
                    }
                };
                rt.block_on(async move {
                    let mut sqlite_writer = match SweepSqliteWriter::open(&cfg_bg.sqlite_path).await
                    {
                        Ok(w) => w,
                        Err(e) => {
                            let _ = plan_tx.send(Err(e.into()));
                            return;
                        }
                    };
                    let ckpt_sha =
                        lookup_manifest_model_info(&cfg_bg.checkpoint).map(|(_, sha)| sha);
                    let run_meta = lablife_store::io::RunMetadata::capture(
                        "lablife-az bayes-explore",
                        &sweep_cfg_json_bg,
                        ckpt_sha,
                        None,
                    );
                    if let Err(e) = sqlite_writer.record_run_metadata(&run_meta).await {
                        let _ = plan_tx.send(Err(e.into()));
                        return;
                    }
                    let mut last_grad_key = initial_grad_key;
                    while let Some(req) = bg_mailbox.pop() {
                        let PubRequest {
                            status,
                            sweep_cfg,
                            space,
                            board_weights,
                            delta_cells,
                            iteration,
                            total_games,
                            total_leaves,
                            last_evals_per_sec,
                            last_games_per_sec,
                            last_batch_summary,
                            last_config_warning,
                            mechanic_totals,
                        } = req;
                        let grad_key = (sweep_cfg.updated_at.clone(), space.total_configs);
                        if grad_key != last_grad_key {
                            match compute_bgg_gradients(&space, &cohort_deck, cqr_model.as_deref())
                            {
                                Ok(g) => {
                                    bgg_grad_by_p = g;
                                    last_grad_key = grad_key;
                                }
                                Err(e) => {
                                    let _ = plan_tx.send(Err(e));
                                    break;
                                }
                            }
                        }
                        for c in delta_cells {
                            record_cell(&mut measured, c);
                        }
                        let ctx = SnapshotCtx {
                            status,
                            cfg: &cfg_bg,
                            sweep_cfg: &sweep_cfg,
                            space: &space,
                            board_weights: &board_weights,
                            measured: &measured,
                            cohort_deck: &cohort_deck,
                            cohort_ids: &cohort_ids,
                            cqr_model: cqr_model.as_deref(),
                            bgg_grad_by_p: &bgg_grad_by_p,
                            raw_other_loops: &raw_other_loops,
                            iteration,
                            total_games,
                            total_leaves,
                            last_evals_per_sec,
                            last_games_per_sec,
                            last_batch_summary: &last_batch_summary,
                            last_config_warning: last_config_warning.as_deref(),
                            mechanic_totals: mechanic_totals.as_ref(),
                        };
                        let res = compute_and_publish(
                            &prep_pool,
                            &ctx,
                            &mut carry_over_by_board,
                            &mut sqlite_writer,
                            &mut convergence_history,
                        )
                        .await;
                        if plan_tx.send(res).is_err() {
                            break;
                        }
                    }
                    sqlite_writer.close(true).await;
                });
            })
            .context("spawn background publisher thread")?;
        Ok(Self {
            mailbox,
            rx,
            join: Some(join),
        })
    }

    pub(super) fn publish_startup(&self, req: PubRequest) -> Result<SnapshotPlan> {
        let _ = self
            .mailbox
            .push(req)
            .map_err(|_| anyhow!("publisher thread exited unexpectedly on startup"))?;
        self.rx
            .recv()
            .map_err(|_| anyhow!("publisher thread dropped startup plan"))?
    }

    pub(super) fn harvest_bg(
        &self,
        plan: &mut SnapshotPlan,
        pub_tracker: &mut PublishTracker,
        last_published_status: &mut &'static str,
    ) {
        while let Ok(res) = self.rx.try_recv() {
            match res {
                Ok(next_plan) => {
                    *plan = next_plan;
                    pub_tracker.on_publish_ok();
                    *last_published_status = "running";
                }
                Err(err) => {
                    let restored = pub_tracker.on_publish_err();
                    eprintln!(
                        "[rust-bayes-explore] WARNING: background publish failed ({err}); retaining {restored} deltas for next retry"
                    );
                }
            }
        }
    }

    pub(super) fn drain_in_flight(
        &self,
        pub_tracker: &mut PublishTracker,
        context_label: &str,
    ) -> Result<()> {
        if !pub_tracker.is_in_flight() {
            return Ok(());
        }
        match self.rx.recv() {
            Ok(Ok(_)) => {
                pub_tracker.on_publish_ok();
                Ok(())
            }
            Ok(Err(err)) => {
                let restored = pub_tracker.on_publish_err();
                eprintln!(
                    "[rust-bayes-explore] WARNING: background publish failed {context_label} ({err}); retaining {restored} deltas for next retry"
                );
                Ok(())
            }
            Err(_) => Err(anyhow!("publisher thread dropped plan {context_label}")),
        }
    }

    pub(super) fn publish_sync(
        &self,
        req: PubRequest,
        pub_tracker: &mut PublishTracker,
        context_label: &str,
    ) -> Result<SnapshotPlan> {
        let _ = self
            .mailbox
            .push(req)
            .map_err(|_| anyhow!("publisher thread exited {context_label}"))?;
        match self
            .rx
            .recv()
            .map_err(|_| anyhow!("publisher thread dropped plan {context_label}"))?
        {
            Ok(next_plan) => {
                pub_tracker.on_publish_ok();
                Ok(next_plan)
            }
            Err(err) => {
                let _ = pub_tracker.on_publish_err();
                Err(err)
            }
        }
    }

    pub(super) fn fire_bg(&self, req: PubRequest) -> Result<()> {
        let _ = self
            .mailbox
            .push(req)
            .map_err(|_| anyhow!("publisher thread exited unexpectedly"))?;
        Ok(())
    }

    pub(super) fn finish_and_join(
        mut self,
        pub_tracker: &mut PublishTracker,
        last_published_status: &mut &'static str,
        final_status: &'static str,
        make_final_req: impl FnOnce(Vec<CellOutput>) -> PubRequest,
    ) {
        let mut needs_final_sync = false;
        if pub_tracker.is_in_flight() {
            match self.rx.recv() {
                Ok(Ok(_)) => {
                    pub_tracker.on_publish_ok();
                    *last_published_status = "running";
                }
                Ok(Err(err)) => {
                    let restored = pub_tracker.on_publish_err();
                    eprintln!(
                        "[rust-bayes-explore] WARNING: final background publish failed ({err}); retrying synchronous publish with {restored} deltas"
                    );
                    needs_final_sync = true;
                }
                Err(err) => {
                    eprintln!(
                        "[rust-bayes-explore] ERROR: publisher thread disconnected before final publish ({err})"
                    );
                }
            }
        }
        if needs_final_sync
            || pub_tracker.has_pending_deltas()
            || (final_status != "running" && *last_published_status != final_status)
        {
            let delta_cells = pub_tracker.begin_publish();
            if let Err(err) = self.mailbox.push(make_final_req(delta_cells)) {
                eprintln!("[rust-bayes-explore] ERROR: failed to send final sync publish ({err})");
            } else {
                match self.rx.recv() {
                    Ok(Ok(_)) => pub_tracker.on_publish_ok(),
                    Ok(Err(err)) => {
                        let _ = pub_tracker.on_publish_err();
                        eprintln!(
                            "[rust-bayes-explore] ERROR: final sync publish retry failed: {err}"
                        );
                    }
                    Err(err) => eprintln!(
                        "[rust-bayes-explore] ERROR: publisher thread dropped final sync publish ({err})"
                    ),
                }
            }
        }
        self.mailbox.shutdown();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bayes_worker::CellUncertaintySummary;
    use crate::rules_lab::{RawCellAccumulator, RulesLabAxes, build_rules_lab_row};
    use lablife_lab::surrogate::{
        CartesianSpace, SweepAxesConfig, SweepConfig, SweepConstraints, SweepSamplerConfig,
        TargetRangeConfig,
    };

    fn mk_req(iter: u64, status: &'static str, keys: &[&str]) -> PubRequest {
        let sweep_cfg = SweepConfig {
            schema_version: 4,
            updated_at: "2026-12-31T00:00:00Z".to_owned(),
            updated_by: None,
            axes: SweepAxesConfig {
                board: vec!["open".to_owned()],
                hazard_move: vec!["ricochet".to_owned()],
                fresh_hex: vec!["off".to_owned()],
                goal_swap: vec!["blind-top".to_owned()],
                sanctuary_slot: vec!["none".to_owned()],
                sanctuary_mode: Vec::new(),
                luck: vec!["draw2-keep3".to_owned()],
                philosophy_mode: vec!["discard-blind-top".to_owned()],
                command: vec!["canon5".to_owned()],
                stealth_mode: vec!["white-only".to_owned()],
                charm_mode: vec!["flip-only".to_owned()],
                chapters_mode: vec!["off".to_owned()],
                side_hustle_mode: vec!["off".to_owned()],
                greed_reinvention: vec!["off".to_owned()],
            },
            target_range: TargetRangeConfig {
                min: 12,
                max: 28,
                coarse_step: 4,
            },
            constraints: SweepConstraints {
                require_coherent: true,
            },
            sampler: SweepSamplerConfig {
                max_cell_n: 60,
                frontier_alpha: 0.5,
                open_weight: 0.5,
                batch_games: 60,
            },
        };
        let space = CartesianSpace::from_sweep_config(sweep_cfg.clone()).expect("space");
        let ax = RulesLabAxes::canonical_baseline();
        let delta_cells = keys
            .iter()
            .map(|k| {
                let acc = RawCellAccumulator::new((*k).to_owned(), 4, 18);
                let row = build_rules_lab_row(
                    13,
                    k,
                    k,
                    &ax,
                    4,
                    18,
                    12,
                    acc.sym.finalize(),
                    None,
                    None,
                    None,
                );
                CellOutput {
                    cell_key: (*k).to_owned(),
                    row,
                    uncertainty: CellUncertaintySummary {
                        key: (*k).to_owned(),
                        players: 4,
                        target: 18,
                        games_per_match: 12,
                        sym_games: 12,
                        ec_games: 0,
                        cp_games: 0,
                        pol0_games: 0,
                        ec_block_count: 0,
                        ec_gap_se: None,
                        cp_block_count: 0,
                        cp_gap_se: None,
                        ec_margin_mean: None,
                        ec_margin_se: None,
                        ec_gap_margin_corr: None,
                        cp_margin_mean: None,
                        cp_margin_se: None,
                        cp_gap_margin_corr: None,
                        pol0_means: None,
                        sym_by_deal: Vec::new(),
                        pol0_by_deal: Vec::new(),
                        turns_se: None,
                        late_lc_se: None,
                        close_2nd_se: None,
                        ru_margin_se: None,
                        kl_se: None,
                        q_spread_se: None,
                        dead_ends_se: None,
                        voids_se: None,
                        sd_count: 0,
                        draw_count: 0,
                        sd_or_draw_count: Some(0),
                        vvl_tot: 0,
                        ded_tot: 0,
                        mv_tot: 0,
                        unclamp_tot: 0,
                        scoring_turn_tot: 0,
                        pturn_tot: 0,
                        max_fizzle_num: 0,
                        max_fizzle_den: 0,
                    },
                }
            })
            .collect();
        PubRequest {
            status,
            sweep_cfg,
            space,
            board_weights: HashMap::new(),
            delta_cells,
            iteration: iter,
            total_games: iter * 100,
            total_leaves: iter * 1000,
            last_evals_per_sec: 0.0,
            last_games_per_sec: 0.0,
            last_batch_summary: format!("iter {iter}"),
            last_config_warning: None,
            mechanic_totals: None,
        }
    }

    #[test]
    fn publish_mailbox_coalesces_latest_wins_preserves_deltas_and_drains_on_shutdown() {
        let mb = PublishMailbox::new();
        assert!(!mb.push(mk_req(1, "running", &["a", "b"])).expect("push 1"));
        assert!(mb.push(mk_req(2, "running", &["c"])).expect("push 2"));
        assert!(mb.push(mk_req(3, "complete", &["d", "e"])).expect("push 3"));

        mb.shutdown();
        assert!(
            mb.push(mk_req(4, "complete", &["f"])).is_err(),
            "push after shutdown must fail"
        );

        let merged = mb.pop().expect("shutdown must drain pending snapshot");
        assert_eq!(merged.iteration, 3);
        assert_eq!(merged.status, "complete");
        let keys: Vec<&str> = merged
            .delta_cells
            .iter()
            .map(|c| c.cell_key.as_str())
            .collect();
        assert_eq!(keys, vec!["a", "b", "c", "d", "e"]);
        assert!(mb.pop().is_none());
    }
}
