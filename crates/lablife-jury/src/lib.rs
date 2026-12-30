//! Rust role-copy evaluation, linguistics, print-scale Role Hexagon clearance,
//! human rater PPI++ calibration, 32x32 rotational icon orthogonality audit, and
//! multi-model LLM `JudgeProvider` orchestration.
#![forbid(unsafe_code)]

pub mod calibration;
pub mod clearance;
pub mod error;
pub mod icons;
pub mod linguistics;
pub mod provider;
pub mod publish;
pub mod recalibrate;
pub mod rescore;
pub mod role_eval;
pub mod role_prompts;
pub mod workflow;

pub use calibration::{
    CALIBRATION_POOL_FILENAME, HumanPpiCalibrationSummary, HumanRoleCalibrationPool,
    HumanRoleCalibrationPoolEntry, HumanRoleRatingEntry, HumanRoleRatingsStore,
    RaterProfileSummary, UpsertHumanRatingInput, build_calibration_model_map,
    compute_human_ppi_calibration_summary, map_model_composite100_to_1to5, normalize_rater_slug,
    remove_human_role_rating, resolve_calibration_pool_path, run_calibrate_files,
    upsert_human_role_rating,
};
pub use clearance::{
    ClearanceStatus, DEFAULT_SAFE_MARGIN_MM, DeckClearanceAuditReport, FormattedCustomRoleText,
    RoleClearanceAuditRow, audit_roles_clearance, audit_roles_json_file, classify_clearance,
    measure_multiline_role_clearance_mm, pointy_top_hex_half_width_at_y,
    resolve_custom_role_formatting,
};
pub use error::{JuryError, JuryResult};
pub use icons::{
    CanonicalCvdDiagnostics, CvdMode, CvdModeReport, CvdPairDelta, GlyphOpticalMeta,
    GlyphPairRotationalSimilarity, HEX_ROTATION_DEGREES, IconReadabilityGate,
    IconSystemAuditReport, MAX_BALANCED_INK_RATIO, MILD_CVD_SEVERITY, MIN_BALANCED_INK_RATIO,
    MIN_WCAG_AAA_BLACK_CONTRAST, ParsedSvgSegment, RasterizedGlyphRotations, SEVERE_CVD_SEVERITY,
    ciede2000, compute_fuzzy_mask_iou, evaluate_canonical_cvd_diagnostics,
    evaluate_canonical_icon_system, evaluate_icon_system_orthogonality, oklch_to_linear_srgb,
    parse_svg_path_segments, rasterize_svg_path_rotations, transform_svg_path_uniform,
};
pub use linguistics::{
    RoleComedicDevice, RoleHumanDomain, RoleLinguisticFeatures, RoleOntology, RoleRegister,
    RoleSlopSignal, RoleSyntacticFrame, RoleWorldLayer, classify_role_syntactic_frame,
    compute_ontology_agency_gate_z, credible_band_kl_divergence, elastic_attribute_spectrum,
    extract_content_stems, extract_role_linguistic_features,
    extract_role_linguistic_features_with_canon, format_elastic_attribute_pair,
    infer_default_ontology_from_agency, is_bare_proper_name_pun, is_boundary_power_pair,
    is_fake_first_name_vignette, is_formulaic_pun_place_cliche,
};
pub use provider::{
    AGENCY_RUBRIC, CliJudgeProvider, DEFAULT_ASTRA_MODEL, DEFAULT_CARBON_MODEL,
    DEFAULT_DECISION2_MODEL, DEFAULT_FABLE_MODEL, DEFAULT_GROK_MODEL, DecisionJudgeProvider,
    DecisionRequest, JudgeProvider, JudgeRequest, MIN_FRONTIER_MAX_TOKENS, MockDecisionProvider,
    MockJudgeProvider, VOICE_RUBRIC, build_decision2_request_body, build_gemini_request_body,
    extract_decision2_expected_score_1_to_5, parse_decision2_response, parse_json_object_from_text,
};
#[cfg(feature = "http")]
pub use provider::{
    AnthropicJudgeProvider, GeminiDecisionProvider, GeminiJudgeProvider, OpenRouterJudgeProvider,
    build_anthropic_request_body, build_openrouter_request_body, ensure_pq_tls_provider,
};
pub use publish::{
    AuditMethodology, AuditSummary, CategoryPpiShiftOut, PUBLISHED_AUDIT_STUDY_ID,
    PUBLISHED_PPI_STUDY_ID, PUBLISHED_PROMPT_COMMIT, PublishAuditInput, PublishAuditOutput,
    PublishedAuditDocument, PublishedAuditRow, PublishedPpiDocument, PublishedPpiSummary,
    PublishedRaterSummary, ScoringWeightsMap, run_publish_audit,
};
pub use recalibrate::{
    EqualWeightBaselineSummary, PanelCoverageSummary, RecalibrateAlignArg, RecalibratePanelInput,
    RecalibratePanelReport, RecalibratePoolEntry, RecalibratePoolFile, format_recalibrate_summary,
    run_recalibrate_panel,
};
pub use rescore::{
    RESCORE_DEFAULT_CONCURRENCY, RESCORE_DEFAULT_FILENAME, RESCORE_DEFAULT_STUDY_ID,
    RESCORE_RAW10_FORMULA, RESCORE_SCHEMA_VERSION, Rescore120CardResult, Rescore120Checkpoint,
    Rescore120Input, Rescore120Output, RescoreSourceProvenance, RescoreTargetRole,
    compute_rescore_prompt_fnv1a64, default_rescore_out_path, hash_rescore_prompt_components,
    load_rescore_targets_from_base_json, load_rescore_targets_from_pool_json,
    run_rescore_120_with_panel, run_rescore_120_workflow,
};
pub use role_eval::{
    All120Audit, All120AuditRow, CriticNotes, Decision2SingleEvaluation,
    EvaluatedWritersRoomOption, FiveModelPanelResult, ModelStatPair,
    PROMPT_V2_RUBRIC_ANCHOR_CARD_IDS, PROMPT_V2_SCORING_WEIGHTS, PanelModelIds, PooledModelStats,
    QueuedGenRequest, QueuedGenStatus, RawModelScores10, RawWriterSeed, SetFitScoreInput,
    SingleCriticEvaluation, UNIFIED_191_PROMPT_V2_STATS, UpsertOptionMetadata,
    WritersRoomCardEntry, WritersRoomPayload, build_evaluated_custom_option,
    compute_peer_set_harmony_pts, compute_unified_set_fit_score_100,
    evaluate_single_role_with_providers, interleave_seeds_across_writers, upsert_evaluated_option,
    upsert_evaluated_option_in_place, write_json_atomically,
};
pub use role_prompts::{
    FORBIDDEN_RULE_BLURBS, QueuedCardPromptSpec, SINGLE_CRITIC_SYSTEM_PROMPT, SINGLE_ROLE_BIBLE,
    assert_zero_rule_blurbs, build_queued_writer_pod_prompt, build_single_critic_prompt,
    single_critic_json_schema,
};
pub use workflow::{
    AudienceArtifactPaths, CriticPanelConfig, EvalRoleWorkflowInput, EvalRoleWorkflowOutput,
    GenRolesWorkflowInput, GenRolesWorkflowOutput, load_queued_gen_request,
    resolve_default_data_dir, run_eval_role_workflow, run_gen_roles_workflow,
    run_gen_roles_workflow_with_panel,
};
