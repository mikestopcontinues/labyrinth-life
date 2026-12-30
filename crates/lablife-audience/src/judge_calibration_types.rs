//! Game-agnostic schemas and input validation for Leave-One-Group-Out (LOCO)
//! multi-judge calibration and cross-fit PPI++ residual auditing.

use super::error::{AudienceError, AudienceResult};
use super::solo::{PpiEstimate, require_finite};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// Alignment applied strictly inside training folds to human ratings from different raters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RaterAlignMode {
    /// Subtracts each rater's additive leniency offset vs the training fold's global mean.
    #[default]
    MeanOffset,
    /// Maps each rater to the training fold's global mean & SD via z-standardization.
    ZScore,
    /// Uses raw unaligned human ratings.
    None,
}

/// Raw scores emitted by `K` judges for one item (e.g. one role candidate).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JudgeItemScore {
    pub item_id: String,
    /// Group identifier kept together inside Leave-One-Group-Out CV (e.g. `card_id`).
    pub group_id: String,
    pub scores: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Optional legacy/baseline model score for paired out-of-sample comparison.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_score: Option<f64>,
}

/// One human rater's score for an item identified by `item_id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanRaterLabel {
    pub item_id: String,
    pub rater_id: String,
    pub rating: f64,
}

/// Hyperparameters for [`super::judge_calibration::try_fit_loco_judge_calibration`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JudgeCalibrationConfig {
    /// Optional per-rater blend weights (e.g. `mike: 0.6, alvaro: 0.4`); defaults to equal weights.
    #[serde(default)]
    pub rater_weights: BTreeMap<String, f64>,
    #[serde(default)]
    pub align_mode: RaterAlignMode,
    /// Minimum raw weighted human consensus difference required to count a pair in concordance.
    pub min_pair_human_diff: f64,
    /// L2 shrinkage penalties toward the uniform simplex prior `1/K` (selected via inner group CV).
    pub lambda_grid: Vec<f64>,
    pub rating_scale_min: f64,
    pub rating_scale_max: f64,
    pub bootstrap_draws: usize,
    pub bootstrap_seed: u64,
}

impl Default for JudgeCalibrationConfig {
    fn default() -> Self {
        Self {
            rater_weights: BTreeMap::new(),
            align_mode: RaterAlignMode::MeanOffset,
            min_pair_human_diff: 0.25,
            lambda_grid: vec![0.05, 0.25, 1.0, 4.0, 16.0, 64.0],
            rating_scale_min: 1.0,
            rating_scale_max: 5.0,
            bootstrap_draws: 400,
            bootstrap_seed: 42,
        }
    }
}

/// Standardization mean and sample SD for one judge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JudgeNormStat {
    pub judge_name: String,
    pub mean: f64,
    pub sd: f64,
    pub n_items: usize,
}

/// Out-of-sample standalone ranking and rating metrics for a single judge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JudgeStandaloneMetrics {
    pub judge_name: String,
    pub pairwise_concordance_pct: Option<f64>,
    pub spearman_rho: Option<f64>,
    pub kendall_tau_b: Option<f64>,
    pub rmse_on_rating_scale: f64,
    pub n_pairs: usize,
}

/// Fixed-`lambda` Leave-One-Group-Out sensitivity row with fold-averaged weights.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LambdaSensitivityRow {
    pub lambda: f64,
    pub loco_pairwise_concordance_pct: Option<f64>,
    pub loco_spearman_rho: Option<f64>,
    pub loco_rmse: f64,
    /// Mean simplex weights across the exact LOCO folds that produced this row's metrics.
    pub mean_fold_weights: Vec<f64>,
}

/// Per-category cross-fit PPI++ residual diagnostics (`f_OOF` on labeled, mean `f_-g` on unlabeled).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryPpiResidual {
    pub category: String,
    pub n_labeled: usize,
    pub n_unlabeled: usize,
    pub mean_human: f64,
    pub mean_model: f64,
    pub residual_human_minus_model: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ppi_estimate: Option<PpiEstimate>,
}

/// Paired out-of-sample comparison using exact group-clustered bootstrap on the pairwise functional.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairedComparatorSummary {
    pub baseline_loco_concordance_pct: Option<f64>,
    pub refit_loco_concordance_pct: Option<f64>,
    pub delta_concordance_pct: f64,
    /// `None` when fewer than 2 paired groups or 2 valid bootstrap draws exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bootstrap_se_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bootstrap_ci95_pct: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bootstrap_p_two_sided: Option<f64>,
    pub n_paired_items: usize,
    pub n_paired_pairs: usize,
    pub refit_pair_wins: usize,
    pub baseline_pair_wins: usize,
}

/// Out-of-fold prediction record for one labeled item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OofItemPrediction {
    pub item_id: String,
    pub group_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Fold-invariant raw weighted human consensus target.
    pub human_consensus: f64,
    pub oof_blended_z: f64,
    pub oof_rating_pred: f64,
    /// Actual penalty `lambda` selected inside this item's outer training fold.
    pub fold_lambda: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_score: Option<f64>,
}

/// Complete leak-free LOCO judge-calibration and cross-fit PPI++ diagnostic report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JudgeCalibrationReport {
    pub n_total_items: usize,
    pub n_labeled_items: usize,
    pub n_groups: usize,
    pub judge_names: Vec<String>,
    pub pooled_norm_stats: Vec<JudgeNormStat>,
    pub full_fit_weights: Vec<f64>,
    pub full_fit_intercept: f64,
    pub full_fit_slope: f64,
    pub selected_lambda: f64,
    pub lambda_sensitivity: Vec<LambdaSensitivityRow>,
    pub loco_overall_concordance_pct: Option<f64>,
    pub loco_spearman_rho: Option<f64>,
    pub loco_kendall_tau_b: Option<f64>,
    pub loco_rmse: f64,
    pub loco_n_pairs: usize,
    pub loco_per_rater_concordance_pct: BTreeMap<String, f64>,
    pub per_judge_metrics: Vec<JudgeStandaloneMetrics>,
    pub category_ppi_residuals: Vec<CategoryPpiResidual>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_comparator: Option<PairedComparatorSummary>,
    pub oof_predictions: Vec<OofItemPrediction>,
    pub warnings: Vec<String>,
}

pub(super) fn validate_calibration_inputs(
    judge_names: &[String],
    items: &[JudgeItemScore],
    labels: &[HumanRaterLabel],
    cfg: &JudgeCalibrationConfig,
) -> AudienceResult<()> {
    if judge_names.is_empty() {
        return Err(AudienceError::InvalidInput(
            "judge calibration requires at least 1 judge".to_owned(),
        ));
    }
    let mut seen_judges = HashSet::with_capacity(judge_names.len());
    for name in judge_names {
        if name.is_empty() || !seen_judges.insert(name.as_str()) {
            return Err(AudienceError::InvalidInput(format!(
                "judge name `{name}` must be non-empty and unique"
            )));
        }
    }
    if items.is_empty() {
        return Err(AudienceError::InvalidInput(
            "judge calibration requires at least 1 scored item".to_owned(),
        ));
    }
    if labels.is_empty() {
        return Err(AudienceError::InvalidInput(
            "judge calibration requires at least 1 human label".to_owned(),
        ));
    }
    if cfg.lambda_grid.is_empty() {
        return Err(AudienceError::InvalidInput(
            "lambda_grid must contain at least 1 penalty value".to_owned(),
        ));
    }
    for &lam in &cfg.lambda_grid {
        require_finite("lambda_grid", lam)?;
        if lam < 0.0 {
            return Err(AudienceError::InvalidInput(format!(
                "lambda_grid entries must be >= 0, got {lam}"
            )));
        }
    }
    require_finite("minPairHumanDiff", cfg.min_pair_human_diff)?;
    if cfg.min_pair_human_diff < 0.0 {
        return Err(AudienceError::InvalidInput(
            "minPairHumanDiff must be >= 0".to_owned(),
        ));
    }
    require_finite("ratingScaleMin", cfg.rating_scale_min)?;
    require_finite("ratingScaleMax", cfg.rating_scale_max)?;
    if cfg.rating_scale_min >= cfg.rating_scale_max {
        return Err(AudienceError::InvalidInput(
            "ratingScaleMin must be strictly less than ratingScaleMax".to_owned(),
        ));
    }
    for (rater, &w) in &cfg.rater_weights {
        require_finite(rater, w)?;
        if w < 0.0 {
            return Err(AudienceError::InvalidInput(format!(
                "rater weight for `{rater}` must be >= 0, got {w}"
            )));
        }
    }

    let k = judge_names.len();
    let mut seen_items = HashSet::with_capacity(items.len());
    for item in items {
        if item.item_id.is_empty() || item.group_id.is_empty() {
            return Err(AudienceError::InvalidInput(
                "item_id and group_id must be non-empty".to_owned(),
            ));
        }
        if !seen_items.insert(item.item_id.as_str()) {
            return Err(AudienceError::InvalidInput(format!(
                "duplicate item_id `{}`",
                item.item_id
            )));
        }
        if item.scores.len() != k {
            return Err(AudienceError::DimensionMismatch {
                field: "item.scores",
                actual: item.scores.len(),
                expected: k,
            });
        }
        for &s in &item.scores {
            require_finite("item.scores", s)?;
        }
        if let Some(b) = item.baseline_score {
            require_finite("item.baselineScore", b)?;
        }
    }
    let mut seen_labels = HashSet::with_capacity(labels.len());
    for lbl in labels {
        if lbl.item_id.is_empty() || lbl.rater_id.is_empty() {
            return Err(AudienceError::InvalidInput(
                "human label item_id and rater_id must be non-empty".to_owned(),
            ));
        }
        if !seen_labels.insert((lbl.item_id.as_str(), lbl.rater_id.as_str())) {
            return Err(AudienceError::InvalidInput(format!(
                "duplicate human label for ({}, {})",
                lbl.item_id, lbl.rater_id
            )));
        }
        require_finite("label.rating", lbl.rating)?;
        if lbl.rating < cfg.rating_scale_min || lbl.rating > cfg.rating_scale_max {
            return Err(AudienceError::InvalidInput(format!(
                "human rating {} outside [{}, {}]",
                lbl.rating, cfg.rating_scale_min, cfg.rating_scale_max
            )));
        }
    }
    Ok(())
}
