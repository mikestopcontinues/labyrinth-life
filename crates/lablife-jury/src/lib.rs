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
    FormattedCustomRoleText, measure_multiline_role_clearance_mm, pointy_top_hex_half_width_at_y,
    resolve_custom_role_formatting,
};
pub use error::{JuryError, JuryResult};
pub use icons::{
    GlyphOpticalMeta, GlyphPairRotationalSimilarity, HEX_ROTATION_DEGREES, IconSystemAuditReport,
    ParsedSvgSegment, RasterizedGlyphRotations, compute_fuzzy_mask_iou,
    evaluate_canonical_icon_system, evaluate_icon_system_orthogonality, parse_svg_path_segments,
    rasterize_svg_path_rotations, transform_svg_path_uniform,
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
#[cfg(feature = "http")]
pub use provider::{AnthropicJudgeProvider, GeminiJudgeProvider};
pub use provider::{
    CliJudgeProvider, JudgeProvider, JudgeRequest, MockJudgeProvider, build_gemini_request_body,
    parse_json_object_from_text,
};
pub use role_eval::{
    AI_1222_POOLED_STATS, All120Audit, All120AuditRow, CANONICAL_120_POOLED_STATS, CriticNotes,
    DEFAULT_POOLED_582_STATS, Decision2SingleEvaluation, EvaluatedWritersRoomOption,
    FiveModelPanelResult, ModelStatPair, PooledModelStats, QueuedGenRequest, QueuedGenStatus,
    RawModelScores10, RawWriterSeed, SetFitScoreInput, SingleCriticEvaluation,
    UpsertOptionMetadata, WritersRoomCardEntry, WritersRoomPayload, build_evaluated_custom_option,
    compute_peer_set_harmony_pts, compute_syntactic_compression_gate_z,
    compute_unified_set_fit_score_100, evaluate_single_role_with_providers,
    interleave_seeds_across_writers, upsert_evaluated_option, upsert_evaluated_option_in_place,
    write_json_atomically,
};
pub use role_prompts::{
    FORBIDDEN_RULE_BLURBS, QueuedCardPromptSpec, SINGLE_ROLE_BIBLE, assert_zero_rule_blurbs,
    build_queued_writer_pod_prompt, build_single_critic_prompt, single_critic_json_schema,
};
pub use workflow::{
    AudienceArtifactPaths, CriticPanelConfig, EvalRoleWorkflowInput, EvalRoleWorkflowOutput,
    GenRolesWorkflowInput, GenRolesWorkflowOutput, load_queued_gen_request,
    resolve_default_data_dir, run_eval_role_workflow, run_gen_roles_workflow,
    run_gen_roles_workflow_with_panel,
};
