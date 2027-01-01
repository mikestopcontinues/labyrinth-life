use super::batch_builder::{InFlightBatch, build_batch_from_plan};
use super::bgg::{compute_bgg_gradients, discover_and_load_cqr_model};
use super::canaries::{MechanicActivationTotals, evaluate_batch_canaries};
use super::publisher::{PublisherHandle, PublisherThreadInit};
use super::snapshot_meta::{compute_and_publish, load_existing_loops_history};
use super::types::{
    BayesExploreCliConfig, PubRequest, SnapshotCtx, adaptive_publish_cadence,
    load_sweep_config_with_mtime, lookup_manifest_model_info, recommended_prep_threads,
    record_cell,
};
use crate::bayes_worker::{BayesWorkerEngine, CellOutput, load_persisted_cells_readonly};
use crate::explorer_publish::{
    PublishTracker, cell_match_counts, determine_publish_status, has_pending_priority_requests,
    load_priority_requests, prune_fulfilled_priority_requests,
};
use crate::trainer_guards::load_fast_net_from_checkpoint;
use anyhow::{Context, Result, anyhow};
use lablife_audience::AvatarCohortDeck;
use lablife_lab::surrogate::{
    BoardId, CartesianSpace, EXACT_ENUM_THRESHOLD, SweepConfig, rule_only_key, semantic_cell_key,
};
use lablife_store::io::spawn_shutdown_signal_listener;
use lablife_store::mp::SweepSqliteWriter;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

struct LiveLoopState {
    sweep_cfg: SweepConfig,
    sweep_mtime: Option<SystemTime>,
    space: CartesianSpace,
    board_weights: HashMap<BoardId, f64>,
    last_config_warning: Option<String>,
    iteration: u64,
    total_games: u64,
    total_leaves: u64,
    last_evals_per_sec: f64,
    last_games_per_sec: f64,
    last_batch_summary: String,
    last_published_status: &'static str,
    last_mechanic_totals: Option<MechanicActivationTotals>,
}

impl LiveLoopState {
    fn maybe_reload(&mut self, sweep_config_path: &Path) -> bool {
        let Ok(meta) = std::fs::metadata(sweep_config_path) else {
            return false;
        };
        let cur_mtime = meta.modified().ok();
        if cur_mtime == self.sweep_mtime {
            return false;
        }
        match load_sweep_config_with_mtime(sweep_config_path).and_then(|(next_cfg, mt)| {
            let next_space =
                CartesianSpace::from_sweep_config(next_cfg.clone()).map_err(|e| anyhow!(e))?;
            Ok((next_cfg, mt, next_space))
        }) {
            Ok((next_cfg, mt, next_space)) => {
                self.board_weights = next_space.board_weights();
                self.sweep_cfg = next_cfg;
                self.sweep_mtime = mt;
                self.space = next_space;
                self.last_config_warning = None;
                eprintln!(
                    "[rust-bayes-explore] Hot-reloaded sweep-config ({}): {} Cartesian configs (dim={}, cap={})",
                    self.sweep_cfg.updated_at,
                    self.space.total_configs,
                    self.space.feature_plan.dim,
                    self.sweep_cfg.sampler.max_cell_n
                );
                true
            }
            Err(err) => {
                self.last_config_warning =
                    Some(format!("Rejected invalid sweep-config edit: {err}"));
                self.sweep_mtime = cur_mtime;
                eprintln!(
                    "[rust-bayes-explore] {}",
                    self.last_config_warning.as_deref().unwrap_or("")
                );
                false
            }
        }
    }

    fn make_pub_request(&self, status: &'static str, delta_cells: Vec<CellOutput>) -> PubRequest {
        PubRequest {
            status,
            sweep_cfg: self.sweep_cfg.clone(),
            space: self.space.clone(),
            board_weights: self.board_weights.clone(),
            delta_cells,
            iteration: self.iteration,
            total_games: self.total_games,
            total_leaves: self.total_leaves,
            last_evals_per_sec: self.last_evals_per_sec,
            last_games_per_sec: self.last_games_per_sec,
            last_batch_summary: self.last_batch_summary.clone(),
            last_config_warning: self.last_config_warning.clone(),
            mechanic_totals: self.last_mechanic_totals.clone(),
        }
    }
}

fn collect_in_flight_keys(
    q: &VecDeque<InFlightBatch>,
    extra: Option<&HashSet<String>>,
) -> HashSet<String> {
    let mut out = HashSet::new();
    for b in q {
        out.extend(b.sem_keys.iter().cloned());
    }
    if let Some(ex) = extra {
        out.extend(ex.iter().cloned());
    }
    out
}

pub fn run_bayes_explore(cfg: &BayesExploreCliConfig) -> Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("build tokio current_thread runtime")?;
    rt.block_on(run_bayes_explore_async(cfg))
}

async fn run_bayes_explore_async(cfg: &BayesExploreCliConfig) -> Result<()> {
    let deck_raw = std::fs::read_to_string(&cfg.cohorts_path)
        .with_context(|| format!("read avatar cohorts from {}", cfg.cohorts_path.display()))?;
    let cohort_deck: AvatarCohortDeck =
        serde_json::from_str(&deck_raw).context("parse avatar-cohorts.json")?;
    let cohort_ids: Vec<String> = cohort_deck
        .cohorts
        .iter()
        .map(|c| c.cohort_id.clone())
        .collect();

    let (sweep_cfg, sweep_mtime) = load_sweep_config_with_mtime(&cfg.sweep_config_path)?;
    let space = CartesianSpace::from_sweep_config(sweep_cfg.clone()).map_err(|e| anyhow!(e))?;
    let board_weights = space.board_weights();

    eprintln!(
        "[rust-bayes-explore] Loaded sweep-config ({}): {} Cartesian configs ({}, dim={}, boards={}) | cap N<={} | alpha={:.2}",
        sweep_cfg.updated_at,
        space.total_configs,
        if space.total_configs > EXACT_ENUM_THRESHOLD {
            "LAZY"
        } else {
            "EXACT"
        },
        space.feature_plan.dim,
        space
            .boards
            .iter()
            .map(|b| b.as_str())
            .collect::<Vec<_>>()
            .join(","),
        sweep_cfg.sampler.max_cell_n,
        sweep_cfg.sampler.frontier_alpha
    );

    let mut live = LiveLoopState {
        sweep_cfg,
        sweep_mtime,
        space,
        board_weights,
        last_config_warning: None,
        iteration: 0,
        total_games: 0,
        total_leaves: 0,
        last_evals_per_sec: 0.0,
        last_games_per_sec: 0.0,
        last_batch_summary: "Initializing".to_owned(),
        last_published_status: "running",
        last_mechanic_totals: None,
    };

    let mut measured: BTreeMap<String, CellOutput> = BTreeMap::new();
    let mut carry_over_by_board: HashMap<BoardId, Vec<String>> =
        BoardId::ALL.into_iter().map(|b| (b, Vec::new())).collect();
    let (raw_other_loops, mut convergence_history) = load_existing_loops_history(&cfg.loops_path);

    if cfg.dry_run {
        for ext in ["", "-wal", "-shm"] {
            let p = PathBuf::from(format!("{}{ext}", cfg.sqlite_path.display()));
            if p.exists() {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    let mut engine: Option<BayesWorkerEngine> = None;
    if cfg.dry_run {
        if cfg.load_wal_in_dry_run && cfg.state_dir.exists() {
            let (b_id, tg, tl, cells) = load_persisted_cells_readonly(&cfg.state_dir, cfg.wave)?;
            live.iteration = b_id;
            live.total_games = tg;
            live.total_leaves = tl;
            for c in cells {
                record_cell(&mut measured, c);
            }
            live.last_batch_summary = format!(
                "Dry-run loaded {} WAL cells ({} games, iter {})",
                measured.len(),
                live.total_games,
                live.iteration
            );
            eprintln!("[rust-bayes-explore] {}", live.last_batch_summary);
        }
    } else {
        let net = load_fast_net_from_checkpoint(&cfg.checkpoint)?;
        let eng = BayesWorkerEngine::new(
            &net,
            &cfg.state_dir,
            cfg.wave,
            cfg.workers,
            cfg.fibers_per_bank,
        )?;
        let ready = eng.ready_response();
        live.iteration = ready.batch_id;
        live.total_games = ready.total_games_run;
        live.total_leaves = ready.total_leaves_run;
        for c in ready.cells {
            record_cell(&mut measured, c);
        }
        live.last_batch_summary = format!(
            "Resumed {} WAL cells ({} games, iter {})",
            measured.len(),
            live.total_games,
            live.iteration
        );
        eprintln!(
            "[rust-bayes-explore] In-process Metal engine ready in {:.1}s — {}",
            ready.wall_sec, live.last_batch_summary
        );
        live.last_mechanic_totals = Some(eng.mechanic_totals());
        engine = Some(eng);
    }

    let cqr_model = discover_and_load_cqr_model(&cfg.cohorts_path)?;
    let bgg_grad_by_p = compute_bgg_gradients(&live.space, &cohort_deck, cqr_model.as_deref())?;
    let initial_grad_key = (live.sweep_cfg.updated_at.clone(), live.space.total_configs);

    let total_cores = std::thread::available_parallelism().map_or(8, usize::from);
    let prep_threads = recommended_prep_threads(total_cores, cfg.workers);
    let prep_pool = rayon::ThreadPoolBuilder::new()
        .num_threads(prep_threads)
        .thread_name(|i| format!("labyrinth-prep-{i}"))
        .build()
        .with_context(|| format!("build dedicated {prep_threads}-thread surrogate prep pool"))?;
    eprintln!(
        "[rust-bayes-explore] Threading: workers={}, prep_pool={prep_threads} (host cores={total_cores})",
        cfg.workers
    );

    if cfg.dry_run {
        let mut sqlite_writer = SweepSqliteWriter::open(&cfg.sqlite_path).await?;
        let ckpt_sha = lookup_manifest_model_info(&cfg.checkpoint).map(|(_, sha)| sha);
        let run_meta = lablife_store::io::RunMetadata::capture(
            "lablife-az bayes-explore --dry-run",
            &serde_json::to_string(&live.sweep_cfg).unwrap_or_default(),
            ckpt_sha,
            None,
        );
        sqlite_writer.record_run_metadata(&run_meta).await?;
        let ctx = SnapshotCtx {
            status: "running",
            cfg,
            sweep_cfg: &live.sweep_cfg,
            space: &live.space,
            board_weights: &live.board_weights,
            measured: &measured,
            cohort_deck: &cohort_deck,
            cohort_ids: &cohort_ids,
            cqr_model: cqr_model.as_deref(),
            bgg_grad_by_p: &bgg_grad_by_p,
            raw_other_loops: &raw_other_loops,
            iteration: live.iteration,
            total_games: live.total_games,
            total_leaves: live.total_leaves,
            last_evals_per_sec: live.last_evals_per_sec,
            last_games_per_sec: live.last_games_per_sec,
            last_batch_summary: &live.last_batch_summary,
            last_config_warning: live.last_config_warning.as_deref(),
            mechanic_totals: live.last_mechanic_totals.as_ref(),
        };
        let _ = compute_and_publish(
            &prep_pool,
            &ctx,
            &mut carry_over_by_board,
            &mut sqlite_writer,
            &mut convergence_history,
        )
        .await?;
        sqlite_writer.close(true).await;
        let sz_mb = (std::fs::metadata(&cfg.sqlite_path)?.len() as f64) / (1024.0 * 1024.0);
        eprintln!(
            "[rust-bayes-explore] Dry-run SQLite published cleanly to {} ({sz_mb:.2} MB, {} Cartesian configs, dim={}).",
            cfg.sqlite_path.display(),
            live.space.total_configs,
            live.space.feature_plan.dim
        );
        return Ok(());
    }

    let stop_flag = Arc::new(AtomicBool::new(false));
    spawn_shutdown_signal_listener(Arc::clone(&stop_flag))?;

    let publisher = PublisherHandle::spawn(PublisherThreadInit {
        cfg: cfg.clone(),
        sweep_cfg_json: serde_json::to_string(&live.sweep_cfg).unwrap_or_default(),
        prep_pool,
        measured: measured.clone(),
        carry_over_by_board,
        cohort_deck,
        cohort_ids,
        cqr_model,
        bgg_grad_by_p,
        initial_grad_key,
        raw_other_loops,
        convergence_history,
    })?;

    let mut pub_tracker = PublishTracker::default();
    let unlimited_games = cfg.max_games == 0;
    let mut plan = publisher.publish_startup(live.make_pub_request("running", Vec::new()))?;

    let mut next_submit_id = live.iteration;
    let mut in_flight: VecDeque<InFlightBatch> = VecDeque::new();
    let mut batches_since_publish: u64 = 0;
    let priority_requests_path = cfg
        .sweep_config_path
        .with_file_name("priority-requests.json");

    while (!stop_flag.load(Ordering::SeqCst)
        && live.iteration < cfg.max_iterations
        && (unlimited_games || live.total_games < cfg.max_games))
        || !in_flight.is_empty()
    {
        publisher.harvest_bg(&mut plan, &mut pub_tracker, &mut live.last_published_status);

        if live.maybe_reload(&cfg.sweep_config_path) {
            publisher.drain_in_flight(&mut pub_tracker, "during reload")?;
            live.last_batch_summary = format!(
                "Applied updated Sweep Designer config ({} configs)",
                live.space.total_configs
            );
            let req = live.make_pub_request("running", pub_tracker.begin_publish());
            plan = publisher.publish_sync(req, &mut pub_tracker, "during reload")?;
            live.last_published_status = "running";
            batches_since_publish = 0;
        }

        let has_priority = has_pending_priority_requests(
            &priority_requests_path,
            &measured,
            live.sweep_cfg.sampler.max_cell_n,
        );
        if !plan.has_any_eligible && !has_priority && in_flight.is_empty() {
            publisher.drain_in_flight(&mut pub_tracker, "on complete")?;
            let req = live.make_pub_request("complete", pub_tracker.begin_publish());
            plan = publisher.publish_sync(req, &mut pub_tracker, "on complete")?;
            live.last_published_status = "complete";
            if !cfg.continuous {
                break;
            }
            while !stop_flag.load(Ordering::SeqCst) {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                if has_pending_priority_requests(
                    &priority_requests_path,
                    &measured,
                    live.sweep_cfg.sampler.max_cell_n,
                ) {
                    break;
                }
                if live.maybe_reload(&cfg.sweep_config_path) {
                    let req = live.make_pub_request("running", pub_tracker.begin_publish());
                    plan = publisher.publish_sync(req, &mut pub_tracker, "on idle reload")?;
                    live.last_published_status = "running";
                    batches_since_publish = 0;
                    break;
                }
            }
            continue;
        }

        let Some(eng) = engine.as_mut() else {
            return Err(anyhow!("engine missing in non-dry-run mode"));
        };

        // 1. Ensure we have an active batch running in the persistent GPU fiber pool
        let curr_batch = if let Some(b) = in_flight.pop_front() {
            b
        } else {
            next_submit_id += 1;
            let priority_reqs = load_priority_requests(&priority_requests_path);
            let active_keys = collect_in_flight_keys(&in_flight, None);
            let active_scouts = pub_tracker.active_scout_refresh();
            let active_rules = pub_tracker.active_rule_keys();
            let built = build_batch_from_plan(
                next_submit_id,
                &plan,
                &live.sweep_cfg,
                &live.space,
                &live.board_weights,
                &measured,
                &active_keys,
                &active_scouts,
                &active_rules,
                &priority_reqs,
            );
            if built.tasks.is_empty() {
                plan.has_any_eligible = false;
                continue;
            }
            eprintln!("[rust-bayes-explore] {}", built.summary);
            let pending = match eng.submit_batch(next_submit_id, &built.tasks) {
                Ok(p) => {
                    for t in &built.tasks {
                        pub_tracker.record_rule_key(rule_only_key(&t.axes));
                    }
                    p
                }
                Err(resp) => {
                    return Err(anyhow!(
                        "batch #{next_submit_id} submit failed: {}",
                        resp.error.unwrap_or_default()
                    ));
                }
            };
            InFlightBatch {
                batch_id: next_submit_id,
                summary: built.summary,
                sem_keys: built.sem_keys,
                pending,
            }
        };

        // 2. Deep streaming ring pipelining: keep up to 3 pipelined batches (~3,000 games) queued
        // behind `curr_batch` (~4,000 games total > 2,048 active fiber slots) so `StreamingQueue`
        // NEVER runs dry and workers NEVER hit a tail-drain collapse (`2000 -> 1` fibers)!
        let max_pipelined_ahead: usize = 3;
        while !stop_flag.load(Ordering::SeqCst)
            && next_submit_id < cfg.max_iterations
            && (unlimited_games || live.total_games < cfg.max_games)
            && (plan.has_any_eligible
                || has_pending_priority_requests(
                    &priority_requests_path,
                    &measured,
                    live.sweep_cfg.sampler.max_cell_n,
                ))
            && in_flight.len() < max_pipelined_ahead
        {
            let candidate_id = next_submit_id + 1;
            let priority_reqs = load_priority_requests(&priority_requests_path);
            let active_keys = collect_in_flight_keys(&in_flight, Some(&curr_batch.sem_keys));
            let active_scouts = pub_tracker.active_scout_refresh();
            let active_rules = pub_tracker.active_rule_keys();
            let built_next = build_batch_from_plan(
                candidate_id,
                &plan,
                &live.sweep_cfg,
                &live.space,
                &live.board_weights,
                &measured,
                &active_keys,
                &active_scouts,
                &active_rules,
                &priority_reqs,
            );
            if built_next.tasks.is_empty() {
                break;
            }
            next_submit_id = candidate_id;
            eprintln!("[rust-bayes-explore] [pipelined] {}", built_next.summary);
            match eng.submit_batch(next_submit_id, &built_next.tasks) {
                Ok(pending_next) => {
                    for t in &built_next.tasks {
                        pub_tracker.record_rule_key(rule_only_key(&t.axes));
                    }
                    in_flight.push_back(InFlightBatch {
                        batch_id: next_submit_id,
                        summary: built_next.summary,
                        sem_keys: built_next.sem_keys,
                        pending: pending_next,
                    });
                }
                Err(resp) => {
                    eprintln!(
                        "[rust-bayes-explore] Warning: pipelined batch #{next_submit_id} skipped: {}",
                        resp.error.unwrap_or_default()
                    );
                    break;
                }
            }
        }

        // 3. Finish `curr_batch` (non-blocking for `in_flight`!)
        let resp = eng.finish_batch(curr_batch.pending);
        if !resp.ok {
            return Err(anyhow!(
                "batch #{} failed: {}",
                curr_batch.batch_id,
                resp.error.unwrap_or_default()
            ));
        }
        live.iteration = curr_batch.batch_id;
        live.last_batch_summary = curr_batch.summary;
        live.total_games = resp.total_games_run;
        live.total_leaves = resp.total_leaves_run;
        live.last_evals_per_sec = resp.evals_per_sec;
        live.last_games_per_sec = resp.games_per_sec;
        live.last_mechanic_totals = Some(eng.mechanic_totals());
        let batch_canaries = evaluate_batch_canaries(&resp.cells);
        for c in resp.cells {
            let p_c = c.row.players.clamp(2, 6);
            let sk = semantic_cell_key(&c.row.axes, p_c, c.row.target);
            let (sym_n, ec_n, _) = cell_match_counts(&c);
            if sym_n > 0 && ec_n == 0 {
                pub_tracker.record_scout_refresh(sk);
            }
            pub_tracker.record_rule_key(rule_only_key(&c.row.axes));
            pub_tracker.record_delta(c.clone());
            record_cell(&mut measured, c);
        }
        prune_fulfilled_priority_requests(
            &priority_requests_path,
            &measured,
            live.sweep_cfg.sampler.max_cell_n,
        );
        if !batch_canaries.healthy {
            let first = batch_canaries
                .alerts
                .first()
                .map_or("unknown", |a| a.message.as_str());
            eprintln!(
                "[rust-bayes-explore] WARNING batch #{} canary alert (non_finite={} fizzle={} dead={} skew={} stall={}): {first}",
                curr_batch.batch_id,
                batch_canaries.non_finite_count,
                batch_canaries.high_fizzle_count,
                batch_canaries.dead_mechanic_count,
                batch_canaries.high_seat_skew_count,
                batch_canaries.high_stall_count,
            );
        }
        batches_since_publish += 1;

        publisher.harvest_bg(&mut plan, &mut pub_tracker, &mut live.last_published_status);

        let reloaded = live.maybe_reload(&cfg.sweep_config_path);
        let cap_reached = live.iteration >= cfg.max_iterations
            || (!unlimited_games && live.total_games >= cfg.max_games);
        let stopping_now =
            (stop_flag.load(Ordering::SeqCst) || cap_reached) && in_flight.is_empty();
        let publish_cadence = adaptive_publish_cadence(measured.len());
        let has_prio_now = has_pending_priority_requests(
            &priority_requests_path,
            &measured,
            live.sweep_cfg.sampler.max_cell_n,
        );

        if reloaded || stopping_now {
            publisher.drain_in_flight(&mut pub_tracker, "on sync")?;
            let next_status = determine_publish_status(
                stop_flag.load(Ordering::SeqCst),
                cap_reached,
                in_flight.is_empty(),
            );
            let req = live.make_pub_request(next_status, pub_tracker.begin_publish());
            plan = publisher.publish_sync(req, &mut pub_tracker, "on sync")?;
            live.last_published_status = next_status;
            batches_since_publish = 0;
        } else if !stop_flag.load(Ordering::SeqCst)
            && !pub_tracker.is_in_flight()
            && (batches_since_publish >= publish_cadence || has_prio_now)
        {
            // Fire-and-forget onto the background publisher thread: GPU keeps running at 100%!
            let req = live.make_pub_request("running", pub_tracker.begin_publish());
            publisher.fire_bg(req)?;
            batches_since_publish = 0;
        }
    }

    let cap_or_exhausted = live.iteration >= cfg.max_iterations
        || (!unlimited_games && live.total_games >= cfg.max_games)
        || !plan.has_any_eligible;
    let final_status =
        determine_publish_status(stop_flag.load(Ordering::SeqCst), cap_or_exhausted, true);
    let mut last_status = live.last_published_status;
    publisher.finish_and_join(&mut pub_tracker, &mut last_status, final_status, |deltas| {
        live.make_pub_request(final_status, deltas)
    });
    if let Some(eng) = engine.as_ref() {
        eng.flush_and_compact();
    }
    Ok(())
}
