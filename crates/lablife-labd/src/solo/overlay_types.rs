//! Typed `serde` deserialization schemas for `solo-cqr-v3-calibration.json`,
//! `solo-cqr-v2-calibration.json`, and legacy Phase 1 / 1.5 Solo audience studies.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// Cached per-archetype summary for one solo wave SQLite database (independent of overlay JSON).
#[derive(Debug, Clone)]
pub struct WaveArchRaw {
    pub eval_family: &'static str,
    pub games_per_tier: i64,
    pub config_count: usize,
    pub best_config_label: String,
    pub best_total: f64,
    pub sk: f64,
    pub dr: f64,
    pub tn: f64,
    pub ae: f64,
    pub sf: f64,
    pub mn: f64,
    pub primary_win_rate: Option<f64>,
    pub victory_lap_frac: Option<f64>,
}

/// Unparsed per-tier heavy diagnostic JSON blobs retained for on-demand `/api/solo/config-details`
/// so large Bayes datasets (`> 250` configs) skip parsing & shipping ~74k unused JSON blobs on bulk loads.
#[derive(Debug, Clone)]
pub struct RawTierDiagJson {
    pub agent_tier: String,
    pub defeat_reasons_json: String,
    pub power_offered_json: String,
    pub power_picked_json: String,
    pub mode_metrics_json: String,
}

/// Cached SQLite tables extracted from one selected solo dataset database.
#[derive(Debug, Clone)]
pub struct SoloDatasetDbSnap {
    pub updated_at: Option<String>,
    pub run: Option<Value>,
    pub configs: Vec<Value>,
    pub config_jsons: HashMap<String, String>,
    pub tier_diag_deferred: bool,
    pub raw_tier_diags: HashMap<String, Vec<RawTierDiagJson>>,
    pub ablations: Vec<Value>,
}

/// Wire-exact per-cohort score entry embedded in `SoloVariantOverlay`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SoloCohortOverlay {
    #[serde(rename = "score1To5")]
    pub score_1_to_5: f64,
    pub action_app: f64,
}

/// Wire-exact Wave-2 zero-component enhancement summary embedded in finalist overlays.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SoloWave2Overlay {
    pub unified_solo_bgg: f64,
    pub unified_ci80: [f64; 2],
    #[serde(rename = "poll1PRecPlusPct")]
    pub poll_1p_rec_plus_pct: f64,
    pub avatar_rec_plus_pct: f64,
    pub avatar_bounce_pct: f64,
    pub structural_lift_bgg: f64,
    pub avatar_lift_bgg: f64,
    #[serde(rename = "byCohortD1To5")]
    pub by_cohort_d1_to_5: BTreeMap<String, f64>,
}

/// Wire-exact per-variant / per-archetype Solo audience overlay serialized cleanly once.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SoloVariantOverlay {
    pub archetype: String,
    pub variant_id: String,
    pub unified_solo_bgg: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline_solo_bgg: Option<f64>,
    pub quant_solo_cqr_bgg: f64,
    pub quant_cqr80: Option<[f64; 2]>,
    #[serde(rename = "unified1PApprovalPct")]
    pub unified_1p_approval_pct: f64,
    pub top_choice_share_pct: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poll_best_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_rec_plus_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_bounce_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mech_delta_bgg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_finalist_unified: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_wave2_enhanced: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r10_policy_undertrained: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r10_note: Option<String>,
    pub by_cohort: BTreeMap<String, SoloCohortOverlay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wave2: Option<SoloWave2Overlay>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SoloCqrModeEvalRaw {
    #[serde(rename = "quantSoloCqrV2Bgg")]
    pub quant_solo_cqr_v2_bgg: f64,
    #[serde(rename = "poll1PRecPlus")]
    pub poll_1p_rec_plus: f64,
    #[serde(rename = "poll1PBest")]
    pub poll_1p_best: f64,
    pub mech_delta_bgg: f64,
    #[serde(rename = "avatarRecPlus")]
    pub avatar_rec_plus: f64,
    pub avatar_bounce: f64,
    #[serde(rename = "bySharedBoxCohortD1To5", default)]
    pub by_shared_box_cohort_d1_to_5: HashMap<String, f64>,
    #[serde(rename = "unifiedSoloBggV2")]
    pub unified_solo_bgg_v2: f64,
    pub unified_ci80: [f64; 2],
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SoloCqrFinalistRaw {
    pub mode_prefix: String,
    pub engine_label: String,
    #[serde(default)]
    pub archetype: Option<String>,
    pub current_baseline: SoloCqrModeEvalRaw,
    pub wave2_zero_component_enhanced: SoloCqrModeEvalRaw,
    pub wave2_structural_lift_bgg: f64,
    pub wave2_avatar_lift_bgg: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QuantPollRaw {
    pub p_best: f64,
    pub p_rec_plus: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QuantMechHealthRaw {
    pub mech_delta_bgg: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QuantCqrScoreRaw {
    pub point_bgg: f64,
    pub ci80: [f64; 2],
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SoloCqrQuantRowRaw {
    pub label: String,
    pub archetype: String,
    #[serde(default)]
    pub wave2_enhanced: bool,
    pub poll: QuantPollRaw,
    pub mech_health: QuantMechHealthRaw,
    #[serde(rename = "soloCqrV2")]
    pub solo_cqr_v2: QuantCqrScoreRaw,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MultiWaveConvPointRaw {
    pub dataset_key: String,
    #[serde(rename = "bestUnifiedEstBggV2")]
    pub best_unified_est_bgg_v2: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MultiWaveTrajectoryRaw {
    #[serde(default)]
    pub per_archetype_convergence: HashMap<String, Vec<MultiWaveConvPointRaw>>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SoloBtLeaderboardRow {
    pub code: String,
    pub engine_label: String,
    pub archetype: String,
    pub bt_log_strength: f64,
    pub mean_pairwise_win_rate: f64,
    pub stationary_single_cell_avatar_bgg: f64,
    pub bt_shrinkage_avatar_bgg: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BtTournamentRaw {
    #[serde(default)]
    pub leaderboard: Vec<SoloBtLeaderboardRow>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SoloPortfolioPackageRow {
    pub package_id: String,
    pub label: String,
    pub mode_count: u64,
    pub solo_rulebook_pages: f64,
    pub first_night_smooth_start_prob: f64,
    pub direct_rec_plus_prob: f64,
    pub empirical_rulebook_bloat_drag_bgg: f64,
    #[serde(rename = "portfolio1PSoloBggV3")]
    pub portfolio_1p_solo_bgg_v3: f64,
    #[serde(rename = "projectedOverall1To6PBoxBgg")]
    pub projected_overall_1_to_6p_box_bgg: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SoloWaveEvalRowRaw {
    pub label: String,
    pub archetype: String,
    #[serde(rename = "quantSoloCqrV3Bgg")]
    pub quant_solo_cqr_v3_bgg: f64,
    #[serde(rename = "unifiedSoloBggV3")]
    pub unified_solo_bgg_v3: f64,
    pub ci80: [f64; 2],
    #[serde(default)]
    pub r10_policy_undertrained: bool,
    #[serde(default)]
    pub r10_note: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PollSliceRaw {
    pub n: usize,
    pub mae: f64,
    pub spearman_rho: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PollSlicesRaw {
    #[serde(rename = "sharedBoxes2PPlus")]
    pub shared_boxes_2p_plus: PollSliceRaw,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RatingSliceRaw {
    pub n: usize,
    pub r2: f64,
    pub mae: f64,
    pub weighted_coverage80: f64,
    pub weighted_coverage90: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RatingSlicesRaw {
    #[serde(rename = "sharedBoxes2PPlus")]
    pub shared_boxes_2p_plus: RatingSliceRaw,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ValidationSummaryRaw {
    pub poll_rec_plus_slices: PollSlicesRaw,
    pub rating_and_split_conformal_slices: RatingSlicesRaw,
    pub simplex_violations: usize,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LoocvMetricsRaw {
    pub n: usize,
    pub r2: f64,
    pub mae: f64,
    pub pearson_r: f64,
    pub spearman_rho: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BenchmarkAnchorRaw {
    pub loocv_metrics: LoocvMetricsRaw,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HypeAuditRaw {
    pub neutral_strip91_calibrated_bgg: f64,
    pub hyped_strip91_calibrated_bgg: f64,
    pub hype_inflation_bgg_delta: f64,
    pub both_strictly_below_all_finalists: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SoloCqrCalibrationFile {
    pub schema_version: String,
    pub validation_summary: ValidationSummaryRaw,
    #[serde(rename = "empiricalDecision2BenchmarkAnchor")]
    pub empirical_decision2_benchmark_anchor: BenchmarkAnchorRaw,
    pub hype_immunity_negative_control_audit: HypeAuditRaw,
    pub finalist_unified_summary: Vec<SoloCqrFinalistRaw>,
    #[serde(rename = "all23Phase2QuantV2")]
    pub all23_phase2_quant_v2: Vec<SoloCqrQuantRowRaw>,
    #[serde(default)]
    pub multi_wave_trajectory: Option<MultiWaveTrajectoryRaw>,
    #[serde(default)]
    pub pairwise_bradley_terry_tournament: Option<BtTournamentRaw>,
    #[serde(default)]
    pub multi_mode_portfolio_analysis: Vec<SoloPortfolioPackageRow>,
    #[serde(default)]
    pub v6_neural_evaluation_summary: Vec<SoloWaveEvalRowRaw>,
    #[serde(default)]
    pub wave4_evaluation_summary: Vec<SoloWaveEvalRowRaw>,
    #[serde(default)]
    pub wave45_evaluation_summary: Vec<SoloWaveEvalRowRaw>,
    #[serde(default)]
    pub wave5_evaluation_summary: Vec<SoloWaveEvalRowRaw>,
    #[serde(default)]
    pub wave55_evaluation_summary: Vec<SoloWaveEvalRowRaw>,
    #[serde(default)]
    pub v7_neural_evaluation_summary: Vec<SoloWaveEvalRowRaw>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LegacyCohortRaw {
    #[serde(rename = "score1To5")]
    pub score_1_to_5: f64,
    #[serde(default)]
    pub action_app: Option<f64>,
    #[serde(default)]
    pub action_app_pct: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LegacyRankedModeRaw {
    pub id: String,
    pub archetype: String,
    pub unified_solo_bgg: f64,
    pub quant_solo_cqr_bgg: f64,
    #[serde(default)]
    pub quant_cqr80: Option<[f64; 2]>,
    #[serde(rename = "unified1PApprovalPct")]
    pub unified_1p_approval_pct: f64,
    pub top_choice_share_pct: f64,
    #[serde(default)]
    pub by_cohort: HashMap<String, LegacyCohortRaw>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LegacyAudienceStudyFile {
    #[serde(default)]
    pub study_id: Option<String>,
    #[serde(default)]
    pub ranked_wave1_finalists: Option<Vec<LegacyRankedModeRaw>>,
    #[serde(default)]
    pub ranked_solo_modes: Option<Vec<LegacyRankedModeRaw>>,
}
