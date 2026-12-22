use crate::eval::{
    ArenaMatchAccumulator, AsyncSeatAgent, SingleGameStats, play_single_arena_game_async_ex,
};
use crate::gpu_eval::{BatchHandle, GpuEvalServer, GpuStreamingPool};
use crate::model::FastNet;
use crate::v7_lab::{
    RawCellAccumulator, V7Axes, V7LabRow, asha_cell_key, atomic_write_json, az_mcts_cfg,
    az_mcts_cfg_skill_clinch, build_ruleset_from_axes, build_v7_lab_row, count_rules_weight,
};
use labyrinth_deck::DeckGenerationConfig;
use labyrinth_rules::types::{CardDef, RulesetConfig, default_canonical_deck};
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
    /// Per-duplicate-deal-block continuous normalized score-margin moments (`clamp((sc_E - sc_C)/T, -1, 1)`).
    #[serde(default)]
    pub ec_margin_blocks: RunningMoments,
    /// Per-duplicate-deal-block continuous normalized score-margin moments (`clamp((sc_C - sc_P)/T, -1, 1)`).
    #[serde(default)]
    pub cp_margin_blocks: RunningMoments,
    /// Cross-sum `sum(ec_gap_b * ec_margin_b)` across blocks for exact within-match sampling covariance.
    #[serde(default)]
    pub ec_gap_margin_sum: f64,
    /// Cross-sum `sum(cp_gap_b * cp_margin_b)` across blocks for exact within-match sampling covariance.
    #[serde(default)]
    pub cp_gap_margin_sum: f64,
    /// Paired-CRN `pol0` (`sims=0`) proxy moments for unbiased MFMC control variates.
    #[serde(default)]
    pub pol0_turns: RunningMoments,
    #[serde(default)]
    pub pol0_sd: RunningMoments,
    #[serde(default)]
    pub pol0_dead_ends: RunningMoments,
    #[serde(default)]
    pub pol0_voids: RunningMoments,
    /// Per-deal (`deal_idx = 0..24`) `Sym` outcomes `[turns, sd_plus_draw, dead_ends, voids]`
    /// using explicit `Option` (never `f32::NAN`, so JSON round-trips cleanly with zero sentinel bugs!).
    #[serde(default)]
    pub sym_by_deal: Vec<Option<[f32; 4]>>,
    /// Per-deal (`deal_idx = 0..24`) `pol0` outcomes `[turns, sd_plus_draw, dead_ends, voids]`.
    #[serde(default)]
    pub pol0_by_deal: Vec<Option<[f32; 4]>>,
    /// Partial in-progress block accumulator (always empty after any `block_size_for_players`-aligned batch).
    #[serde(default)]
    pending_ec_sum: f64,
    #[serde(default)]
    pending_ec_margin_sum: f64,
    #[serde(default)]
    pending_ec_cnt: usize,
    #[serde(default)]
    pending_cp_sum: f64,
    #[serde(default)]
    pending_cp_margin_sum: f64,
    #[serde(default)]
    pending_cp_cnt: usize,
}

const MAX_TRACKED_CRN_DEALS: usize = 24;

impl CellVarStats {
    fn push_sym(&mut self, deal_idx: usize, s: &SingleGameStats) {
        self.sym_turns.push(f64::from(s.turns()));
        self.sym_late_lc.push(f64::from(s.late_lead_changes()));
        self.sym_close_2nd.push(f64::from(s.close_tension_2nd()));
        self.sym_ru_margin.push(f64::from(s.runner_up_margin()));
        self.sym_kl.push(f64::from(s.avg_kl()));
        self.sym_q_spread.push(f64::from(s.avg_q_spread()));
        self.sym_dead_ends.push(f64::from(s.dead_ends()));
        self.sym_voids.push(f64::from(s.voids()));
        if deal_idx < MAX_TRACKED_CRN_DEALS {
            if self.sym_by_deal.len() <= deal_idx {
                self.sym_by_deal.resize(deal_idx + 1, None);
            }
            let sd_draw = f32::from(u8::from(s.sd()) + u8::from(s.is_draw()));
            self.sym_by_deal[deal_idx] = Some([
                s.turns() as f32,
                sd_draw,
                s.dead_ends() as f32,
                s.voids() as f32,
            ]);
        }
    }

    fn push_pol0(&mut self, deal_idx: usize, s: &SingleGameStats) {
        let sd_draw = f64::from(u8::from(s.sd()) + u8::from(s.is_draw()));
        self.pol0_turns.push(f64::from(s.turns()));
        self.pol0_sd.push(sd_draw);
        self.pol0_dead_ends.push(f64::from(s.dead_ends()));
        self.pol0_voids.push(f64::from(s.voids()));
        if deal_idx < MAX_TRACKED_CRN_DEALS {
            if self.pol0_by_deal.len() <= deal_idx {
                self.pol0_by_deal.resize(deal_idx + 1, None);
            }
            self.pol0_by_deal[deal_idx] = Some([
                s.turns() as f32,
                sd_draw as f32,
                s.dead_ends() as f32,
                s.voids() as f32,
            ]);
        }
    }

    fn push_ec_2p(&mut self, s: &SingleGameStats) {
        let gap = 2.0 * f64::from(s.rank_scores()[0]) - 1.0;
        let ns = s.norm_scores();
        let margin = (f64::from(ns[0]) - f64::from(ns[1])).clamp(-1.0, 1.0);
        self.pending_ec_sum += gap;
        self.pending_ec_margin_sum += margin;
        self.pending_ec_cnt += 1;
        if self.pending_ec_cnt >= 2 {
            let denom = self.pending_ec_cnt as f64;
            let gb = self.pending_ec_sum / denom;
            let mb = self.pending_ec_margin_sum / denom;
            self.ec_gap_blocks.push(gb);
            self.ec_margin_blocks.push(mb);
            self.ec_gap_margin_sum += gb * mb;
            self.pending_ec_sum = 0.0;
            self.pending_ec_margin_sum = 0.0;
            self.pending_ec_cnt = 0;
        }
    }

    fn push_cp_2p(&mut self, s: &SingleGameStats) {
        let gap = 2.0 * f64::from(s.rank_scores()[0]) - 1.0;
        let ns = s.norm_scores();
        let margin = (f64::from(ns[0]) - f64::from(ns[1])).clamp(-1.0, 1.0);
        self.pending_cp_sum += gap;
        self.pending_cp_margin_sum += margin;
        self.pending_cp_cnt += 1;
        if self.pending_cp_cnt >= 2 {
            let denom = self.pending_cp_cnt as f64;
            let gb = self.pending_cp_sum / denom;
            let mb = self.pending_cp_margin_sum / denom;
            self.cp_gap_blocks.push(gb);
            self.cp_margin_blocks.push(mb);
            self.cp_gap_margin_sum += gb * mb;
            self.pending_cp_sum = 0.0;
            self.pending_cp_margin_sum = 0.0;
            self.pending_cp_cnt = 0;
        }
    }

    fn push_mix(&mut self, players: usize, s: &SingleGameStats) {
        let r = s.rank_scores();
        let ns = s.norm_scores();
        let (ec_gap, cp_gap, ec_margin, cp_margin) = match players {
            3 => (
                (f64::from(r[0]) - f64::from(r[1])) / 0.50,
                (f64::from(r[1]) - f64::from(r[2])) / 0.50,
                (f64::from(ns[0]) - f64::from(ns[1])).clamp(-1.0, 1.0),
                (f64::from(ns[1]) - f64::from(ns[2])).clamp(-1.0, 1.0),
            ),
            4 => {
                let c = f64::midpoint(f64::from(r[1]), f64::from(r[2]));
                let cn = f64::midpoint(f64::from(ns[1]), f64::from(ns[2]));
                (
                    (f64::from(r[0]) - c) / 0.50,
                    (c - f64::from(r[3])) / 0.50,
                    (f64::from(ns[0]) - cn).clamp(-1.0, 1.0),
                    (cn - f64::from(ns[3])).clamp(-1.0, 1.0),
                )
            }
            5 => {
                let c = f64::midpoint(f64::from(r[1]), f64::from(r[2]));
                let p = f64::midpoint(f64::from(r[3]), f64::from(r[4]));
                let cn = f64::midpoint(f64::from(ns[1]), f64::from(ns[2]));
                let pn = f64::midpoint(f64::from(ns[3]), f64::from(ns[4]));
                (
                    (f64::from(r[0]) - c) / 0.375,
                    (c - p) / 0.50,
                    (f64::from(ns[0]) - cn).clamp(-1.0, 1.0),
                    (cn - pn).clamp(-1.0, 1.0),
                )
            }
            _ => {
                let e = f64::midpoint(f64::from(r[0]), f64::from(r[1]));
                let c = f64::midpoint(f64::from(r[2]), f64::from(r[3]));
                let p = f64::midpoint(f64::from(r[4]), f64::from(r[5]));
                let en = f64::midpoint(f64::from(ns[0]), f64::from(ns[1]));
                let cn = f64::midpoint(f64::from(ns[2]), f64::from(ns[3]));
                let pn = f64::midpoint(f64::from(ns[4]), f64::from(ns[5]));
                (
                    (e - c) / 0.40,
                    (c - p) / 0.40,
                    (en - cn).clamp(-1.0, 1.0),
                    (cn - pn).clamp(-1.0, 1.0),
                )
            }
        };
        let dup_len = dup_deal_len_for_players(players);
        self.pending_ec_sum += ec_gap;
        self.pending_ec_margin_sum += ec_margin;
        self.pending_ec_cnt += 1;
        self.pending_cp_sum += cp_gap;
        self.pending_cp_margin_sum += cp_margin;
        self.pending_cp_cnt += 1;
        if self.pending_ec_cnt >= dup_len {
            let denom = self.pending_ec_cnt as f64;
            let egb = self.pending_ec_sum / denom;
            let emb = self.pending_ec_margin_sum / denom;
            let cgb = self.pending_cp_sum / denom;
            let cmb = self.pending_cp_margin_sum / denom;
            self.ec_gap_blocks.push(egb);
            self.ec_margin_blocks.push(emb);
            self.ec_gap_margin_sum += egb * emb;
            self.cp_gap_blocks.push(cgb);
            self.cp_margin_blocks.push(cmb);
            self.cp_gap_margin_sum += cgb * cmb;
            self.pending_ec_sum = 0.0;
            self.pending_ec_margin_sum = 0.0;
            self.pending_ec_cnt = 0;
            self.pending_cp_sum = 0.0;
            self.pending_cp_margin_sum = 0.0;
            self.pending_cp_cnt = 0;
        }
    }
}

fn block_pair_corr(a: &RunningMoments, b: &RunningMoments, sum_ab: f64) -> Option<f64> {
    let n = a.count.min(b.count);
    if n < 3 {
        return None;
    }
    let nf = n as f64;
    let va = a.sample_variance()?;
    let vb = b.sample_variance()?;
    if va <= 1e-10 || vb <= 1e-10 {
        return None;
    }
    let cov = (sum_ab - (a.sum * b.sum) / nf) / (nf - 1.0);
    Some((cov / (va * vb).sqrt()).clamp(-0.95, 0.95))
}

/// Compact per-cell uncertainty summary returned alongside `V7LabRow` so the
/// Bayesian posterior has exact per-match sample counts, empirical SEs, score-margin
/// auxiliary moments, and paired-CRN `pol0`/deal records.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CellUncertaintySummary {
    pub key: String,
    pub players: usize,
    pub target: i16,
    pub games_per_match: usize,
    #[serde(default)]
    pub sym_games: usize,
    #[serde(default)]
    pub ec_games: usize,
    #[serde(default)]
    pub cp_games: usize,
    #[serde(default)]
    pub pol0_games: usize,
    pub ec_block_count: usize,
    pub ec_gap_se: Option<f64>,
    pub cp_block_count: usize,
    pub cp_gap_se: Option<f64>,
    #[serde(default)]
    pub ec_margin_mean: Option<f64>,
    #[serde(default)]
    pub ec_margin_se: Option<f64>,
    #[serde(default)]
    pub ec_gap_margin_corr: Option<f64>,
    #[serde(default)]
    pub cp_margin_mean: Option<f64>,
    #[serde(default)]
    pub cp_margin_se: Option<f64>,
    #[serde(default)]
    pub cp_gap_margin_corr: Option<f64>,
    #[serde(default)]
    pub pol0_means: Option<[f64; 4]>,
    #[serde(default)]
    pub sym_by_deal: Vec<Option<[f32; 4]>>,
    #[serde(default)]
    pub pol0_by_deal: Vec<Option<[f32; 4]>>,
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
        let pol0_means = if var.pol0_turns.count > 0 {
            let n = var.pol0_turns.count as f64;
            Some([
                var.pol0_turns.sum / n,
                var.pol0_sd.sum / n,
                var.pol0_dead_ends.sum / n,
                var.pol0_voids.sum / n,
            ])
        } else {
            None
        };
        Self {
            key,
            players: acc.players,
            target: acc.target,
            games_per_match: acc.effective_games(),
            sym_games: acc.sym_games(),
            ec_games: acc.ec_games(),
            cp_games: acc.cp_games(),
            pol0_games: var.pol0_turns.count,
            ec_block_count: var.ec_gap_blocks.count,
            ec_gap_se: var.ec_gap_blocks.se(),
            cp_block_count: var.cp_gap_blocks.count,
            cp_gap_se: var.cp_gap_blocks.se(),
            ec_margin_mean: (var.ec_margin_blocks.count > 0)
                .then(|| var.ec_margin_blocks.sum / (var.ec_margin_blocks.count as f64)),
            ec_margin_se: var.ec_margin_blocks.se(),
            ec_gap_margin_corr: block_pair_corr(
                &var.ec_gap_blocks,
                &var.ec_margin_blocks,
                var.ec_gap_margin_sum,
            ),
            cp_margin_mean: (var.cp_margin_blocks.count > 0)
                .then(|| var.cp_margin_blocks.sum / (var.cp_margin_blocks.count as f64)),
            cp_margin_se: var.cp_margin_blocks.se(),
            cp_gap_margin_corr: block_pair_corr(
                &var.cp_gap_blocks,
                &var.cp_margin_blocks,
                var.cp_gap_margin_sum,
            ),
            pol0_means,
            sym_by_deal: var.sym_by_deal.clone(),
            pol0_by_deal: var.pol0_by_deal.clone(),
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
pub struct BayesTaskInput {
    pub id: String,
    pub label: String,
    pub axes: V7Axes,
    pub players: usize,
    pub target: i16,
    /// Target total `games_per_match` for this cell, OR incremental games to add if `target_n` is absent.
    #[serde(default)]
    pub add_games: usize,
    #[serde(default)]
    pub target_n: Option<usize>,
    /// Optional decoupled per-match targets (enables Sym-first micro-scouting & Neyman tapering).
    #[serde(default)]
    pub target_n_sym: Option<usize>,
    #[serde(default)]
    pub target_n_ec: Option<usize>,
    #[serde(default)]
    pub target_n_cp: Option<usize>,
    #[serde(default)]
    pub target_n_pol0: Option<usize>,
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
pub struct CellOutput {
    pub cell_key: String,
    pub row: V7LabRow,
    pub uncertainty: CellUncertaintySummary,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkerResponse {
    pub ok: bool,
    pub batch_id: u64,
    pub wall_sec: f64,
    pub games_run: usize,
    pub leaves_run: u64,
    pub evals_per_sec: f64,
    pub avg_batch_size: f64,
    pub total_games_run: u64,
    pub total_leaves_run: u64,
    pub cells: Vec<CellOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BayesMatchKind {
    Sym,
    Ec,
    Cp,
    Mix,
    PolProxy,
}

impl BayesMatchKind {
    const fn label(self) -> &'static str {
        match self {
            Self::Sym => "crn-sym",
            Self::Ec => "crn-ec",
            Self::Cp => "crn-cp",
            Self::Mix => "crn-mix",
            Self::PolProxy => "crn-pol0",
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
    is_move_first: bool,
}

struct OwnedStreamJob {
    ruleset: RulesetConfig,
    players: usize,
    target: i16,
    game_idx: usize,
    deal_idx: usize,
    kind: BayesMatchKind,
    deck: Option<Arc<[CardDef]>>,
    agents: Vec<AsyncSeatAgent>,
}

pub struct PendingBayesBatch {
    batch_id: u64,
    started_at: Instant,
    leaves_before: u64,
    dispatches_before: u64,
    touched_keys: Vec<String>,
    sorted_jobs: Vec<BayesGameJob>,
    handle: Option<BatchHandle<SingleGameStats>>,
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
    let mut state: BayesWorkerState =
        if sidecar_path.exists() && std::fs::metadata(sidecar_path).is_ok_and(|m| m.len() > 0) {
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
    if cell.acc.sym.games == 0 {
        return None;
    }
    let n_done = cell.acc.effective_games();
    let r_sym = cell.acc.sym.finalize();
    let r_ec = cell
        .acc
        .ec
        .as_ref()
        .filter(|a| a.games > 0)
        .map(ArenaMatchAccumulator::finalize);
    let r_cp = cell
        .acc
        .cp
        .as_ref()
        .filter(|a| a.games > 0)
        .map(ArenaMatchAccumulator::finalize);
    let r_mix = cell
        .acc
        .mix
        .as_ref()
        .filter(|a| a.games > 0)
        .map(ArenaMatchAccumulator::finalize);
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

/// Read-only inspection of persisted WAL cells (for dry-runs & parity benchmarks without touching Metal or WAL).
#[must_use]
pub fn load_persisted_cells_readonly(
    state_dir: &Path,
    wave: u8,
) -> (u64, u64, u64, Vec<CellOutput>) {
    let sidecar_path = state_dir.join("bayes-cells.json");
    let wal_path = state_dir.join("bayes-wal.jsonl");
    let state = load_worker_state(&sidecar_path, &wal_path);
    let cells: Vec<CellOutput> = state
        .cells
        .iter()
        .filter_map(|(k, c)| build_cell_output(wave, k, c))
        .collect();
    (
        state.last_batch_id,
        state.total_games_run,
        state.total_leaves_run,
        cells,
    )
}

/// Persistent in-process Metal GPU batch engine shared by both `bayes-worker` (JSON IPC)
/// and `bayes-explore` (native zero-IPC Rust Bayesian Explorer).
pub struct BayesWorkerEngine {
    state: BayesWorkerState,
    sidecar_path: std::path::PathBuf,
    wal_path: std::path::PathBuf,
    wave: u8,
    max_submitted_batch_id: u64,
    /// CRITICAL drop order: `pool` MUST be declared BEFORE `server` so Rust drops & joins
    /// all streaming worker threads while `GpuEvalServer` is still alive!
    pool: GpuStreamingPool<OwnedStreamJob, SingleGameStats>,
    server: GpuEvalServer,
    warm_sec: f64,
    club_sym: AsyncSeatAgent,
    exp0: AsyncSeatAgent,
    clb0: AsyncSeatAgent,
    pol0: AsyncSeatAgent,
    crn_decks: HashMap<(usize, usize), Arc<[CardDef]>>,
    in_flight_cells: std::collections::HashSet<String>,
    last_leaves_snapshot: u64,
    last_dispatches_snapshot: u64,
    last_finish_at: Option<Instant>,
}

impl BayesWorkerEngine {
    pub fn new(
        net: &FastNet,
        state_dir: &Path,
        wave: u8,
        workers: usize,
        fibers_per_bank: usize,
    ) -> Self {
        std::fs::create_dir_all(state_dir).expect("create bayes state dir");
        let sidecar_path = state_dir.join("bayes-cells.json");
        let wal_path = state_dir.join("bayes-wal.jsonl");
        let state = load_worker_state(&sidecar_path, &wal_path);
        let max_submitted_batch_id = state.last_batch_id;
        eprintln!(
            "[bayes-worker] loaded {} persisted cells (batch_id={}, total_games={}) from {}",
            state.cells.len(),
            state.last_batch_id,
            state.total_games_run,
            state_dir.display()
        );
        let t_warm = Instant::now();
        let server = GpuEvalServer::spawn(net);
        let warm_sec = t_warm.elapsed().as_secs_f64();
        let pool = server.spawn_streaming_pool(
            workers,
            (2 * fibers_per_bank).max(16),
            |job: OwnedStreamJob, eval| async move {
                let label = job.kind.label();
                let collect_full = job.kind == BayesMatchKind::Sym;
                let deal_override = if matches!(job.kind, BayesMatchKind::Sym | BayesMatchKind::PolProxy) {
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
                .await;
                if job.kind == BayesMatchKind::Mix && job.players == 6 {
                    stats.permute_agents(&[0, 3, 1, 4, 2, 5]);
                }
                stats
            },
        );
        eprintln!(
            "[bayes-worker] {} GpuEvalServer + persistent streaming pool ready in {warm_sec:.2}s (workers={workers}, fibers/worker={})",
            server.backend_label(),
            (2 * fibers_per_bank).max(16)
        );
        Self {
            state,
            sidecar_path,
            wal_path,
            wave,
            max_submitted_batch_id,
            pool,
            server,
            warm_sec,
            club_sym: AsyncSeatAgent::AlphaZero(az_mcts_cfg(32, 1, 0.05)),
            exp0: AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(112, 1, 0.0)),
            clb0: AsyncSeatAgent::AlphaZero(az_mcts_cfg_skill_clinch(32, 1, 0.0)),
            pol0: AsyncSeatAgent::AlphaZero(az_mcts_cfg(0, 1, 0.0)),
            crn_decks: HashMap::new(),
            in_flight_cells: std::collections::HashSet::new(),
            last_leaves_snapshot: 0,
            last_dispatches_snapshot: 0,
            last_finish_at: None,
        }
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
        WorkerResponse {
            ok: true,
            batch_id: self.state.last_batch_id,
            wall_sec: 0.0,
            games_run: 0,
            leaves_run: 0,
            evals_per_sec: 0.0,
            avg_batch_size: 0.0,
            total_games_run: self.state.total_games_run,
            total_leaves_run: self.state.total_leaves_run,
            cells,
            error: None,
        }
    }

    pub fn flush_and_compact(&self) {
        atomic_write_json(&self.sidecar_path, &self.state);
        truncate_wal(&self.wal_path);
    }

    pub fn run_batch(&mut self, batch_id: u64, tasks: &[BayesTaskInput]) -> WorkerResponse {
        match self.submit_batch(batch_id, tasks) {
            Ok(pending) => self.finish_batch(pending),
            Err(err_resp) => err_resp,
        }
    }

    /// Enqueues `tasks` into the persistent GPU fiber pool immediately without blocking,
    /// allowing the caller to overlap Batch `t` and Batch `t+1` with zero tail-drain stalls!
    pub fn submit_batch(
        &mut self,
        batch_id: u64,
        tasks: &[BayesTaskInput],
    ) -> Result<PendingBayesBatch, WorkerResponse> {
        if batch_id <= self.max_submitted_batch_id {
            return Err(WorkerResponse {
                ok: false,
                batch_id,
                wall_sec: 0.0,
                games_run: 0,
                leaves_run: 0,
                evals_per_sec: 0.0,
                avg_batch_size: 0.0,
                total_games_run: self.state.total_games_run,
                total_leaves_run: self.state.total_leaves_run,
                cells: Vec::new(),
                error: Some(format!(
                    "batch_id {batch_id} must be strictly greater than max_submitted_batch_id {}",
                    self.max_submitted_batch_id
                )),
            });
        }
        // Phase 1: Pure validation BEFORE mutating `self.state.cells` — enforces in-flight cell
        // locking and block alignment so concurrent overlapping batches can NEVER corrupt a cell!
        let mut seen_cell_keys: std::collections::HashSet<String> =
            std::collections::HashSet::with_capacity(tasks.len());
        let mut validated: Vec<(String, V7Axes, RulesetConfig, usize, usize, usize, usize)> =
            Vec::with_capacity(tasks.len());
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

            if want_sym > cur_sym && !want_sym.is_multiple_of(bsz) {
                validation_err = Some(format!(
                    "cell {cell_key}: want_sym={want_sym} must be a multiple of block_size({p})={bsz}"
                ));
                break;
            }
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
            let rs = build_ruleset_from_axes(&norm_axes);
            validated.push((cell_key, norm_axes, rs, want_sym, want_ec, want_cp, want_pol0));
        }

        if let Some(err) = validation_err {
            return Err(WorkerResponse {
                ok: false,
                batch_id,
                wall_sec: 0.0,
                games_run: 0,
                leaves_run: 0,
                evals_per_sec: 0.0,
                avg_batch_size: 0.0,
                total_games_run: self.state.total_games_run,
                total_leaves_run: self.state.total_leaves_run,
                cells: Vec::new(),
                error: Some(err),
            });
        }

        // Phase 2: Validation passed — insert missing cells, lock `in_flight_cells`, and build jobs.
        let mut rulesets: Vec<RulesetConfig> = Vec::with_capacity(validated.len());
        let mut touched_keys: Vec<String> = Vec::with_capacity(validated.len());
        let mut jobs: Vec<BayesGameJob> = Vec::new();

        for (ti, (task, (cell_key, norm_axes, rs, want_sym, want_ec, want_cp, want_pol0))) in
            tasks.iter().zip(validated).enumerate()
        {
            let p = task.players;
            let is_move_first = norm_axes.turn_order == "move-first";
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

            let dup_len = dup_deal_len_for_players(p);
            for g in cell.acc.sym.games..want_sym {
                jobs.push(BayesGameJob {
                    cell_key: cell_key.clone(),
                    spec_idx: ti,
                    players: p,
                    target: task.target,
                    kind: BayesMatchKind::Sym,
                    game_idx: g,
                    deal_idx: g,
                    is_move_first,
                });
            }
            if p == 2 {
                let ec_done = cell.acc.ec.as_ref().map_or(0, |a| a.games);
                for g in ec_done..want_ec {
                    jobs.push(BayesGameJob {
                        cell_key: cell_key.clone(),
                        spec_idx: ti,
                        players: 2,
                        target: task.target,
                        kind: BayesMatchKind::Ec,
                        game_idx: g,
                        deal_idx: g / dup_len,
                        is_move_first,
                    });
                }
                let cp_done = cell.acc.cp.as_ref().map_or(0, |a| a.games);
                for g in cp_done..want_cp {
                    jobs.push(BayesGameJob {
                        cell_key: cell_key.clone(),
                        spec_idx: ti,
                        players: 2,
                        target: task.target,
                        kind: BayesMatchKind::Cp,
                        game_idx: g,
                        deal_idx: g / dup_len,
                        is_move_first,
                    });
                }
            } else {
                let mix_done = cell.acc.mix.as_ref().map_or(0, |a| a.games);
                let want_mix = want_ec.max(want_cp);
                for g in mix_done..want_mix {
                    jobs.push(BayesGameJob {
                        cell_key: cell_key.clone(),
                        spec_idx: ti,
                        players: p,
                        target: task.target,
                        kind: BayesMatchKind::Mix,
                        game_idx: g,
                        deal_idx: g / dup_len,
                        is_move_first,
                    });
                }
            }
            let pol0_done = cell.var.pol0_turns.count;
            for g in pol0_done..want_pol0 {
                jobs.push(BayesGameJob {
                    cell_key: cell_key.clone(),
                    spec_idx: ti,
                    players: p,
                    target: task.target,
                    kind: BayesMatchKind::PolProxy,
                    game_idx: g,
                    deal_idx: g,
                    is_move_first,
                });
            }
            touched_keys.push(cell_key);
        }

        for job in &jobs {
            self.crn_decks
                .entry((job.players, job.deal_idx))
                .or_insert_with(|| {
                    let seed = format!("crn-{}p-g{}", job.players, job.deal_idx);
                    default_canonical_deck(&seed, DeckGenerationConfig::default())
                        .expect("canonical CRN deck")
                        .0
                });
        }

        // Target-, player-count-, and turn-order-aware LPT scheduling so slowest stragglers start first.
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
                BayesMatchKind::PolProxy => 1,
            };
            let base_turns = (u32::from(j.target.max(6) as u16) * 2) + (j.players as u32 * 3);
            let turn_order_mult = if j.is_move_first { 118 } else { 100 };
            sims_per_turn * (base_turns * turn_order_mult / 100)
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
            let mut opt_jobs: Vec<Option<BayesGameJob>> = jobs.into_iter().map(Some).collect();
            order
                .into_iter()
                .filter_map(|i| opt_jobs[i].take())
                .collect()
        };

        let club_sym = self.club_sym;
        let exp0 = self.exp0;
        let clb0 = self.clb0;
        let pol0 = self.pol0;
        let owned_jobs: Vec<OwnedStreamJob> = sorted_jobs
            .iter()
            .map(|job| {
                let p = job.players;
                let agents: Vec<AsyncSeatAgent> = match job.kind {
                    BayesMatchKind::Sym => vec![club_sym; p],
                    BayesMatchKind::Ec => vec![exp0, clb0],
                    BayesMatchKind::Cp => vec![clb0, pol0],
                    BayesMatchKind::Mix => match p {
                        3 => vec![exp0, clb0, pol0],
                        4 => vec![exp0, clb0, clb0, pol0],
                        5 => vec![exp0, clb0, clb0, pol0, pol0],
                        _ => vec![exp0, clb0, pol0, exp0, clb0, pol0],
                    },
                    BayesMatchKind::PolProxy => vec![pol0; p],
                };
                OwnedStreamJob {
                    ruleset: rulesets[job.spec_idx].clone(),
                    players: p,
                    target: job.target,
                    game_idx: job.game_idx,
                    deal_idx: job.deal_idx,
                    kind: job.kind,
                    deck: self.crn_decks.get(&(p, job.deal_idx)).cloned(),
                    agents,
                }
            })
            .collect();

        self.max_submitted_batch_id = batch_id;
        let gs_before = self.server.stats();
        let handle = if owned_jobs.is_empty() {
            None
        } else {
            Some(self.pool.submit_batch(owned_jobs))
        };

        Ok(PendingBayesBatch {
            batch_id,
            started_at: Instant::now(),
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

        let results: Vec<SingleGameStats> = match handle {
            Some(h) => h.join(),
            None => Vec::new(),
        };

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
            let cell = self
                .state
                .cells
                .get_mut(&job.cell_key)
                .expect("cell exists in state");
            match job.kind {
                BayesMatchKind::Sym => {
                    cell.acc.sym.push(res);
                    cell.var.push_sym(job.deal_idx, res);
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
        // Use the non-overlapping window `[max(started_at, last_finish_at), now]` matching
        // `leaves_delta` so overlapping pipelined batches report true steady-state throughput!
        let window_start = self
            .last_finish_at
            .map_or(started_at, |prev| prev.max(started_at));
        let wall_sec = now.duration_since(window_start).as_secs_f64();
        self.last_finish_at = Some(now);
        let gs_now = self.server.stats();
        let leaves_delta = gs_now.total_leaves.saturating_sub(self.last_leaves_snapshot);
        let dispatches_delta = gs_now
            .total_dispatches
            .saturating_sub(self.last_dispatches_snapshot);
        self.last_leaves_snapshot = gs_now.total_leaves;
        self.last_dispatches_snapshot = gs_now.total_dispatches;

        let _ = (leaves_before, dispatches_before);
        let leaves_run = leaves_delta;
        let evals_per_sec = (leaves_run as f64) / wall_sec.max(1e-6);
        let avg_batch_size = (leaves_run as f64) / (dispatches_delta.max(1) as f64);

        self.state.last_batch_id = batch_id.max(self.state.last_batch_id);
        self.state.total_games_run += games_run as u64;
        self.state.total_leaves_run += leaves_run;

        touched_keys.sort();
        touched_keys.dedup();
        let updated_cells: Vec<(String, BayesCellState)> = touched_keys
            .iter()
            .filter_map(|k| self.state.cells.get(k).map(|c| (k.clone(), c.clone())))
            .collect();
        append_wal_entry(
            &self.wal_path,
            &WalEntry {
                batch_id,
                games_run,
                leaves_run,
                updated_cells,
            },
        );
        if batch_id.is_multiple_of(5) || games_run == 0 {
            self.flush_and_compact();
        }

        eprintln!(
            "[bayes-worker] batch #{batch_id}: {games_run} games in {wall_sec:.1}s ({:.1} g/s | {leaves_run} leaves @ {evals_per_sec:.0} evals/s | avg B={avg_batch_size:.1})",
            (games_run as f64) / wall_sec.max(1e-6),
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
            evals_per_sec,
            avg_batch_size,
            total_games_run: self.state.total_games_run,
            total_leaves_run: self.state.total_leaves_run,
            cells: out_cells,
            error: None,
        }
    }
}

/// Persistent Metal GPU batch worker for the Streaming Rate-Shrunk Bayesian Explorer.
/// Warms up `GpuEvalServer` ONCE (~26s), then serves continuous micro-batches over
/// line-delimited JSON stdin/stdout with duplicate-deal skill pairing and crash-safe WAL persistence.
pub fn run_bayes_worker(
    net: &FastNet,
    state_dir: &Path,
    wave: u8,
    workers: usize,
    fibers_per_bank: usize,
) {
    let mut engine = BayesWorkerEngine::new(net, state_dir, wave, workers, fibers_per_bank);
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();

    let ready_resp = engine.ready_response();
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
                let st = engine.status();
                let err_resp = WorkerResponse {
                    ok: false,
                    batch_id: st.batch_id,
                    wall_sec: 0.0,
                    games_run: 0,
                    leaves_run: 0,
                    evals_per_sec: 0.0,
                    avg_batch_size: 0.0,
                    total_games_run: st.total_games_run,
                    total_leaves_run: st.total_leaves_run,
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
                engine.flush_and_compact();
                let st = engine.status();
                let resp = WorkerResponse {
                    ok: true,
                    batch_id: st.batch_id,
                    wall_sec: 0.0,
                    games_run: 0,
                    leaves_run: 0,
                    evals_per_sec: 0.0,
                    avg_batch_size: 0.0,
                    total_games_run: st.total_games_run,
                    total_leaves_run: st.total_leaves_run,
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
                let resp = engine.status();
                writeln!(
                    stdout,
                    "{}",
                    serde_json::to_string(&resp).expect("serialize status resp")
                )
                .expect("write status resp");
                stdout.flush().expect("flush status resp");
            }
            WorkerRequest::Batch { batch_id, tasks } => {
                let resp = engine.run_batch(batch_id, &tasks);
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
    engine.flush_and_compact();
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
            assert_eq!(
                bsz % p,
                0,
                "block_size({p})={bsz} must divide evenly by {p}"
            );
            assert_eq!(
                bsz % dup,
                0,
                "block_size({p})={bsz} must divide evenly by dup_deal_len({p})={dup}"
            );
        }
    }
}
