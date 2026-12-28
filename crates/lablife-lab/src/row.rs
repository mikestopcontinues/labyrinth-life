//! Canonical per-cell lab evaluation telemetry row shared across Bayesian sweeps,
//! surrogates, and lab persistence.

use lablife_audience::RulesetAxes;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LabRow {
    pub wave: u8,
    pub id: String,
    pub label: String,
    pub players: usize,
    pub target: i16,
    pub games_per_match: usize,
    pub axes: RulesetAxes,
    // Pillar 1: Skill & Tactical Discovery (matched T=0.0 Plackett-Luce / rank skill)
    pub expert_rank_score: f32,
    pub club_rank_score: f32,
    pub policy_rank_score: f32,
    pub exp_minus_clb_rank: f32,
    pub clb_minus_pol_rank: f32,
    pub exp_vs_clb_wr: f32,
    pub avg_kl_policy_prior: f32,
    pub prior_top1_overthrown_rate: f32,
    pub avg_q_spread: f32,
    // Pillar 2: Duration, Rounds/Player & Tail Stability
    pub avg_turns: f32,
    pub rounds_per_player: f32,
    pub p95_turns: f32,
    pub turns_cv: f32,
    pub sd_rate: f32,
    pub draw_rate: f32,
    #[serde(default)]
    pub sd_or_draw_rate: Option<f32>,
    // Pillar 3: Arc, Climax, Loss-Aversion & Trade-Off Coherence
    pub avg_late_lead_changes: f32,
    pub second_half_close_tension: f32,
    pub midpoint_leader_conversion_lift: f32,
    pub avg_runner_up_margin: f32,
    pub endowment_loss_turn_rate: f32,
    pub unclamped_punished_turn_rate: f32,
    pub void_rate_when_goal_live: f32,
    pub dead_end_dodge_rate: f32,
    #[serde(default)]
    pub scoring_turn_rate: f32,
    pub command_damage_ratio: f32,
    // Pillar 4: Physical Seat Fairness & 16-Power Health
    pub max_seat_skew: f32,
    pub physical_seat_wrs: Vec<f32>,
    pub min_power_hand_play_ratio: f32,
    pub max_power_fizzle_rate: f32,
    pub power_bt_spread: f32,
    // Extra diagnostics
    pub avg_dead_ends: f32,
    pub avg_voids: f32,
    pub avg_sanctuary_self: f32,
    pub avg_sanctuary_perimeter: f32,
    pub avg_void_swaps: f32,
    pub avg_void_keeps: f32,
    // 4-Pillar Pareto Scores (0..100 each) + Hard Feasibility Gates
    pub pillar_skill: f32,
    pub pillar_pacing: f32,
    pub pillar_arc: f32,
    pub pillar_fairness: f32,
    pub pareto_mean: f32,
    pub hard_gate_passed: bool,
    pub gate_failures: Vec<String>,
}

impl LabRow {
    /// Exact union rate `P(sudden_death ∪ draw)`, falling back to `(sd_rate + draw_rate).min(1.0)`
    /// ONLY when deserializing legacy persisted JSON/SQLite rows that lack `sd_or_draw_rate`.
    #[inline]
    #[must_use]
    pub fn effective_sd_or_draw_rate(&self) -> f32 {
        self.sd_or_draw_rate
            .unwrap_or_else(|| (self.sd_rate + self.draw_rate).min(1.0))
    }
}

/// Minimum seat-balanced & duplicate-deal-complete increment for player count `p`.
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

/// Compact per-cell uncertainty summary paired with `LabRow` so Bayesian posteriors have exact
/// per-match sample counts, empirical SEs, score-margin moments, and paired-CRN deal records.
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
    pub sd_count: u32,
    pub draw_count: u32,
    #[serde(default)]
    pub sd_or_draw_count: Option<u32>,
    pub vvl_tot: u64,
    pub ded_tot: u64,
    pub mv_tot: u64,
    pub unclamp_tot: u64,
    pub scoring_turn_tot: u64,
    pub pturn_tot: u64,
    pub max_fizzle_num: u64,
    pub max_fizzle_den: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CellOutput {
    pub cell_key: String,
    pub row: LabRow,
    pub uncertainty: CellUncertaintySummary,
}
