//! Calibrated BGG Audience Coalition & Telemetry Bridge (v10 3A recalibration).

mod eval;
mod poll;
mod profile;

pub use eval::{
    AudienceInput, evaluate_single_permutation, rank_permutations_on_audience_pareto_frontier,
};
pub use poll::predict_bgg_player_count_poll;
pub use profile::{compute_deduction_and_teach_diagnostics, translate_telemetry_to_design_profile};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarCohortDeck {
    pub cohorts: Vec<AvatarCohortCard>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarCohortCard {
    pub cohort_id: String,
    pub market_role: String,
    pub weight: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerCountTelemetrySlice {
    pub player_count: usize,
    pub avg_turns: f64,
    pub dead_ends_per_game: f64,
    pub voids_per_game: f64,
    pub sudden_death_rate: f64,
    pub deadlock_or_timeout_rate: f64,
    pub mean_power_fizzle_rate: f64,
    pub skill_win_rate: Option<f64>,
    pub negative_sting_turn_rate: Option<f64>,
    #[serde(alias = "dead_end_dodge_rate")]
    pub dead_end_dodge_rate_per_100_turns: Option<f64>,
    #[serde(alias = "void_rate_when_goal_live")]
    pub void_rate_when_goal_live_per_100_turns: Option<f64>,
    #[serde(default, alias = "scoring_turn_rate")]
    pub scoring_turn_rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BggPlayerCountPollRow {
    pub p: usize,
    pub min: i32,
    #[serde(rename = "waitSec")]
    pub wait_sec: i32,
    pub best: f64,
    pub rec: f64,
    #[serde(rename = "notRec")]
    pub not_rec: f64,
    pub verdict: &'static str,
}

#[derive(Debug, Clone)]
pub struct DeductionAndTeachDiagnostics {
    pub negative_deduction_channels: usize,
    pub deduction_magnitude_sum: i32,
    pub prospect_loss_aversion_penalty: f64,
    pub estimated_teach_minutes: f64,
    pub rule_clutter_incidence: f64,
    pub overhead: crate::overhead::CognitiveOverhead,
    pub mean_dead_end_dodge_rate_per_100_turns: f64,
    pub mean_live_goal_void_rate_per_100_turns: f64,
    pub exploit_gameyness_penalty: f64,
    pub low_stakes_flatness_penalty: f64,
    pub playmat_profile: &'static str,
}

#[derive(Debug, Clone)]
pub struct GameDesignProfile {
    pub id: String,
    pub name: String,
    pub weight: f64,
    pub play_time_minutes: i32,
    pub play_time_minutes_exact: f64,
    pub true_sweet_spot_max_players: usize,
    pub brisk_pacing: f64,
    pub living_spatial_map: f64,
    pub multi_use_card_combo: f64,
    pub direct_conflict_teeth: f64,
    pub peaceful_cozy_signal: f64,
    pub agency_control: f64,
    pub arbitrary_chaos_risk: f64,
    pub stall_ap_lockout_risk: f64,
    pub craft_visual_presence: f64,
    pub ergonomic_legibility: f64,
    pub flimsy_micro_filler_signal: f64,
    pub sterile_nameless_abstract: f64,
    pub character_satire_warmth: f64,
    pub fomo_withheld_risk: f64,
    pub honest_expectation_framing: f64,
}

#[derive(Debug, Clone)]
pub struct TriggeredBounceGate {
    pub reason: &'static str,
}

#[derive(Debug, Clone)]
pub struct CohortEvalSummary {
    pub cohort_id: String,
    pub market_role: String,
    pub cohort_weight: f64,
    pub realized_buyer_share_weight: f64,
    pub top_of_funnel_pull: f64,
    pub expected_bgg_rating: f64,
    pub pct_delight_8_plus: f64,
    pub pct_bounce_5_minus: f64,
    pub predicted_churn_rate: f64,
    pub triggered_gates: Vec<TriggeredBounceGate>,
}

#[derive(Debug, Clone)]
pub struct AggregateAudienceMetrics {
    pub expected_bgg_rating: f64,
    pub predicted_churn_rate: f64,
}

#[derive(Debug, Clone)]
pub struct RankedAudienceResult {
    pub permutation_id: String,
    pub coalition: f64,
    pub core_bgg: f64,
    pub addr_bgg: f64,
    pub buyer_bgg: f64,
    pub churn_pct: f64,
    pub strategy_24p: f64,
    pub social_46p: f64,
    pub loss_aversion: f64,
    pub teach_min: f64,
    pub weight: f64,
    pub play_time_min: i32,
    pub play_time_min_exact: f64,
    pub sweet_max_p: usize,
    pub best_at: String,
    pub pareto_audience: bool,
    pub frictions: Vec<String>,
    pub cohorts: Vec<(String, f64, f64)>,
    pub poll: Vec<BggPlayerCountPollRow>,
}

#[inline]
pub(super) fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

#[inline]
pub(super) fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}
