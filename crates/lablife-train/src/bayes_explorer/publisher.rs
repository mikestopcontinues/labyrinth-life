use super::bgg::compute_bgg_gradients;
use super::snapshot_meta::compute_and_publish;
use super::types::{
    BayesExploreCliConfig, BggGradVec, ConvergencePoint, PubCmd, PubRequest, SnapshotCtx,
    SnapshotPlan, lookup_manifest_model_info, record_cell,
};
use crate::bayes_worker::CellOutput;
use crate::explorer_publish::PublishTracker;
use anyhow::{Context, Result, anyhow};
use lablife_audience::{AvatarCohortDeck, BggCqrModelV3};
use lablife_lab::surrogate::BoardId;
use lablife_store::mp::SweepSqliteWriter;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, mpsc};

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
    tx: mpsc::Sender<PubCmd>,
    rx: mpsc::Receiver<Result<SnapshotPlan>>,
    join: std::thread::JoinHandle<()>,
}

impl PublisherHandle {
    /// Spawns the dedicated non-blocking background publisher thread owning its own Tokio runtime,
    /// `SweepSqliteWriter`, `prep_pool`, and delta-updated `measured` map so the Metal GPU pipeline
    /// NEVER stalls waiting on surrogate refits or SQLite commits!
    pub(super) fn spawn(init: PublisherThreadInit) -> Result<Self> {
        let (tx, pub_rx) = mpsc::channel::<PubCmd>();
        let (plan_tx, rx) = mpsc::channel::<Result<SnapshotPlan>>();
        let join = std::thread::Builder::new()
            .name("labyrinth-bayes-publisher".to_owned())
            .spawn(move || {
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
                    while let Ok(cmd) = pub_rx.recv() {
                        match cmd {
                            PubCmd::Shutdown => break,
                            PubCmd::Publish(req) => {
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
                                } = *req;
                                let grad_key = (sweep_cfg.updated_at.clone(), space.total_configs);
                                if grad_key != last_grad_key {
                                    match compute_bgg_gradients(
                                        &space,
                                        &cohort_deck,
                                        cqr_model.as_deref(),
                                    ) {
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
                        }
                    }
                    sqlite_writer.close(true).await;
                });
            })
            .context("spawn background publisher thread")?;
        Ok(Self { tx, rx, join })
    }

    pub(super) fn publish_startup(&self, req: PubRequest) -> Result<SnapshotPlan> {
        self.tx
            .send(PubCmd::Publish(Box::new(req)))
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
        self.tx
            .send(PubCmd::Publish(Box::new(req)))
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
        self.tx
            .send(PubCmd::Publish(Box::new(req)))
            .map_err(|_| anyhow!("publisher thread exited unexpectedly"))
    }

    pub(super) fn finish_and_join(
        self,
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
            if let Err(err) = self
                .tx
                .send(PubCmd::Publish(Box::new(make_final_req(delta_cells))))
            {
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
        let _ = self.tx.send(PubCmd::Shutdown);
        let _ = self.join.join();
    }
}
