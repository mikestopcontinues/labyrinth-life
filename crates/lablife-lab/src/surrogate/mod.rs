//! Pure zero-I/O Bayesian surrogate, game-agnostic declarative [`FactorSpace`] registry,
//! CSR sparse weighted ridge regression, hierarchical pooling, CRN control variates,
//! and target-curve optimization core.

mod cokriging;
mod factor_space;
mod features;
mod hierarchical;
mod keys;
mod metrics;
mod multi_mode_acq;
mod multi_mode_bayes;
mod multi_mode_delta;
mod multi_mode_extrap;
mod multi_mode_keys;
mod multi_mode_marginals;
mod multi_mode_obs_se;
mod multi_mode_space;
mod multi_mode_sweep;
mod ridge;
mod scoring;
mod solo_acq_adapter;
mod solo_space;
mod space_core;
mod space_index;
mod space_sampling;
mod space_validate;
mod target_opt;
mod types;
mod unified_acq;

pub use cokriging::{
    CrnControlVariateStats, adjust_cell_with_crn_cv, bivariate_margin_cokriging, cholesky_5x5,
    cokriging_update_5p, fit_crn_control_variates, sherman_morrison_update, try_cholesky_5x5,
};
pub use factor_space::{FactorAxisSpec, FactorFeatureBasis, FactorInteraction, FactorSpace};
pub use features::{
    CANON_TARGET_BY_P, RuleBaseFeatures, build_feature_plan_spec, eval_feature_sparse_avg,
    eval_feature_sparse_for_cell, eval_feature_sparse_from_base, precompute_rule_base,
    standardized_target_z,
};
pub use hierarchical::{
    HierarchicalRidgeResult, PooledDesignMatrix, PooledObs, build_pooled_design_matrix,
    fit_hierarchical_ridge_and_project, fit_hierarchical_ridge_from_design,
};
pub use keys::{
    NormalizedAxes, baseline_target_points, effective_chapters_mode, effective_charm_mode,
    effective_fresh_hex, effective_goal_swap, effective_greed_reinvention, effective_luck_mode,
    effective_philosophy_mode, effective_sanctuary_mode, effective_side_hustle_mode,
    effective_stealth_mode, format_decoupled_label, format_opt_config_key, full_key,
    parse_config_key_axes, parse_config_key_axes_strict, resolve_auto_targets, rule_only_key,
    semantic_cell_key,
};
pub use metrics::{
    METRIC_BASE_PRIOR_SD, METRIC_BOUNDS, METRIC_DEFAULTS, METRIC_NAMES, MetricId, MetricVec,
    NUM_METRICS, PerPlayer, PlayerCount, cell_to_metrics, empirical_bayes_block_se, row_to_metrics,
    sampling_se_for_metric, sampling_se_for_metric_id,
};
pub use multi_mode_acq::{
    MultiModeBatchConfig, MultiModeBatchSelection, ParetoFrontierSummary, ParetoPoint,
    compute_multi_mode_pareto, select_multi_mode_batch, select_multi_mode_batch_masked,
    select_multi_mode_batch_masked_with_kb,
};
pub use multi_mode_bayes::{
    CellPosterior, EvalFidelity, MultiModeObservation, MultiModeResidualOptions,
    MultiModeSurrogate, MultiModeSurrogateConfig, fit_multi_mode_surrogate,
    fit_multi_mode_surrogate_with_options,
};
pub use multi_mode_keys::{SingleKnobDiff, find_single_knob_neighbors};
pub use multi_mode_marginals::MarginalAxisPosterior;
pub use multi_mode_obs_se::estimate_solo_obs_se;
pub use multi_mode_space::{
    ModeSliceSpec, MultiModeCellId, MultiModeFactorSpace, MultiModeSpaceSpec, SingleKnobNeighbor,
};
pub use multi_mode_sweep::{MultiModeActiveMask, MultiModeSamplerConfig, MultiModeSweepConfig};
pub use ridge::{
    CholeskyStats, RidgeOptions, cholesky_invert, cholesky_invert_with_stats,
    fit_weighted_ridge_sparse, fit_weighted_ridge_sparse_with_options, pack_beta_f32,
    pack_cov_upper_f32, pack_csr_matrix, predict_ridge_sparse, quad_form_sparse, unpack_beta_f32,
    unpack_cov_upper_f32,
};
pub use scoring::{
    AiCellScore, Mulberry32, NormalSampler, compute_hypervolume, quantile, score_cell_ai,
};
pub use solo_acq_adapter::{
    SOLO_FROZEN_OBJECTIVE_SCALES, SoloStageAAdapter, SoloStageBAdapter,
    select_solo_promote_unified, select_solo_screen_unified,
};
pub use solo_space::{SoloFactorSpaceAdapter, SoloFactorSpaceSpec};
pub use space_core::{CartesianSpace, MpAxisSpaceAdapter};
pub use space_index::{GridConfigChoices, format_config_id, format_extra_slug, format_sk_slug};
pub use space_sampling::enumerate_active_one_edit_keys;
pub use target_opt::{
    TargetCurveBasis, condition_target_curve_1d, predict_ridge_target_curve_exact,
    solve_monotonic_targets,
};
pub use types::{
    BoardId, CARRY_OVER_PER_BOARD, CsrMatrix, EXACT_ENUM_THRESHOLD, FeatureInteractionSpec,
    FeaturePlanDomains, FeaturePlanSpec, GridConfig, MAX_PERSISTED_SURROGATES,
    NEIGHBOR_CAP_PER_BOARD, NEIGHBOR_LEADERS_PER_BOARD, PLAYERS, PRIMARY_PLAYERS,
    PROBE_TOTAL_BUDGET, RidgeFit, SkCombo, SparseRow, SweepAxesConfig, SweepConfig,
    SweepConstraints, SweepSamplerConfig, TOP_K_KITS, TargetRangeConfig,
};
pub use unified_acq::{
    AcqBudget, AcqCandidateSpec, AcqDiagnostics, AcqDistribution, AcqSelector, JointActionDraw,
    PosteriorAdapter, ScalarizationMode, StreamRng, UnifiedAcqConfig, UnifiedBatchResult,
    cholesky_lower_with_diagnostics, draw_correlated_vector, select_unified_batch,
};
