//! Pure zero-Burn, zero-`unsafe` BGG audience modeling, CQR v3 conformal scorer & trainer,
//! and calibrated Solo BGG / PPI++ estimators.
//!
//! # Architecture & Tabletoss Reuse Seam
//!
//! This crate intentionally separates two conceptual layers:
//! - **Game-agnostic platform core** (reusable directly by Tabletoss and future games):
//!   - [`solo`] — solo cohort audience model, shared-box uplift, and optimal-tuning PPI++
//!     estimator (`compute_ppi_estimate`).
//!   - [`overhead`] — game-agnostic cognitive, teachability, upkeep, memory, clause-overlap, and
//!     component-burden overhead model calibrated in empirical BGG review-incidence units.
//!   - [`cqr::model`] / [`cqr::train`] / [`cqr::validate`] — generic GBDT, ridge, and conformal
//!     quantile runtime & training primitives.
//! - **Labyrinth Life feature adapter**:
//!   - [`axes`] — maps Labyrinth Life's 14 `v13` ruleset axes into validated `RulesetSpec` values.
//!   - [`overhead_labyrinth`] — maps Labyrinth's 14 axes (honoring the double-sided hex-card
//!     tracker constraint) into [`overhead::CognitiveOverhead`] and frozen chassis weight.
//!   - [`coalition`] — translates Labyrinth simulation telemetry and `RulesetSpec` into
//!     `GameDesignProfile` and player-count poll predictions.
//!   - `cqr::{features, wave_features, specs}` — projects Labyrinth axes and telemetry onto the
//!     pinned `featureSpecHash` (`9f1a4da6b18e7f5c`) vector expected by the v3 runtime model.
#![forbid(unsafe_code)]

pub mod axes;
pub mod coalition;
pub mod cqr;
pub mod error;
pub mod judge_calibration;
mod judge_calibration_math;
mod judge_calibration_types;
pub mod overhead;
pub mod overhead_labyrinth;
pub mod release_convergence;
mod release_convergence_craft;
mod release_convergence_gaps;
mod release_convergence_types;
pub mod solo;
mod solo_portfolio;
pub mod solo_space;
mod solo_space_modes;
mod solo_space_parse;

pub use axes::{
    BoardKind, INFINITE_PLAYMAT_RADIUS, RulesetAxes, SanctuarySlotKind, count_rules_weight,
    try_build_ruleset_from_axes,
};
pub use coalition::{
    AggregateAudienceMetrics, AudienceInput, AvatarCohortCard, AvatarCohortDeck,
    BggPlayerCountPollRow, CohortEvalSummary, DeductionAndTeachDiagnostics, GameDesignProfile,
    PlayerCountTelemetrySlice, RankedAudienceResult, TriggeredBounceGate,
    compute_deduction_and_teach_diagnostics, evaluate_single_permutation,
    predict_bgg_player_count_poll, rank_permutations_on_audience_pareto_frontier,
    translate_telemetry_to_design_profile,
};
pub use cqr::{
    BggCqrModelV3, CqrAudienceSummaryInput, CqrEvaluationOutput, CqrIntermediateDebug,
    CqrTelemetryInput, CqrUncertaintyOptions, DENSE_FEATURE_SPECS, FlatGbdtEnsemble,
    MATURE_STANDALONE_MIN_AGE, MATURE_STANDALONE_YEAR, PROJECTION_VERSION,
    SerializedResidualQuantileHead, SerializedRidgeWeights, WithinGameReviewModel,
    compute_feature_spec_hash, compute_feature_spec_hash_id, evaluate_cqr_mean_bgg,
    evaluate_cqr_mean_bgg_with_elasticity, evaluate_cqr_ruleset, evaluate_cqr_ruleset_with_debug,
    evaluate_cqr_ruleset_with_elasticity, exceedance_from_calibrated_quantiles, load_cqr_model_v3,
    parse_and_validate_cqr_model_v3,
};
pub use error::{AudienceError, AudienceResult};
pub use judge_calibration::{
    CategoryPpiResidual, HumanRaterLabel, JudgeCalibrationConfig, JudgeCalibrationReport,
    JudgeItemScore, JudgeNormStat, JudgeStandaloneMetrics, LambdaSensitivityRow, OofItemPrediction,
    PairedComparatorSummary, RaterAlignMode, try_fit_loco_judge_calibration,
};
pub use overhead::{
    CLEAN_BASE_CLUTTER_RATE, CLUTTER_WEIGHT_COMPONENT, CLUTTER_WEIGHT_MEMORY,
    CLUTTER_WEIGHT_OVERLAP, CLUTTER_WEIGHT_TEACH_MIN, CLUTTER_WEIGHT_UPKEEP, CognitiveOverhead,
    OverheadElasticity, RAW_EMPIRICAL_CLUTTER_RATE, RULE_CLUTTER_BETA, RULE_CLUTTER_BETA_SE,
    RUNTIME_BASELINE_CLUTTER_RATE, RUNTIME_TO_RAW_CLUTTER_SCALE,
};
pub use overhead_labyrinth::{
    LABYRINTH_BASE_TEACH_MINUTES, LABYRINTH_INTRINSIC_CHASSIS_WEIGHT, labyrinth_cognitive_overhead,
    labyrinth_cognitive_overhead_from_axes,
};
pub use release_convergence::{
    AttributionKind, ConvergenceContribution, EXTERNAL_DECK_OBJECTIVE_MEAN, EffortLevel,
    EvidenceTier, GapAttributionItem, MAX_SOLO_VOTER_SHARE, MultiRulesConvergenceInput,
    OpportunityLever, PhysicalReleaseGates, PillarScorecard, ReleaseConvergenceConfig,
    ReleaseConvergenceInput, ReleaseConvergenceReport, ReleasePillarId, RoleDeckConvergenceInput,
    SoloConvergenceInput, VisionCohortWeights, VisualCraftConvergenceInput,
    try_compute_release_convergence,
};
pub use solo::{
    DEFAULT_PAIR_RULES_OVERHEAD_BGG, PpiEstimate, SharedBoxPairUplift, SharedBoxPortfolioSummary,
    SharedBoxUplift, SoloAudienceResult, SoloEvalAudienceBundle, SoloEvalProfileInput,
    SoloModeProfile, SoloPortfolioEntry, build_solo_mode_profile, compute_ppi_estimate,
    evaluate_shared_box_uplift, evaluate_solo_mode_bgg, try_evaluate_shared_box_portfolio,
    try_evaluate_shared_box_uplift, try_evaluate_solo_eval_profile, try_evaluate_solo_mode_bgg,
};
