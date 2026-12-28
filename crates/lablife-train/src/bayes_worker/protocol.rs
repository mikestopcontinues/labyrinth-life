use super::CellOutput;
use crate::eval::AsyncSeatAgent;
use crate::gpu_eval::GpuEvalStats;
use crate::rules_lab::V7Axes;
use lablife_rules::types::{CardDef, RulesetConfig};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;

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
pub(super) enum WorkerRequest {
    Status,
    Batch {
        batch_id: u64,
        tasks: Vec<BayesTaskInput>,
    },
    Shutdown,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkerResponse {
    pub ok: bool,
    pub batch_id: u64,
    pub wall_sec: f64,
    pub games_run: usize,
    pub leaves_run: u64,
    pub games_per_sec: f64,
    pub evals_per_sec: f64,
    pub avg_batch_size: f64,
    pub total_games_run: u64,
    pub total_leaves_run: u64,
    pub cells: Vec<CellOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Contiguous non-overlapping active GPU busy interval sample for rolling steady-state telemetry.
struct BatchRateSample {
    dt_sec: f64,
    games: u64,
    leaves: u64,
    dispatches: u64,
}

/// Active-GPU-interval rolling throughput tracker:
/// - Tracks only real active GPU busy intervals (`active_gpu_batches > 0`), never idle sleeps
/// - Automatically resets stale history after an idle pause >= 30s (e.g. Sweep Designer edit)
/// - Ignores 0-game empty batches so no-op batches never zero out or dilute live rates
/// - Averages across `>= 2` batches and `>= 30s` to eliminate pipelined straggler sawtooth spikes.
#[derive(Default)]
pub(super) struct RollingRateTracker {
    active_gpu_batches: usize,
    busy_window_start: Option<Instant>,
    last_idle_at: Option<Instant>,
    rate_window: VecDeque<BatchRateSample>,
}

impl RollingRateTracker {
    pub(super) fn on_submit(&mut self, now: Instant, has_gpu_work: bool) {
        if !has_gpu_work {
            return;
        }
        if self.active_gpu_batches == 0 {
            if self
                .last_idle_at
                .is_some_and(|t| now.duration_since(t).as_secs_f64() >= 30.0)
            {
                self.rate_window.clear();
            }
            self.busy_window_start = Some(now);
        }
        self.active_gpu_batches += 1;
    }

    pub(super) fn on_finish(
        &mut self,
        now: Instant,
        started_at: Instant,
        had_gpu_work: bool,
        games: u64,
        leaves: u64,
        dispatches: u64,
    ) -> (f64, f64, f64, f64, f64) {
        if !had_gpu_work {
            let wall_sec = now.duration_since(started_at).as_secs_f64();
            let (win_dt, gps, eps, avg_b) = self.current_rates();
            return (wall_sec, win_dt, gps, eps, avg_b);
        }
        let window_start = self.busy_window_start.unwrap_or(started_at);
        let wall_sec = now.duration_since(window_start).as_secs_f64();
        self.active_gpu_batches = self.active_gpu_batches.saturating_sub(1);
        if self.active_gpu_batches > 0 {
            self.busy_window_start = Some(now);
        } else {
            self.busy_window_start = None;
            self.last_idle_at = Some(now);
        }

        self.rate_window.push_back(BatchRateSample {
            dt_sec: wall_sec,
            games,
            leaves,
            dispatches,
        });
        while self.rate_window.len() > 2 {
            let total_dt: f64 = self.rate_window.iter().map(|s| s.dt_sec).sum();
            let front_dt = self.rate_window.front().map_or(0.0, |s| s.dt_sec);
            if total_dt - front_dt >= 30.0 {
                let _ = self.rate_window.pop_front();
            } else {
                break;
            }
        }
        let (win_dt, gps, eps, avg_b) = self.current_rates();
        (wall_sec, win_dt, gps, eps, avg_b)
    }

    pub(super) fn current_rates(&self) -> (f64, f64, f64, f64) {
        if self.rate_window.is_empty() {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let win_dt: f64 = self.rate_window.iter().map(|s| s.dt_sec).sum();
        let win_games: u64 = self.rate_window.iter().map(|s| s.games).sum();
        let win_leaves: u64 = self.rate_window.iter().map(|s| s.leaves).sum();
        let win_dispatches: u64 = self.rate_window.iter().map(|s| s.dispatches).sum();
        let gps = (win_games as f64) / win_dt.max(1e-6);
        let eps = (win_leaves as f64) / win_dt.max(1e-6);
        let avg_b = (win_leaves as f64) / (win_dispatches.max(1) as f64);
        (win_dt, gps, eps, avg_b)
    }
}

pub(super) struct TelemetryDelta {
    pub(super) leaves_delta: u64,
    pub(super) dispatches_delta: u64,
    pub(super) gpu_pct: f64,
    pub(super) wait_pct: f64,
    pub(super) pack_pct: f64,
    pub(super) avg_k: f64,
}

pub(super) struct TelemetrySnapshot {
    leaves: u64,
    tokens: u64,
    dispatches: u64,
    gpu_us: u64,
    wait_us: u64,
    pack_us: u64,
    at: Instant,
}

impl TelemetrySnapshot {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            leaves: 0,
            tokens: 0,
            dispatches: 0,
            gpu_us: 0,
            wait_us: 0,
            pack_us: 0,
            at: now,
        }
    }

    pub(super) fn sample_delta(&mut self, gs_now: &GpuEvalStats, now: Instant) -> TelemetryDelta {
        let leaves_delta = gs_now.total_leaves.saturating_sub(self.leaves);
        let tokens_delta = gs_now.total_tokens.saturating_sub(self.tokens);
        let dispatches_delta = gs_now.total_dispatches.saturating_sub(self.dispatches);
        let gpu_us_delta = gs_now.total_gpu_us.saturating_sub(self.gpu_us);
        let wait_us_delta = gs_now.total_wait_us.saturating_sub(self.wait_us);
        let pack_us_delta = gs_now.total_pack_us.saturating_sub(self.pack_us);
        let dt_us = now
            .saturating_duration_since(self.at)
            .as_micros()
            .max(1) as f64;
        self.leaves = gs_now.total_leaves;
        self.tokens = gs_now.total_tokens;
        self.dispatches = gs_now.total_dispatches;
        self.gpu_us = gs_now.total_gpu_us;
        self.wait_us = gs_now.total_wait_us;
        self.pack_us = gs_now.total_pack_us;
        self.at = now;
        TelemetryDelta {
            leaves_delta,
            dispatches_delta,
            gpu_pct: 100.0 * (gpu_us_delta as f64) / dt_us,
            wait_pct: 100.0 * (wait_us_delta as f64) / dt_us,
            pack_pct: 100.0 * (pack_us_delta as f64) / dt_us,
            avg_k: (tokens_delta as f64) / (leaves_delta.max(1) as f64),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BayesMatchKind {
    Sym,
    Ec,
    Cp,
    Mix,
    PolProxy,
}

impl BayesMatchKind {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Sym => "crn-sym",
            Self::Ec => "crn-ec",
            Self::Cp => "crn-cp",
            Self::Mix => "crn-mix",
            Self::PolProxy => "crn-pol0",
        }
    }
}

pub(super) struct BayesGameJob {
    pub(super) cell_key: String,
    pub(super) spec_idx: usize,
    pub(super) players: usize,
    pub(super) target: i16,
    pub(super) kind: BayesMatchKind,
    pub(super) game_idx: usize,
    pub(super) deal_idx: usize,
    pub(super) is_move_first: bool,
}

pub(super) struct OwnedStreamJob {
    pub(super) ruleset: RulesetConfig,
    pub(super) players: usize,
    pub(super) target: i16,
    pub(super) game_idx: usize,
    pub(super) deal_idx: usize,
    pub(super) kind: BayesMatchKind,
    pub(super) deck: Option<Arc<[CardDef]>>,
    pub(super) agents: Vec<AsyncSeatAgent>,
}

/// Target-, player-count-, and turn-order-aware coarse-bucket LPT scheduling grouped by `spec_idx`:
/// starts slowest stragglers first while keeping same-ruleset games clustered together so Metal
/// `FiLM` `u_rules` shrinks ~5x!
pub(super) fn sort_jobs_lpt(jobs: Vec<BayesGameJob>) -> Vec<BayesGameJob> {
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
        (est_leaves(b) / 512)
            .cmp(&(est_leaves(a) / 512))
            .then(a.spec_idx.cmp(&b.spec_idx))
            .then(b.players.cmp(&a.players))
            .then(a.game_idx.cmp(&b.game_idx))
    });
    let mut opt_jobs: Vec<Option<BayesGameJob>> = jobs.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|i| opt_jobs[i].take())
        .collect()
}

pub(super) struct CellJobWindow {
    pub(super) spec_idx: usize,
    pub(super) players: usize,
    pub(super) target: i16,
    pub(super) dup_len: usize,
    pub(super) is_move_first: bool,
    pub(super) cur_sym: usize,
    pub(super) want_sym: usize,
    pub(super) cur_ec: usize,
    pub(super) want_ec: usize,
    pub(super) cur_cp: usize,
    pub(super) want_cp: usize,
    pub(super) cur_mix: usize,
    pub(super) cur_pol0: usize,
    pub(super) want_pol0: usize,
}

pub(super) fn push_cell_match_jobs(
    jobs: &mut Vec<BayesGameJob>,
    cell_key: &str,
    w: &CellJobWindow,
) {
    for g in w.cur_sym..w.want_sym {
        jobs.push(BayesGameJob {
            cell_key: cell_key.to_owned(),
            spec_idx: w.spec_idx,
            players: w.players,
            target: w.target,
            kind: BayesMatchKind::Sym,
            game_idx: g,
            deal_idx: g,
            is_move_first: w.is_move_first,
        });
    }
    if w.players == 2 {
        for g in w.cur_ec..w.want_ec {
            jobs.push(BayesGameJob {
                cell_key: cell_key.to_owned(),
                spec_idx: w.spec_idx,
                players: 2,
                target: w.target,
                kind: BayesMatchKind::Ec,
                game_idx: g,
                deal_idx: g / w.dup_len,
                is_move_first: w.is_move_first,
            });
        }
        for g in w.cur_cp..w.want_cp {
            jobs.push(BayesGameJob {
                cell_key: cell_key.to_owned(),
                spec_idx: w.spec_idx,
                players: 2,
                target: w.target,
                kind: BayesMatchKind::Cp,
                game_idx: g,
                deal_idx: g / w.dup_len,
                is_move_first: w.is_move_first,
            });
        }
    } else {
        let want_mix = w.want_ec.max(w.want_cp);
        for g in w.cur_mix..want_mix {
            jobs.push(BayesGameJob {
                cell_key: cell_key.to_owned(),
                spec_idx: w.spec_idx,
                players: w.players,
                target: w.target,
                kind: BayesMatchKind::Mix,
                game_idx: g,
                deal_idx: g / w.dup_len,
                is_move_first: w.is_move_first,
            });
        }
    }
    for g in w.cur_pol0..w.want_pol0 {
        jobs.push(BayesGameJob {
            cell_key: cell_key.to_owned(),
            spec_idx: w.spec_idx,
            players: w.players,
            target: w.target,
            kind: BayesMatchKind::PolProxy,
            game_idx: g,
            deal_idx: g,
            is_move_first: w.is_move_first,
        });
    }
}

pub(super) struct TierAgents {
    pub(super) club_sym: AsyncSeatAgent,
    pub(super) exp0: AsyncSeatAgent,
    pub(super) clb0: AsyncSeatAgent,
    pub(super) pol0: AsyncSeatAgent,
}

pub(super) fn build_owned_stream_jobs(
    sorted_jobs: &[BayesGameJob],
    rulesets: &[RulesetConfig],
    crn_decks: &HashMap<(usize, usize), Arc<[CardDef]>>,
    tiers: &TierAgents,
) -> Vec<OwnedStreamJob> {
    sorted_jobs
        .iter()
        .map(|job| {
            let p = job.players;
            let agents: Vec<AsyncSeatAgent> = match job.kind {
                BayesMatchKind::Sym => vec![tiers.club_sym; p],
                BayesMatchKind::Ec => vec![tiers.exp0, tiers.clb0],
                BayesMatchKind::Cp => vec![tiers.clb0, tiers.pol0],
                BayesMatchKind::Mix => match p {
                    3 => vec![tiers.exp0, tiers.clb0, tiers.pol0],
                    4 => vec![tiers.exp0, tiers.clb0, tiers.clb0, tiers.pol0],
                    5 => vec![tiers.exp0, tiers.clb0, tiers.clb0, tiers.pol0, tiers.pol0],
                    _ => vec![
                        tiers.exp0, tiers.clb0, tiers.pol0, tiers.exp0, tiers.clb0, tiers.pol0,
                    ],
                },
                BayesMatchKind::PolProxy => vec![tiers.pol0; p],
            };
            OwnedStreamJob {
                ruleset: rulesets[job.spec_idx].clone(),
                players: p,
                target: job.target,
                game_idx: job.game_idx,
                deal_idx: job.deal_idx,
                kind: job.kind,
                deck: crn_decks.get(&(p, job.deal_idx)).cloned(),
                agents,
            }
        })
        .collect()
}
