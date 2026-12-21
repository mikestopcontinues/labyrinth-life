use crate::eval::{
    play_single_arena_game_async_ex, ArenaMatchAccumulator, AsyncSeatAgent, SingleGameStats,
};
use crate::gpu_eval::GpuEvalServer;
use crate::model::FastNet;
use crate::v7_lab::{
    asha_cell_key, atomic_write_json, az_mcts_cfg, build_ruleset_from_axes, build_v7_lab_row,
    count_rules_weight, RawCellAccumulator, V7Axes, V7LabRow,
};
use labyrinth_deck::DeckGenerationConfig;
use labyrinth_rules::types::{default_canonical_deck, CardDef};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

/// Minimum seat-balanced & duplicate-deal-complete increment for player count `p`.
/// - 2P: 4 games (2 paired `[E,C]`/`[C,E]` duplicate blocks; divisible by 2)
/// - 3P: 6 games (2 full 3-seat duplicate blocks; divisible by 3)
/// - 4P: 4 games (1 full 4-seat duplicate block; divisible by 4)
/// - 5P: 5 games (1 full 5-seat duplicate block; divisible by 5)
/// - 6P: 6 games (2 interleaved `[E,C,P,E,C,P]` 3-game duplicate blocks; divisible by 6)
#[must_use]
pub const fn block_size_for_players(players: usize) -> usize {
    match players {
        3 | 6 => 6,
        5 => 5,
        _ => 4,
    }
}

/// Number of games sharing a single duplicate deal in skill matches (`Ec`/`Cp`/`Mix`).
#[must_use]
pub const fn dup_deal_len_for_players(players: usize) -> usize {
    match players {
        3 | 6 => 3,
        4 => 4,
        5 => 5,
        _ => 2,
    }
}

/// Running second-moment sufficient statistics (`n, sum, sum_sq`) for empirical SE calculation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RunningMoments {
    pub count: usize,
    pub sum: f64,
    pub sum_sq: f64,
}

impl RunningMoments {
    #[inline]
    pub fn push(&mut self, x: f64) {
        self.count += 1;
        self.sum += x;
        self.sum_sq += x * x;
    }

    #[must_use]
    pub fn sample_variance(&self) -> Option<f64> {
        if self.count < 2 {
            return None;
        }
        let n = self.count as f64;
        let mean = self.sum / n;
        let ss = (self.sum_sq - n * mean * mean).max(0.0);
        Some(ss / (n - 1.0))
    }

    #[must_use]
    pub fn se(&self) -> Option<f64> {
        self.sample_variance()
            .map(|v| (v / (self.count as f64)).sqrt())
    }
}

/// Per-cell empirical variance & binomial count sufficient statistics so the TypeScript
/// Bayesian posterior computes exact empirical SEs (including duplicate-deal block SEs!)
/// without relying on a single hardcoded global noise constant.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CellVarStats {
    pub sym_turns: RunningMoments,
    pub sym_late_lc: RunningMoments,
    pub sym_close_2nd: RunningMoments,
    pub sym_ru_margin: RunningMoments,
    pub sym_kl: RunningMoments,
    pub sym_q_spread: RunningMoments,
    pub sym_dead_ends: RunningMoments,
    pub sym_voids: RunningMoments,
    /// Per-duplicate-deal-block `exp_minus_clb_rank` moments (seat + deal luck canceled within block!).
    pub ec_gap_blocks: RunningMoments,
    /// Per-duplicate-deal-block `clb_minus_pol_rank` moments (seat + deal luck canceled within block!).
    pub cp_gap_blocks: RunningMoments,
    /// Partial in-progress block accumulator (always empty after any `block_size_for_players`-aligned batch).
    #[serde(default)]
    pending_ec_sum: f64,
    #[serde(default)]
    pending_ec_cnt: usize,
    #[serde(default)]
    pending_cp_sum: f64,
    #[serde(default)]
    pending_cp_cnt: usize,
}

impl CellVarStats {
    fn push_sym(&mut self, s: &SingleGameStats) {
        self.sym_turns.push(f64::from(s.turns()));
        self.sym_late_lc.push(f64::from(s.late_lead_changes()));
        self.sym_close_2nd.push(f64::from(s.close_tension_2nd()));
        self.sym_ru_margin.push(f64::from(s.runner_up_margin()));
        self.sym_kl.push(f64::from(s.avg_kl()));
        self.sym_q_spread.push(f64::from(s.avg_q_spread()));
        self.sym_dead_ends.push(f64::from(s.dead_ends()));
        self.sym_voids.push(f64::from(s.voids()));
    }

    fn push_ec_2p(&mut self, s: &SingleGameStats) {
        let gap = 2.0 * f64::from(s.rank_scores()[0]) - 1.0;
        self.pending_ec_sum += gap;
        self.pending_ec_cnt += 1;
        if self.pending_ec_cnt >= 2 {
            self.ec_gap_blocks
                .push(self.pending_ec_sum / (self.pending_ec_cnt as f64));
            self.pending_ec_sum = 0.0;
            self.pending_ec_cnt = 0;
        }
    }

    fn push_cp_2p(&mut self, s: &SingleGameStats) {
        let gap = 2.0 * f64::from(s.rank_scores()[0]) - 1.0;
        self.pending_cp_sum += gap;
        self.pending_cp_cnt += 1;
        if self.pending_cp_cnt >= 2 {
            self.cp_gap_blocks
                .push(self.pending_cp_sum / (self.pending_cp_cnt as f64));
            self.pending_cp_sum = 0.0;
            self.pending_cp_cnt = 0;
        }
    }

    fn push_mix(&mut self, players: usize, s: &SingleGameStats) {
        let r = s.rank_scores();
        let (ec_gap, cp_gap) = match players {
            3 => (
                (f64::from(r[0]) - f64::from(r[1])) / 0.50,
                (f64::from(r[1]) - f64::from(r[2])) / 0.50,
            ),
            4 => {
                let c = f64::midpoint(f64::from(r[1]), f64::from(r[2]));
                ((f64::from(r[0]) - c) / 0.50, (c - f64::from(r[3])) / 0.50)
            }
            5 => {
                let c = f64::midpoint(f64::from(r[1]), f64::from(r[2]));
                let p = f64::midpoint(f64::from(r[3]), f64::from(r[4]));
                ((f64::from(r[0]) - c) / 0.375, (c - p) / 0.50)
            }
            _ => {
                let e = f64::midpoint(f64::from(r[0]), f64::from(r[1]));
                let c = f64::midpoint(f64::from(r[2]), f64::from(r[3]));
                let p = f64::midpoint(f64::from(r[4]), f64::from(r[5]));
                ((e - c) / 0.40, (c - p) / 0.40)
            }
        };
        let dup_len = dup_deal_len_for_players(players);
        self.pending_ec_sum += ec_gap;
        self.pending_ec_cnt += 1;
        self.pending_cp_sum += cp_gap;
        self.pending_cp_cnt += 1;
        if self.pending_ec_cnt >= dup_len {
            self.ec_gap_blocks
                .push(self.pending_ec_sum / (self.pending_ec_cnt as f64));
            self.cp_gap_blocks
                .push(self.pending_cp_sum / (self.pending_cp_cnt as f64));
            self.pending_ec_sum = 0.0;
            self.pending_ec_cnt = 0;
            self.pending_cp_sum = 0.0;
            self.pending_cp_cnt = 0;
        }
    }
}

/// Compact per-cell uncertainty summary returned alongside `V7LabRow` so the TypeScript
/// Bayesian posterior has exact empirical SEs & binomial denominators for every metric.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CellUncertaintySummary {
    pub key: String,
    pub players: usize,
    pub target: i16,
    pub games_per_match: usize,
    pub ec_block_count: usize,
    pub ec_gap_se: Option<f64>,
    pub cp_block_count: usize,
    pub cp_gap_se: Option<f64>,
    pub turns_se: Option<f64>,
    pub late_lc_se: Option<f64>,
    pub close_2nd_se: Option<f64>,
    pub ru_margin_se: Option<f64>,
    pub kl_se: Option<f64>,
    pub q_spread_se: Option<f64>,
    pub dead_ends_se: Option<f64>,
    pub voids_se: Option<f64>,
    // Exact binomial/Poisson counts for Beta/Gamma conjugate posterior shrinkage
    pub sd_count: u32,
    pub draw_count: u32,
    pub vvl_tot: u64,
    pub ded_tot: u64,
    pub mv_tot: u64,
    pub unclamp_tot: u64,
    pub pturn_tot: u64,
    pub max_fizzle_num: u64,
    pub max_fizzle_den: u64,
}

impl CellUncertaintySummary {
    fn from_cell(key: String, acc: &RawCellAccumulator, var: &CellVarStats) -> Self {
        let mut max_fz = -1.0f64;
        let mut max_fz_num = 0u64;
        let mut max_fz_den = 0u64;
        for i in 0..16 {
            let num = acc.sym.forced_pwr_fizzle_totals[i];
            let den = acc.sym.pwr_totals[i] + num;
            if den >= 10 {
                let rate = (num as f64) / (den as f64);
                if rate > max_fz {
                    max_fz = rate;
                    max_fz_num = num;
                    max_fz_den = den;
                }
            }
        }
        Self {
            key,
            players: acc.players,
            target: acc.target,
            games_per_match: acc.completed_games(),
            ec_block_count: var.ec_gap_blocks.count,
            ec_gap_se: var.ec_gap_blocks.se(),
            cp_block_count: var.cp_gap_blocks.count,
            cp_gap_se: var.cp_gap_blocks.se(),
            turns_se: var.sym_turns.se(),
            late_lc_se: var.sym_late_lc.se(),
            close_2nd_se: var.sym_close_2nd.se(),
            ru_margin_se: var.sym_ru_margin.se(),
            kl_se: var.sym_kl.se(),
            q_spread_se: var.sym_q_spread.se(),
            dead_ends_se: var.sym_dead_ends.se(),
            voids_se: var.sym_voids.se(),
            sd_count: acc.sym.sd_sum.round() as u32,
            draw_count: acc.sym.draw_sum.round() as u32,
            vvl_tot: acc.sym.vvl_tot,
            ded_tot: acc.sym.ded_tot,
            mv_tot: acc.sym.mv_tot,
            unclamp_tot: acc.sym.unclamp_tot,
            pturn_tot: acc.sym.pturn_tot,
            max_fizzle_num: max_fz_num,
            max_fizzle_den: max_fz_den,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BayesCellState {
    id: String,
    label: String,
    axes: V7Axes,
    acc: RawCellAccumulator,
    var: CellVarStats,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct BayesWorkerState {
    last_batch_id: u64,
    total_games_run: u64,
    total_leaves_run: u64,
    cells: BTreeMap<String, BayesCellState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WalEntry {
    batch_id: u64,
    games_run: usize,
    leaves_run: u64,
    updated_cells: Vec<(String, BayesCellState)>,
}

#[derive(Debug, Clone, Deserialize)]
struct BayesTaskInput {
    id: String,
    label: String,
    axes: V7Axes,
    players: usize,
    target: i16,
    /// Target total `games_per_match` for this cell, OR incremental games to add if `target_n` is absent.
    #[serde(default)]
    add_games: usize,
    #[serde(default)]
    target_n: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum WorkerRequest {
    Status,
    Batch {
        batch_id: u64,
        tasks: Vec<BayesTaskInput>,
    },
    Shutdown,
}

#[derive(Debug, Clone, Serialize)]
struct CellOutput {
    cell_key: String,
    row: V7LabRow,
    uncertainty: CellUncertaintySummary,
}

#[derive(Debug, Clone, Serialize)]
struct WorkerResponse {
    ok: bool,
    batch_id: u64,
    wall_sec: f64,
    games_run: usize,
    leaves_run: u64,
    evals_per_sec: f64,
    avg_batch_size: f64,
    total_games_run: u64,
    total_leaves_run: u64,
    cells: Vec<CellOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BayesMatchKind {
    Sym,
    Ec,
    Cp,
    Mix,
}

impl BayesMatchKind {
    const fn label(self) -> &'static str {
        match self {
            Self::Sym => "crn-sym",
            Self::Ec => "crn-ec",
            Self::Cp => "crn-cp",
            Self::Mix => "crn-mix",
        }
    }
}

struct BayesGameJob {
    cell_key: String,
    spec_idx: usize,
    players: usize,
    target: i16,
    kind: BayesMatchKind,
    game_idx: usize,
    deal_idx: usize,
}

fn truncate_wal(wal_path: &Path) {
    if wal_path.exists() {
        let f = OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(wal_path)
            .expect("truncate bayes wal");
        f.sync_data().expect("fsync truncated bayes wal");
    }
}

fn load_worker_state(sidecar_path: &Path, wal_path: &Path) -> BayesWorkerState {
    let mut state: BayesWorkerState = if sidecar_path.exists()
        && std::fs::metadata(sidecar_path).is_ok_and(|m| m.len() > 0)
    {
        let raw = std::fs::read_to_string(sidecar_path).expect("read bayes sidecar");
        serde_json::from_str(&raw).expect("parse bayes sidecar")
    } else {
        BayesWorkerState::default()
    };

    if wal_path.exists() {
        let file = File::open(wal_path).expect("open bayes wal");
        let reader = BufReader::new(file);
        let mut replayed = 0usize;
        for line in reader.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<WalEntry>(trimmed)
                && entry.batch_id > state.last_batch_id
            {
                state.last_batch_id = entry.batch_id;
                state.total_games_run += entry.games_run as u64;
                state.total_leaves_run += entry.leaves_run;
                for (k, cell) in entry.updated_cells {
                    state.cells.insert(k, cell);
                }
                replayed += 1;
            }
        }
        if replayed > 0 {
            eprintln!(
                "[bayes-worker] replayed {replayed} WAL batches (now at batch_id={}, {} cells)",
                state.last_batch_id,
                state.cells.len()
            );
            atomic_write_json(sidecar_path, &state);
            truncate_wal(wal_path);
        }
    }
    state
}

fn append_wal_entry(wal_path: &Path, entry: &WalEntry) {
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(wal_path)
        .expect("open bayes wal for append");
    let line = serde_json::to_string(entry).expect("serialize wal entry");
    writeln!(f, "{line}").expect("write wal line");
    f.sync_data().expect("fsync bayes wal");
}

fn build_cell_output(wave: u8, cell_key: &str, cell: &BayesCellState) -> Option<CellOutput> {
    let n_done = cell.acc.completed_games();
    if n_done == 0 {
        return None;
    }
    let r_sym = cell.acc.sym.finalize();
    let r_ec = cell.acc.ec.as_ref().map(ArenaMatchAccumulator::finalize);
    let r_cp = cell.acc.cp.as_ref().map(ArenaMatchAccumulator::finalize);
    let r_mix = cell.acc.mix.as_ref().map(ArenaMatchAccumulator::finalize);
    let row = build_v7_lab_row(
        wave,
        &cell.id,
        &cell.label,
        &cell.axes,
        cell.acc.players,
        cell.acc.target,
        n_done,
        r_sym,
        r_ec.as_ref(),
        r_cp.as_ref(),
        r_mix.as_ref(),
    );
    let uncertainty = CellUncertaintySummary::from_cell(cell_key.to_string(), &cell.acc, &cell.var);
    Some(CellOutput {
        cell_key: cell_key.to_string(),
        row,
        uncertainty,
    })
}

/// Persistent Metal GPU batch worker for the Streaming Rate-Shrunk Bayesian Explorer.
/// Warms up `GpuEvalServer` ONCE (~26s), then serves continuous ~15-20s micro-batches over
/// line-delimited JSON stdin/stdout with duplicate-deal skill pairing and crash-safe WAL persistence.
pub fn run_bayes_worker(
    net: &FastNet,
    state_dir: &Path,
    wave: u8,
    workers: usize,
    fibers_per_bank: usize,
) {
    std::fs::create_dir_all(state_dir).expect("create bayes state dir");
    let sidecar_path = state_dir.join("bayes-cells.json");
    let wal_path = state_dir.join("bayes-wal.jsonl");

    let mut state = load_worker_state(&sidecar_path, &wal_path);
    eprintln!(
        "[bayes-worker] loaded {} persisted cells (batch_id={}, total_games={}) from {}",
        state.cells.len(),
        state.last_batch_id,
        state.total_games_run,
        state_dir.display()
    );

    let t_warm = Instant::now();
    let server = GpuEvalServer::spawn(net);
    eprintln!(
        "[bayes-worker] Metal F32 GpuEvalServer ready in {:.2}s (workers={workers}, fibers/bank={fibers_per_bank})",
        t_warm.elapsed().as_secs_f64()
    );

    let club_sym = AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.05));
    let exp0 = AsyncSeatAgent::AlphaZero(az_mcts_cfg(112, 1, 0.0));
    let clb0 = AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.0));
    let pol0 = AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0));

    let mut crn_decks: HashMap<(usize, usize), Arc<[CardDef]>> = HashMap::new();
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();

    // Emit ready banner as first JSON line with all currently persisted cells so controller resumes seamlessly!
    let existing_cells: Vec<CellOutput> = state
        .cells
        .iter()
        .filter_map(|(k, c)| build_cell_output(wave, k, c))
        .collect();
    let ready_resp = WorkerResponse {
        ok: true,
        batch_id: state.last_batch_id,
        wall_sec: t_warm.elapsed().as_secs_f64(),
        games_run: 0,
        leaves_run: 0,
        evals_per_sec: 0.0,
        avg_batch_size: 0.0,
        total_games_run: state.total_games_run,
        total_leaves_run: state.total_leaves_run,
        cells: existing_cells,
        error: None,
    };
    writeln!(
        stdout,
        "{}",
        serde_json::to_string(&ready_resp).expect("serialize ready resp")
    )
    .expect("write ready resp");
    stdout.flush().expect("flush ready resp");

    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: WorkerRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let err_resp = WorkerResponse {
                    ok: false,
                    batch_id: state.last_batch_id,
                    wall_sec: 0.0,
                    games_run: 0,
                    leaves_run: 0,
                    evals_per_sec: 0.0,
                    avg_batch_size: 0.0,
                    total_games_run: state.total_games_run,
                    total_leaves_run: state.total_leaves_run,
                    cells: Vec::new(),
                    error: Some(format!("invalid request JSON: {e}")),
                };
                writeln!(
                    stdout,
                    "{}",
                    serde_json::to_string(&err_resp).expect("serialize err resp")
                )
                .expect("write err resp");
                stdout.flush().expect("flush err resp");
                continue;
            }
        };

        match req {
            WorkerRequest::Shutdown => {
                atomic_write_json(&sidecar_path, &state);
                truncate_wal(&wal_path);
                let resp = WorkerResponse {
                    ok: true,
                    batch_id: state.last_batch_id,
                    wall_sec: 0.0,
                    games_run: 0,
                    leaves_run: 0,
                    evals_per_sec: 0.0,
                    avg_batch_size: 0.0,
                    total_games_run: state.total_games_run,
                    total_leaves_run: state.total_leaves_run,
                    cells: Vec::new(),
                    error: None,
                };
                writeln!(
                    stdout,
                    "{}",
                    serde_json::to_string(&resp).expect("serialize shutdown resp")
                )
                .expect("write shutdown resp");
                stdout.flush().expect("flush shutdown resp");
                break;
            }
            WorkerRequest::Status => {
                let all_cells: Vec<CellOutput> = state
                    .cells
                    .iter()
                    .filter_map(|(k, c)| build_cell_output(wave, k, c))
                    .collect();
                let resp = WorkerResponse {
                    ok: true,
                    batch_id: state.last_batch_id,
                    wall_sec: 0.0,
                    games_run: 0,
                    leaves_run: 0,
                    evals_per_sec: 0.0,
                    avg_batch_size: 0.0,
                    total_games_run: state.total_games_run,
                    total_leaves_run: state.total_leaves_run,
                    cells: all_cells,
                    error: None,
                };
                writeln!(
                    stdout,
                    "{}",
                    serde_json::to_string(&resp).expect("serialize status resp")
                )
                .expect("write status resp");
                stdout.flush().expect("flush status resp");
            }
            WorkerRequest::Batch { batch_id, tasks } => {
                if batch_id <= state.last_batch_id {
                    let resp = WorkerResponse {
                        ok: false,
                        batch_id,
                        wall_sec: 0.0,
                        games_run: 0,
                        leaves_run: 0,
                        evals_per_sec: 0.0,
                        avg_batch_size: 0.0,
                        total_games_run: state.total_games_run,
                        total_leaves_run: state.total_leaves_run,
                        cells: Vec::new(),
                        error: Some(format!(
                            "batch_id {batch_id} must be strictly greater than last_batch_id {}",
                            state.last_batch_id
                        )),
                    };
                    writeln!(
                        stdout,
                        "{}",
                        serde_json::to_string(&resp).expect("serialize err resp")
                    )
                    .expect("write err resp");
                    stdout.flush().expect("flush err resp");
                    continue;
                }
                let mut rulesets: Vec<labyrinth_rules::types::RulesetConfig> =
                    Vec::with_capacity(tasks.len());
                let mut touched_keys: Vec<String> = Vec::with_capacity(tasks.len());
                let mut seen_cell_keys: std::collections::HashSet<String> =
                    std::collections::HashSet::with_capacity(tasks.len());
                let mut jobs: Vec<BayesGameJob> = Vec::new();
                let mut validation_err: Option<String> = None;

                for (ti, task) in tasks.iter().enumerate() {
                    let p = task.players;
                    let bsz = block_size_for_players(p);
                    let mut norm_axes = task.axes.clone();
                    norm_axes.rules_weight = count_rules_weight(&norm_axes);
                    let rs = build_ruleset_from_axes(&norm_axes);
                    rulesets.push(rs);

                    let cell_key = asha_cell_key(&task.id, p, task.target);
                    if !seen_cell_keys.insert(cell_key.clone()) {
                        validation_err = Some(format!(
                            "duplicate cell_key in batch #{batch_id}: {cell_key}"
                        ));
                        break;
                    }
                    let cell = state.cells.entry(cell_key.clone()).or_insert_with(|| {
                        BayesCellState {
                            id: task.id.clone(),
                            label: task.label.clone(),
                            axes: norm_axes,
                            acc: RawCellAccumulator::new(task.id.clone(), p, task.target),
                            var: CellVarStats::default(),
                        }
                    });
                    let cur_n = cell.acc.completed_games();
                    let desired_n = match task.target_n {
                        Some(tn) => tn,
                        None => cur_n + task.add_games,
                    };
                    if desired_n <= cur_n {
                        touched_keys.push(cell_key);
                        continue;
                    }
                    if !desired_n.is_multiple_of(bsz) {
                        validation_err = Some(format!(
                            "cell {cell_key}: desired_n={desired_n} must be a multiple of block_size({p})={bsz}"
                        ));
                        break;
                    }
                    let dup_len = dup_deal_len_for_players(p);
                    for g in cell.acc.sym.games..desired_n {
                        jobs.push(BayesGameJob {
                            cell_key: cell_key.clone(),
                            spec_idx: ti,
                            players: p,
                            target: task.target,
                            kind: BayesMatchKind::Sym,
                            game_idx: g,
                            deal_idx: g,
                        });
                    }
                    if p == 2 {
                        let ec_done = cell.acc.ec.as_ref().map_or(0, |a| a.games);
                        for g in ec_done..desired_n {
                            jobs.push(BayesGameJob {
                                cell_key: cell_key.clone(),
                                spec_idx: ti,
                                players: 2,
                                target: task.target,
                                kind: BayesMatchKind::Ec,
                                game_idx: g,
                                deal_idx: g / dup_len,
                            });
                        }
                        let cp_done = cell.acc.cp.as_ref().map_or(0, |a| a.games);
                        for g in cp_done..desired_n {
                            jobs.push(BayesGameJob {
                                cell_key: cell_key.clone(),
                                spec_idx: ti,
                                players: 2,
                                target: task.target,
                                kind: BayesMatchKind::Cp,
                                game_idx: g,
                                deal_idx: g / dup_len,
                            });
                        }
                    } else {
                        let mix_done = cell.acc.mix.as_ref().map_or(0, |a| a.games);
                        for g in mix_done..desired_n {
                            jobs.push(BayesGameJob {
                                cell_key: cell_key.clone(),
                                spec_idx: ti,
                                players: p,
                                target: task.target,
                                kind: BayesMatchKind::Mix,
                                game_idx: g,
                                deal_idx: g / dup_len,
                            });
                        }
                    }
                    touched_keys.push(cell_key);
                }

                if let Some(err) = validation_err {
                    let resp = WorkerResponse {
                        ok: false,
                        batch_id,
                        wall_sec: 0.0,
                        games_run: 0,
                        leaves_run: 0,
                        evals_per_sec: 0.0,
                        avg_batch_size: 0.0,
                        total_games_run: state.total_games_run,
                        total_leaves_run: state.total_leaves_run,
                        cells: Vec::new(),
                        error: Some(err),
                    };
                    writeln!(
                        stdout,
                        "{}",
                        serde_json::to_string(&resp).expect("serialize err resp")
                    )
                    .expect("write err resp");
                    stdout.flush().expect("flush err resp");
                    continue;
                }

                // Lazily populate CRN decks for every unique (players, deal_idx) in this batch
                for job in &jobs {
                    crn_decks.entry((job.players, job.deal_idx)).or_insert_with(|| {
                        let seed = format!("crn-{}p-g{}", job.players, job.deal_idx);
                        default_canonical_deck(&seed, DeckGenerationConfig::default())
                            .expect("canonical CRN deck")
                            .0
                    });
                }

                // LPT ordering: heaviest leaf budgets first (`2P Ec` / `6P Mix` -> `Sym` -> `2P Cp` last)
                let est_leaves = |j: &BayesGameJob| -> u32 {
                    let sims_per_turn: u32 = match j.kind {
                        BayesMatchKind::Ec => 72,
                        BayesMatchKind::Mix => match j.players {
                            6 | 3 => 48,
                            4 => 44,
                            _ => 36,
                        },
                        BayesMatchKind::Sym => 32,
                        BayesMatchKind::Cp => 16,
                    };
                    let est_turns: u32 = match j.players {
                        2 => 34,
                        3 => 38,
                        4 => 40,
                        5 => 42,
                        _ => 44,
                    };
                    sims_per_turn * est_turns
                };
                let mut order: Vec<usize> = (0..jobs.len()).collect();
                order.sort_by(|&ia, &ib| {
                    let a = &jobs[ia];
                    let b = &jobs[ib];
                    est_leaves(b)
                        .cmp(&est_leaves(a))
                        .then(b.players.cmp(&a.players))
                        .then(a.spec_idx.cmp(&b.spec_idx))
                        .then(a.game_idx.cmp(&b.game_idx))
                });
                let sorted_jobs: Vec<BayesGameJob> = {
                    let mut opt_jobs: Vec<Option<BayesGameJob>> =
                        jobs.into_iter().map(Some).collect();
                    order
                        .into_iter()
                        .filter_map(|i| opt_jobs[i].take())
                        .collect()
                };

                server.reset_stats();
                let t0 = Instant::now();
                let results: Vec<SingleGameStats> = if sorted_jobs.is_empty() {
                    Vec::new()
                } else {
                    server.run_jobs_batched(&sorted_jobs, workers, fibers_per_bank, |job, eval| {
                        let rs = rulesets[job.spec_idx].clone();
                        let p = job.players;
                        let tgt = job.target;
                        let g = job.game_idx;
                        let deal_idx = job.deal_idx;
                        let kind = job.kind;
                        let label = kind.label();
                        let collect_full = kind == BayesMatchKind::Sym;
                        let deck = crn_decks.get(&(p, deal_idx)).cloned();
                        let deal_override = if kind == BayesMatchKind::Sym {
                            None
                        } else {
                            Some(deal_idx)
                        };
                        let agents: Vec<AsyncSeatAgent> = match kind {
                            BayesMatchKind::Sym => vec![club_sym; p],
                            BayesMatchKind::Ec => vec![exp0, clb0],
                            BayesMatchKind::Cp => vec![clb0, pol0],
                            BayesMatchKind::Mix => match p {
                                3 => vec![exp0, clb0, pol0],
                                4 => vec![exp0, clb0, clb0, pol0],
                                5 => vec![exp0, clb0, clb0, pol0, pol0],
                                // Interleaved 6P `[E, C, P, E, C, P]` so every 3-game block (`deal_idx = g/3`)
                                // rotates every tier through all 6 physical seats on the exact same deal!
                                _ => vec![exp0, clb0, pol0, exp0, clb0, pol0],
                            },
                        };
                        async move {
                            let mut stats = play_single_arena_game_async_ex(
                                label,
                                &agents,
                                &eval,
                                tgt,
                                &rs,
                                None,
                                deck,
                                g,
                                deal_override,
                                collect_full,
                            )
                            .await;
                            if kind == BayesMatchKind::Mix && p == 6 {
                                // Map interleaved `[E0, C0, P0, E1, C1, P1]` -> `[E0, E1, C0, C1, P0, P1]`
                                // so `build_v7_lab_row` computes exact `(E, C, P)` rank gaps.
                                stats.permute_agents(&[0, 3, 1, 4, 2, 5]);
                            }
                            stats
                        }
                    })
                };

                // Re-sort `(job, result)` by `(cell_key, kind, game_idx)` so block variance pairs
                // (`2k, 2k+1` or `3k, 3k+1, 3k+2`) are always accumulated in exact contiguous game_idx order!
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
                    let cell = state
                        .cells
                        .get_mut(&job.cell_key)
                        .expect("cell exists in state");
                    match job.kind {
                        BayesMatchKind::Sym => {
                            cell.acc.sym.push(res);
                            cell.var.push_sym(res);
                        }
                        BayesMatchKind::Ec => {
                            cell.acc.ec.as_mut().expect("ec acc").push(res);
                            cell.var.push_ec_2p(res);
                        }
                        BayesMatchKind::Cp => {
                            cell.acc.cp.as_mut().expect("cp acc").push(res);
                            cell.var.push_cp_2p(res);
                        }
                        BayesMatchKind::Mix => {
                            cell.acc.mix.as_mut().expect("mix acc").push(res);
                            cell.var.push_mix(job.players, res);
                        }
                    }
                }

                let wall_sec = t0.elapsed().as_secs_f64();
                let gs = server.stats();
                let leaves_run = gs.total_leaves;
                let evals_per_sec = (leaves_run as f64) / wall_sec.max(1e-6);
                let avg_batch_size = (leaves_run as f64) / (gs.total_dispatches.max(1) as f64);

                state.last_batch_id = batch_id.max(state.last_batch_id);
                state.total_games_run += games_run as u64;
                state.total_leaves_run += leaves_run;

                touched_keys.sort();
                touched_keys.dedup();
                let updated_cells: Vec<(String, BayesCellState)> = touched_keys
                    .iter()
                    .filter_map(|k| state.cells.get(k).map(|c| (k.clone(), c.clone())))
                    .collect();
                append_wal_entry(
                    &wal_path,
                    &WalEntry {
                        batch_id,
                        games_run,
                        leaves_run,
                        updated_cells,
                    },
                );
                if batch_id.is_multiple_of(5) || games_run == 0 {
                    atomic_write_json(&sidecar_path, &state);
                    truncate_wal(&wal_path);
                }

                eprintln!(
                    "[bayes-worker] batch #{batch_id}: {games_run} games in {wall_sec:.1}s ({:.1} g/s | {leaves_run} leaves @ {evals_per_sec:.0} evals/s | avg B={avg_batch_size:.1})",
                    (games_run as f64) / wall_sec.max(1e-6),
                );

                let out_cells: Vec<CellOutput> = touched_keys
                    .iter()
                    .filter_map(|k| {
                        state
                            .cells
                            .get(k)
                            .and_then(|c| build_cell_output(wave, k, c))
                    })
                    .collect();

                let resp = WorkerResponse {
                    ok: true,
                    batch_id,
                    wall_sec,
                    games_run,
                    leaves_run,
                    evals_per_sec,
                    avg_batch_size,
                    total_games_run: state.total_games_run,
                    total_leaves_run: state.total_leaves_run,
                    cells: out_cells,
                    error: None,
                };
                writeln!(
                    stdout,
                    "{}",
                    serde_json::to_string(&resp).expect("serialize batch resp")
                )
                .expect("write batch resp");
                stdout.flush().expect("flush batch resp");
            }
        }
    }
    atomic_write_json(&sidecar_path, &state);
    truncate_wal(&wal_path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleaved_6p_3game_block_covers_all_6_seats_for_every_tier() {
        // Agents: [E, C, P, E, C, P] -> tiers [0, 1, 2, 0, 1, 2]
        let tiers = [0usize, 1, 2, 0, 1, 2];
        for block in 0..4usize {
            let mut seen_seats = [[false; 6]; 3];
            for offset in 0..3usize {
                let g = block * 3 + offset;
                let rot = g % 6;
                assert_eq!(g / 3, block);
                #[allow(clippy::needless_range_loop)]
                for seat in 0..6usize {
                    let orig_agent = (seat + rot) % 6;
                    let tier = tiers[orig_agent];
                    assert!(
                        !seen_seats[tier][seat],
                        "tier {tier} played seat {seat} twice in 3-game block {block}"
                    );
                    seen_seats[tier][seat] = true;
                }
            }
            for (tier, seats) in seen_seats.iter().enumerate() {
                assert!(
                    seats.iter().all(|&x| x),
                    "tier {tier} missed a seat in 3-game block {block}: {seats:?}"
                );
            }
        }
    }

    #[test]
    fn running_moments_and_block_sizes_are_exact() {
        let mut rm = RunningMoments::default();
        for x in [2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0] {
            rm.push(x);
        }
        // Sample variance = 32 / 7 = 4.57142857...
        let var = rm.sample_variance().expect("var");
        assert!((var - 32.0 / 7.0).abs() < 1e-12);
        let se = rm.se().expect("se");
        assert!((se - (32.0 / 56.0_f64).sqrt()).abs() < 1e-12);

        for p in 2..=6 {
            let bsz = block_size_for_players(p);
            let dup = dup_deal_len_for_players(p);
            assert_eq!(bsz % p, 0, "block_size({p})={bsz} must divide evenly by {p}");
            assert_eq!(
                bsz % dup,
                0,
                "block_size({p})={bsz} must divide evenly by dup_deal_len({p})={dup}"
            );
        }
    }
}
