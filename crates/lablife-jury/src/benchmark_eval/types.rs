//! Data transfer types for the committed Rust v4 LOCO benchmark report.

use crate::benchmark_eval_math::PairedBootstrapContrast;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const BENCHMARK_LAMBDA_GRID: [f64; 10] =
    [0.0, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 64.0, 256.0];
pub const DEFAULT_BOOTSTRAP_DRAWS: usize = 2000;
pub const DEFAULT_BOOTSTRAP_SEED: u64 = 42;

#[derive(Debug, Clone)]
pub struct BenchmarkReportInput {
    pub v4_raw_path: PathBuf,
    pub v3_raw_path: PathBuf,
    pub pool_path: PathBuf,
    pub ratings_path: PathBuf,
    pub out_path: PathBuf,
    pub bootstrap_draws: usize,
    pub bootstrap_seed: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StratumMetrics {
    pub n: usize,
    pub conc_pct: Option<f64>,
    pub spearman: f64,
    pub rmse: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryResidualRow {
    pub n: usize,
    pub mean_human: f64,
    pub mean_model: f64,
    pub resid: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkModelSummary {
    pub name: String,
    pub features: Vec<String>,
    pub prior_u: Vec<f64>,
    pub inner_cv_criterion: String,
    pub lambda_grid: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mean_fold_weights: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_fit_weights: Option<Vec<f64>>,
    pub median_fold_lambda: f64,
    pub loco_conc_pct: Option<f64>,
    pub loco_n_pairs: usize,
    pub loco_spearman: f64,
    pub loco_rmse: f64,
    pub mike_conc_pct: Option<f64>,
    pub alvaro_conc_pct: Option<f64>,
    pub within_stratum_conc_pct: Option<f64>,
    pub canon_true: StratumMetrics,
    pub canon_false: StratumMetrics,
    pub register_residuals: BTreeMap<String, CategoryResidualRow>,
}

pub(super) struct FittedModel {
    pub summary: BenchmarkModelSummary,
    pub oof_z: Vec<f64>,
    pub oof_y: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputFileProvenance {
    pub path: String,
    pub sha256: String,
    pub bytes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceTagAgreementRow {
    pub agree_pool_pct: Option<f64>,
    pub agree_v3_majority_pct: f64,
    pub agree_fable_pct: f64,
    pub mean_confidence: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsSummary {
    pub n: usize,
    pub mean_elapsed_ms: f64,
    pub median_elapsed_ms: f64,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub total_reasoning_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkReport {
    pub generated_at: String,
    pub evaluation_cohort: String,
    pub development_set_notice: String,
    pub n_items: usize,
    pub n_groups: usize,
    pub bootstrap_draws: usize,
    pub bootstrap_seed: u64,
    pub inner_cv_criterion: String,
    pub lambda_grid: Vec<f64>,
    pub inputs: BTreeMap<String, InputFileProvenance>,
    pub extra_critics: Vec<String>,
    pub mike_vs_alvaro_raw_conc_pct: Option<f64>,
    pub models: BTreeMap<String, BenchmarkModelSummary>,
    pub paired_contrasts: Vec<PairedBootstrapContrast>,
    pub score_correlations: BTreeMap<String, BTreeMap<String, f64>>,
    pub choice_tag_audit: BTreeMap<String, ChoiceTagAgreementRow>,
    pub usage_summary: BTreeMap<String, UsageStatsSummary>,
}
