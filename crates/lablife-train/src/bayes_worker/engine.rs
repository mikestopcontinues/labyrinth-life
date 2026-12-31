use super::moments::CellVarStats;
use super::protocol::{
    BayesGameJob, BayesMatchKind, BayesTaskInput, CellJobWindow, OwnedStreamJob,
    RollingRateTracker, TelemetrySnapshot, TierAgents, WorkerResponse, build_owned_stream_jobs,
    push_cell_match_jobs, sort_jobs_lpt,
};
use super::wal::{
    BayesCellState, BayesWorkerState, build_cell_output, commit_batch_to_wal, fast_net_fingerprint,
    flush_and_compact_state, load_worker_state,
};
use super::{CellOutput, block_size_for_players, dup_deal_len_for_players};
use crate::eval::{AsyncSeatAgent, SingleGameStats, play_single_arena_game_async_ex};
use crate::gpu_eval::{BatchHandle, GpuEvalServer, GpuStreamingPool};
use crate::rules_lab::{
    RawCellAccumulator, RulesLabAxes, asha_cell_key, az_mcts_cfg, az_mcts_cfg_skill_clinch,
    count_rules_weight, try_build_ruleset_from_axes,
};
use anyhow::{Context, Result, anyhow, bail};
use lablife_ai::fast_net::FastNet;
use lablife_core::DeckGenerationConfig;
use lablife_rules::types::{CardDef, Power, RulesetSpec, default_canonical_deck};
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

pub struct PendingBayesBatch {
    batch_id: u64,
    started_at: Instant,
    leaves_before: u64,
    dispatches_before: u64,
    touched_keys: Vec<String>,
    sorted_jobs: Vec<BayesGameJob>,
    handle: Option<BatchHandle<Result<SingleGameStats>>>,
}

/// Persistent in-process Metal GPU batch engine shared by both `bayes-worker` (JSON IPC)
/// and `bayes-explore` (native zero-IPC Rust Bayesian Explorer).
pub struct BayesWorkerEngine {
    state: BayesWorkerState,
    _lock_file: File,
    sidecar_path: PathBuf,
    wal_path: PathBuf,
    wave: u8,
    max_submitted_batch_id: u64,
    /// CRITICAL drop order: `pool` MUST be declared BEFORE `server` so Rust drops & joins
    /// all streaming worker threads while `GpuEvalServer` is still alive!
    pool: GpuStreamingPool<OwnedStreamJob, Result<SingleGameStats>>,
    server: GpuEvalServer,
    warm_sec: f64,
    tiers: TierAgents,
    crn_decks: HashMap<(usize, usize), Arc<[CardDef]>>,
    in_flight_cells: HashSet<String>,
    telemetry: TelemetrySnapshot,
    rate_tracker: RollingRateTracker,
}

impl BayesWorkerEngine {
    pub fn new(
        net: &FastNet,
        state_dir: &Path,
        wave: u8,
        workers: usize,
        fibers_per_bank: usize,
    ) -> Result<Self> {
        std::fs::create_dir_all(state_dir)
            .with_context(|| format!("create bayes state dir {}", state_dir.display()))?;
        let lock_path = state_dir.join(".explorer.lock");
        let lock_file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .with_context(|| format!("open bayes state lockfile {}", lock_path.display()))?;
        lock_file.try_lock().map_err(|e| {
            anyhow!(
                "another explorer process holds exclusive lock on {} ({e})",
                lock_path.display()
            )
        })?;
        let sidecar_path = state_dir.join("bayes-cells.json");
        let wal_path = state_dir.join("bayes-wal.jsonl");
        let mut state = load_worker_state(&sidecar_path, &wal_path, true)?;
        let cur_hash = fast_net_fingerprint(net);
        if state.cells.is_empty() {
            state.checkpoint_hash = cur_hash;
        } else if state.checkpoint_hash != cur_hash {
            bail!(
                "Refusing to mix checkpoints in {}: persisted checkpoint_hash='{}' != loaded '{}'. Use a fresh --state-dir for a new AlphaZero model!",
                state_dir.display(),
                state.checkpoint_hash,
                cur_hash
            );
        }
        let max_submitted_batch_id = state.last_batch_id;
        eprintln!(
            "[bayes-worker] loaded {} persisted cells (batch_id={}, total_games={}) from {}",
            state.cells.len(),
            state.last_batch_id,
            state.total_games_run,
            state_dir.display()
        );
        let t_warm = Instant::now();
        let server = GpuEvalServer::spawn(net)?;
        let warm_sec = t_warm.elapsed().as_secs_f64();
        let pool = server.spawn_streaming_pool(
            workers,
            (2 * fibers_per_bank).max(16),
            |job: OwnedStreamJob, eval| async move {
                let label = job.kind.label();
                let collect_full = job.kind == BayesMatchKind::Sym;
                let deal_override =
                    if matches!(job.kind, BayesMatchKind::Sym | BayesMatchKind::PolProxy) {
                        None
                    } else {
                        Some(job.deal_idx)
                    };
                let mut stats = play_single_arena_game_async_ex(
                    label,
                    &job.agents,
                    &eval,
                    job.target,
                    &job.ruleset,
                    None,
                    job.deck,
                    job.game_idx,
                    deal_override,
                    collect_full,
                )
                .await?;
                if job.kind == BayesMatchKind::Mix && job.players == 6 {
                    stats.permute_agents(&[0, 3, 1, 4, 2, 5]);
                }
                Ok(stats)
            },
        )?;
        eprintln!(
            "[bayes-worker] {} GpuEvalServer + persistent streaming pool ready in {warm_sec:.2}s (workers={workers}, fibers/worker={})",
            server.backend_label(),
            (2 * fibers_per_bank).max(16)
        );
        Ok(Self {
            state,
            _lock_file: lock_file,
            sidecar_path,
            wal_path,
            wave,
            max_submitted_batch_id,
            pool,
            server,
            warm_sec,
            tiers: TierAgents {
                club_sym: AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.05)),
                exp0: AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(112, 1, 0.0)),
                clb0: AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(32, 1, 0.0)),
                pol0: AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0)),
            },
            crn_decks: HashMap::new(),
            in_flight_cells: HashSet::new(),
            telemetry: TelemetrySnapshot::new(Instant::now()),
            rate_tracker: RollingRateTracker::default(),
        })
    }

    #[must_use]
    pub fn ready_response(&self) -> WorkerResponse {
        let cells: Vec<CellOutput> = self
            .state
            .cells
            .iter()
            .filter_map(|(k, c)| build_cell_output(self.wave, k, c))
            .collect();
        WorkerResponse {
            ok: true,
            batch_id: self.state.last_batch_id,
            wall_sec: self.warm_sec,
            games_run: 0,
            leaves_run: 0,
            games_per_sec: 0.0,
            evals_per_sec: 0.0,
            avg_batch_size: 0.0,
            total_games_run: self.state.total_games_run,
            total_leaves_run: self.state.total_leaves_run,
            cells,
            error: None,
        }
    }

    #[must_use]
    pub fn status(&self) -> WorkerResponse {
        let cells: Vec<CellOutput> = self
            .state
            .cells
            .iter()
            .filter_map(|(k, c)| build_cell_output(self.wave, k, c))
            .collect();
        let (_, games_per_sec, evals_per_sec, avg_batch_size) = self.rate_tracker.current_rates();
        WorkerResponse {
            ok: true,
            batch_id: self.state.last_batch_id,
            wall_sec: 0.0,
            games_run: 0,
            leaves_run: 0,
            games_per_sec,
            evals_per_sec,
            avg_batch_size,
            total_games_run: self.state.total_games_run,
            total_leaves_run: self.state.total_leaves_run,
            cells,
            error: None,
        }
    }

    pub fn mechanic_totals(&self) -> crate::bayes_explorer::MechanicActivationTotals {
        let mut t = crate::bayes_explorer::MechanicActivationTotals::default();
        for cell in self.state.cells.values() {
            let g = cell.acc.sym.games;
            if g == 0 {
                continue;
            }
            let ax = &cell.axes;
            if ax.sanctuary_slot != "none" {
                if matches!(
                    ax.sanctuary_mode.as_str(),
                    "card-only" | "self-or-card" | "self-and-card"
                ) {
                    t.card_sanctuary_games += g;
                    t.card_sanctuary_uses += cell.acc.sym.sanc_card_sum.round() as u64;
                }
                if matches!(
                    ax.sanctuary_mode.as_str(),
                    "self-or-perim" | "self-and-perim" | "self-or-card" | "self-and-card"
                ) {
                    t.perim_self_sanctuary_games += g;
                    t.perim_self_sanctuary_uses +=
                        (cell.acc.sym.sanc_self_sum + cell.acc.sym.sanc_perim_sum).round() as u64;
                }
            }
            if ax.charm_mode == "peek-and-swap" {
                t.charm_peek_swap_games += g;
                t.charm_swaps += cell.acc.sym.charm_swaps_sum.round() as u64;
            }
            if ax.charm_mode == "flip-and-peek" {
                t.charm_flip_peek_games += g;
                t.charm_peeks += cell.acc.sym.charm_peeks_sum.round() as u64;
            }
            if ax.sanctuary_slot != "philosophy" {
                t.philosophy_active_games += g;
                t.philosophy_uses += cell.acc.sym.pwr_totals[Power::Philosophy.index()];
            }
            if ax.stealth_mode == "local-teleport" {
                t.local_teleport_games += g;
                t.local_teleport_stealth_uses += cell.acc.sym.pwr_totals[Power::Stealth.index()];
            }
            if matches!(ax.goal_swap.as_str(), "draw2-pick1" | "draw1-pick-hand") {
                t.void_swap_games += g;
                t.void_swaps += cell.acc.sym.void_swap_sum.round() as u64;
            }
        }
        t
    }

    pub fn flush_and_compact(&self) {
        flush_and_compact_state(&self.sidecar_path, &self.wal_path, &self.state);
    }

    pub fn run_batch(&mut self, batch_id: u64, tasks: &[BayesTaskInput]) -> WorkerResponse {
        match self.submit_batch(batch_id, tasks) {
            Ok(pending) => self.finish_batch(pending),
            Err(err_resp) => *err_resp,
        }
    }

    fn error_response(&self, batch_id: u64, err: String) -> WorkerResponse {
        WorkerResponse {
            ok: false,
            batch_id,
            wall_sec: 0.0,
            games_run: 0,
            leaves_run: 0,
            games_per_sec: 0.0,
            evals_per_sec: 0.0,
            avg_batch_size: 0.0,
            total_games_run: self.state.total_games_run,
            total_leaves_run: self.state.total_leaves_run,
            cells: Vec::new(),
            error: Some(err),
        }
    }

    /// Enqueues `tasks` into the persistent GPU fiber pool immediately without blocking,
    /// allowing the caller to overlap Batch `t` and Batch `t+1` with zero tail-drain stalls!
    pub fn submit_batch(
        &mut self,
        batch_id: u64,
        tasks: &[BayesTaskInput],
    ) -> Result<PendingBayesBatch, Box<WorkerResponse>> {
        if batch_id <= self.max_submitted_batch_id {
            return Err(Box::new(self.error_response(
                batch_id,
                format!(
                    "batch_id {batch_id} must be strictly greater than max_submitted_batch_id {}",
                    self.max_submitted_batch_id
                ),
            )));
        }

        // Phase 1: Pure validation BEFORE mutating `self.state.cells` — enforces in-flight cell
        // locking and block alignment so concurrent overlapping batches can NEVER corrupt a cell!
        let mut seen_cell_keys: HashSet<String> = HashSet::with_capacity(tasks.len());
        let mut validated: Vec<(
            String,
            RulesLabAxes,
            RulesetSpec,
            usize,
            usize,
            usize,
            usize,
        )> = Vec::with_capacity(tasks.len());
        let mut validation_err: Option<String> = None;

        for task in tasks {
            let p = task.players;
            let bsz = block_size_for_players(p);
            let cell_key = asha_cell_key(&task.id, p, task.target);
            if !seen_cell_keys.insert(cell_key.clone()) {
                validation_err = Some(format!(
                    "duplicate cell_key in batch #{batch_id}: {cell_key}"
                ));
                break;
            }
            if self.in_flight_cells.contains(&cell_key) {
                validation_err = Some(format!(
                    "cell_key already in flight in an overlapping batch: {cell_key}"
                ));
                break;
            }
            let existing = self.state.cells.get(&cell_key);
            let cur_sym = existing.map_or(0, |c| c.acc.sym.games);
            let cur_ec = existing.map_or(0, |c| c.acc.ec_games());
            let cur_cp = existing.map_or(0, |c| c.acc.cp_games());
            let cur_pol0 = existing.map_or(0, |c| c.var.pol0_turns.count);
            let cur_comp = existing.map_or(0, |c| c.acc.completed_games());

            let has_decoupled = task.target_n_sym.is_some()
                || task.target_n_ec.is_some()
                || task.target_n_cp.is_some()
                || task.target_n_pol0.is_some();

            let (want_sym, want_ec, want_cp, want_pol0) = if has_decoupled {
                (
                    task.target_n_sym.unwrap_or(cur_sym),
                    task.target_n_ec.unwrap_or(cur_ec),
                    task.target_n_cp.unwrap_or(cur_cp),
                    task.target_n_pol0.unwrap_or(cur_pol0),
                )
            } else {
                let desired_n = match task.target_n {
                    Some(tn) => tn,
                    None => cur_comp + task.add_games,
                };
                (desired_n, desired_n, desired_n, cur_pol0)
            };

            if want_ec > cur_ec && !want_ec.is_multiple_of(bsz) {
                validation_err = Some(format!(
                    "cell {cell_key}: want_ec={want_ec} must be a multiple of block_size({p})={bsz}"
                ));
                break;
            }
            if want_cp > cur_cp && !want_cp.is_multiple_of(bsz) {
                validation_err = Some(format!(
                    "cell {cell_key}: want_cp={want_cp} must be a multiple of block_size({p})={bsz}"
                ));
                break;
            }

            let mut norm_axes = task.axes.clone();
            norm_axes.rules_weight = count_rules_weight(&norm_axes);
            let rs = match try_build_ruleset_from_axes(&norm_axes) {
                Ok(rs) => rs,
                Err(err) => {
                    validation_err = Some(format!("cell {cell_key}: {err}"));
                    break;
                }
            };
            validated.push((
                cell_key, norm_axes, rs, want_sym, want_ec, want_cp, want_pol0,
            ));
        }

        if let Some(err) = validation_err {
            return Err(Box::new(self.error_response(batch_id, err)));
        }

        // Phase 2: Validation passed — insert missing cells, lock `in_flight_cells`, and build jobs.
        let mut rulesets: Vec<RulesetSpec> = Vec::with_capacity(validated.len());
        let mut touched_keys: Vec<String> = Vec::with_capacity(validated.len());
        let mut jobs: Vec<BayesGameJob> = Vec::new();

        for (ti, (task, (cell_key, norm_axes, rs, want_sym, want_ec, want_cp, want_pol0))) in
            tasks.iter().zip(validated).enumerate()
        {
            let p = task.players;
            let is_move_first = false;
            rulesets.push(rs);
            self.in_flight_cells.insert(cell_key.clone());
            let cell = self
                .state
                .cells
                .entry(cell_key.clone())
                .or_insert_with(|| BayesCellState {
                    id: task.id.clone(),
                    label: task.label.clone(),
                    axes: norm_axes,
                    acc: RawCellAccumulator::new(task.id.clone(), p, task.target),
                    var: CellVarStats::default(),
                });

            let win = CellJobWindow {
                spec_idx: ti,
                players: p,
                target: task.target,
                dup_len: dup_deal_len_for_players(p),
                is_move_first,
                cur_sym: cell.acc.sym.games,
                want_sym,
                cur_ec: cell.acc.ec.as_ref().map_or(0, |a| a.games),
                want_ec,
                cur_cp: cell.acc.cp.as_ref().map_or(0, |a| a.games),
                want_cp,
                cur_mix: cell.acc.mix.as_ref().map_or(0, |a| a.games),
                cur_pol0: cell.var.pol0_turns.count,
                want_pol0,
            };
            push_cell_match_jobs(&mut jobs, &cell_key, &win);
            touched_keys.push(cell_key);
        }

        for job in &jobs {
            if let std::collections::hash_map::Entry::Vacant(e) =
                self.crn_decks.entry((job.players, job.deal_idx))
            {
                let seed = format!("crn-{}p-g{}", job.players, job.deal_idx);
                match default_canonical_deck(&seed, DeckGenerationConfig::default()) {
                    Ok((deck, _)) => {
                        e.insert(deck);
                    }
                    Err(err) => {
                        for k in &touched_keys {
                            self.in_flight_cells.remove(k);
                        }
                        return Err(Box::new(self.error_response(
                            batch_id,
                            format!("canonical CRN deck {seed}: {err}"),
                        )));
                    }
                }
            }
        }

        let sorted_jobs = sort_jobs_lpt(jobs);
        let owned_jobs =
            build_owned_stream_jobs(&sorted_jobs, &rulesets, &self.crn_decks, &self.tiers);

        self.max_submitted_batch_id = batch_id;
        let now_submit = Instant::now();
        let has_gpu_work = !owned_jobs.is_empty();
        self.rate_tracker.on_submit(now_submit, has_gpu_work);
        let gs_before = self.server.stats();
        let handle = if has_gpu_work {
            Some(self.pool.submit_batch(owned_jobs))
        } else {
            None
        };

        Ok(PendingBayesBatch {
            batch_id,
            started_at: now_submit,
            leaves_before: gs_before.total_leaves,
            dispatches_before: gs_before.total_dispatches,
            touched_keys,
            sorted_jobs,
            handle,
        })
    }

    pub fn finish_batch(&mut self, pending: PendingBayesBatch) -> WorkerResponse {
        let PendingBayesBatch {
            batch_id,
            started_at,
            leaves_before,
            dispatches_before,
            mut touched_keys,
            sorted_jobs,
            handle,
        } = pending;

        let had_gpu_work = handle.is_some();
        let joined: Vec<Result<SingleGameStats>> = match handle {
            Some(h) => match h.join() {
                Ok(v) => v,
                Err(err) => {
                    for k in &touched_keys {
                        self.in_flight_cells.remove(k);
                    }
                    return self
                        .error_response(batch_id, format!("GPU batch join failed: {err:#}"));
                }
            },
            None => Vec::new(),
        };
        let mut results: Vec<SingleGameStats> = Vec::with_capacity(joined.len());
        for item in joined {
            match item {
                Ok(stats) => results.push(stats),
                Err(err) => {
                    for k in &touched_keys {
                        self.in_flight_cells.remove(k);
                    }
                    return self.error_response(batch_id, format!("arena game failed: {err:#}"));
                }
            }
        }

        let mut pairs: Vec<(BayesGameJob, SingleGameStats)> =
            sorted_jobs.into_iter().zip(results).collect();
        pairs.sort_by(|(a, _), (b, _)| {
            a.cell_key
                .cmp(&b.cell_key)
                .then((a.kind as u8).cmp(&(b.kind as u8)))
                .then(a.game_idx.cmp(&b.game_idx))
        });

        let games_run = pairs.len();
        for (job, res) in &pairs {
            let Some(cell) = self.state.cells.get_mut(&job.cell_key) else {
                for k in &touched_keys {
                    self.in_flight_cells.remove(k);
                }
                return self.error_response(
                    batch_id,
                    format!("missing bayes cell state for key {}", job.cell_key),
                );
            };
            match job.kind {
                BayesMatchKind::Sym => {
                    cell.acc.sym.push(res);
                    cell.var.push_sym(job.deal_idx, res);
                }
                BayesMatchKind::Ec => {
                    cell.acc.ec_mut().push(res);
                    cell.var.push_ec_2p(res);
                }
                BayesMatchKind::Cp => {
                    cell.acc.cp_mut().push(res);
                    cell.var.push_cp_2p(res);
                }
                BayesMatchKind::Mix => {
                    cell.acc.mix_mut().push(res);
                    cell.var.push_mix(job.players, res);
                }
                BayesMatchKind::PolProxy => {
                    cell.var.push_pol0(job.deal_idx, res);
                }
            }
        }

        // Release in-flight cell locks for every key belonging to this completed batch
        for k in &touched_keys {
            self.in_flight_cells.remove(k);
        }

        let now = Instant::now();
        let gs_now = self.server.stats();
        let td = self.telemetry.sample_delta(&gs_now, now);

        let _ = (leaves_before, dispatches_before);
        let leaves_run = td.leaves_delta;
        let (wall_sec, win_dt, games_per_sec, evals_per_sec, avg_batch_size) =
            self.rate_tracker.on_finish(
                now,
                started_at,
                had_gpu_work,
                games_run as u64,
                td.leaves_delta,
                td.dispatches_delta,
            );

        if let Err(err) = commit_batch_to_wal(
            &mut self.state,
            &self.wal_path,
            batch_id,
            games_run,
            leaves_run,
            &mut touched_keys,
        ) {
            return self.error_response(batch_id, format!("WAL commit failed: {err:#}"));
        }
        if batch_id.is_multiple_of(50) || games_run == 0 {
            self.flush_and_compact();
        }

        eprintln!(
            "[bayes-worker] batch #{batch_id}: +{games_run} games in {wall_sec:.1}s | rolling({win_dt:.1}s): {games_per_sec:.1} g/s | {evals_per_sec:.0} evals/s | avg B={avg_batch_size:.1} avgK={:.1} (gpu={:.0}% wait={:.0}% pack={:.0}%)",
            td.avg_k, td.gpu_pct, td.wait_pct, td.pack_pct,
        );

        let out_cells: Vec<CellOutput> = touched_keys
            .iter()
            .filter_map(|k| {
                self.state
                    .cells
                    .get(k)
                    .and_then(|c| build_cell_output(self.wave, k, c))
            })
            .collect();

        WorkerResponse {
            ok: true,
            batch_id,
            wall_sec,
            games_run,
            leaves_run,
            games_per_sec,
            evals_per_sec,
            avg_batch_size,
            total_games_run: self.state.total_games_run,
            total_leaves_run: self.state.total_leaves_run,
            cells: out_cells,
            error: None,
        }
    }
}
