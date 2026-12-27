use super::specs::{compute_feature_spec_hash, DENSE_FEATURE_SPECS};
use crate::error::{AudienceError, AudienceResult};
use serde::{Deserialize, Serialize};
use std::path::Path;

const PROBIT_05: f64 = -1.644_853_6;
const PROBIT_10: f64 = -1.281_551_6;
const PROBIT_50: f64 = 0.0;
const PROBIT_90: f64 = 1.281_551_6;
const PROBIT_95: f64 = 1.644_853_6;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedRidgeWeights {
    pub intercept: f64,
    pub means: Vec<f64>,
    pub sds: Vec<f64>,
    pub beta_std: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatGbdtEnsemble {
    pub learning_rate: f64,
    pub base_values: Vec<f64>,
    pub bag_tree_offsets: Vec<usize>,
    pub tree_roots: Vec<usize>,
    pub node_feature: Vec<i32>,
    pub node_right: Vec<usize>,
    pub node_val: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedResidualQuantileHead {
    pub irls_ridge: SerializedRidgeWeights,
    pub gbdt_ensemble: FlatGbdtEnsemble,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WithinGameReviewModel {
    pub total_ratings_demeaned: f64,
    pub total_substantive_comments: f64,
    pub ap_downtime_beta: f64,
    pub chaos_random_beta: f64,
    pub rule_clutter_beta: f64,
    pub flat_toothless_beta: f64,
    pub take_that_mean_beta: f64,
    pub visual_praise_beta: f64,
    pub agency_combo_beta: f64,
    pub good_chaos_fun_beta: f64,
    pub baseline_ap_rate: f64,
    pub baseline_chaos_rate: f64,
    pub baseline_clutter_rate: f64,
    pub baseline_flat_rate: f64,
    pub baseline_mean_take_that_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BggCqrModelV3 {
    pub version: u32,
    pub generated_at: String,
    pub feature_spec_hash: String,
    pub feature_names: Vec<String>,
    #[serde(default)]
    pub corpus_size: usize,
    #[serde(default)]
    pub transfer_catalog_size: usize,
    #[serde(default)]
    pub standalone_competitive_count: usize,
    #[serde(default)]
    pub cv_pearson_r: f64,
    #[serde(default)]
    pub cv_spearman_rho: f64,
    #[serde(default)]
    pub cv_r_squared: f64,
    #[serde(default)]
    pub cv_mae: f64,
    #[serde(default)]
    pub cv_rmse: f64,
    #[serde(default)]
    pub oof_coverage_80_pct: f64,
    #[serde(default)]
    pub oof_coverage_90_pct: f64,
    pub residual_gbdt_weight: f64,
    pub cqr_pad80_pts: f64,
    pub cqr_pad90_pts: f64,
    pub cqr_pad_lo10_pts: f64,
    pub cqr_pad_hi90_pts: f64,
    pub cqr_pad_lo05_pts: f64,
    pub cqr_pad_hi95_pts: f64,
    pub selected_tags: Vec<String>,
    pub voter_arrival_heads: Vec<SerializedRidgeWeights>,
    pub within_game_review_model: WithinGameReviewModel,
    pub full_mult_ridge: SerializedRidgeWeights,
    pub full_residual_gbdt: FlatGbdtEnsemble,
    pub residual_q05_head: SerializedResidualQuantileHead,
    pub residual_q10_head: SerializedResidualQuantileHead,
    pub residual_q50_head: SerializedResidualQuantileHead,
    pub residual_q90_head: SerializedResidualQuantileHead,
    pub residual_q95_head: SerializedResidualQuantileHead,
    pub full_stddev_ridge: SerializedRidgeWeights,
    pub full_churn_ridge: SerializedRidgeWeights,
    #[serde(skip)]
    pub(super) tag_cache: std::sync::OnceLock<super::CqrTagRidgeCache>,
}

impl BggCqrModelV3 {
    /// Canonical model fingerprint matching `computeCqrModelFingerprint`.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        format!(
            "{}@{}:{}:{}",
            self.feature_spec_hash, self.generated_at, self.cqr_pad_lo10_pts, self.cqr_pad_hi90_pts
        )
    }

    #[inline]
    pub(super) fn tag_cache(&self) -> &super::CqrTagRidgeCache {
        self.tag_cache
            .get_or_init(|| super::CqrTagRidgeCache::build(self))
    }
}

fn walk_gbdt_subtree(
    ens: &FlatGbdtEnsemble,
    label: &str,
    tree_idx: usize,
    root: usize,
    idx: usize,
    end_limit: usize,
    monotone: Option<&[i8]>,
) -> AudienceResult<(usize, f64, f64)> {
    if idx < root || idx >= end_limit {
        return Err(AudienceError::InvalidGbdtStructure {
            label: label.to_owned(),
            detail: format!("tree {tree_idx} escaped partition at node {idx}"),
        });
    }
    let f = ens.node_feature[idx];
    if f == -1 {
        let v = ens.node_val[idx];
        return Ok((idx + 1, v, v));
    }
    let r_ptr = ens.node_right[idx];
    if r_ptr <= idx + 1 || r_ptr >= end_limit {
        return Err(AudienceError::InvalidGbdtStructure {
            label: label.to_owned(),
            detail: format!(
                "tree {tree_idx} node {idx} right pointer {r_ptr} violates preorder partition"
            ),
        });
    }
    let (left_next, left_min, left_max) =
        walk_gbdt_subtree(ens, label, tree_idx, root, idx + 1, r_ptr, monotone)?;
    if left_next != r_ptr {
        return Err(AudienceError::InvalidGbdtStructure {
            label: label.to_owned(),
            detail: format!(
                "tree {tree_idx} left subtree ended at {left_next} != right pointer {r_ptr}"
            ),
        });
    }
    let (right_next, right_min, right_max) =
        walk_gbdt_subtree(ens, label, tree_idx, root, r_ptr, end_limit, monotone)?;
    if let Some(mc_slice) = monotone {
        let mc = mc_slice.get(f as usize).copied().unwrap_or(0);
        if mc == 1 && left_max > right_min + 1e-6 {
            return Err(AudienceError::MonotonicityViolation {
                feature: format!("{label}:tree{tree_idx}:feat{f}"),
                sign: 1,
                detail: format!("left_max ({left_max}) > right_min ({right_min})"),
            });
        }
        if mc == -1 && left_min < right_max - 1e-6 {
            return Err(AudienceError::MonotonicityViolation {
                feature: format!("{label}:tree{tree_idx}:feat{f}"),
                sign: -1,
                detail: format!("left_min ({left_min}) < right_max ({right_max})"),
            });
        }
    }
    Ok((right_next, left_min.min(right_min), left_max.max(right_max)))
}

pub fn validate_flat_gbdt_block(
    ens: &FlatGbdtEnsemble,
    max_feat: usize,
    label: &str,
    monotone_constraints: Option<&[i8]>,
) -> AudienceResult<()> {
    if !ens.learning_rate.is_finite() || ens.learning_rate < 0.0 {
        return Err(AudienceError::InvalidGbdtStructure {
            label: label.to_owned(),
            detail: format!("invalid learningRate {}", ens.learning_rate),
        });
    }
    let n_bags = ens.base_values.len();
    if n_bags < 1 {
        return Err(AudienceError::InvalidGbdtStructure {
            label: label.to_owned(),
            detail: "must have at least 1 bag".to_owned(),
        });
    }
    if ens.base_values.iter().any(|v| !v.is_finite()) {
        return Err(AudienceError::InvalidGbdtStructure {
            label: label.to_owned(),
            detail: "baseValues contains non-finite value".to_owned(),
        });
    }
    if ens.bag_tree_offsets.len() != n_bags + 1 {
        return Err(AudienceError::InvalidGbdtStructure {
            label: label.to_owned(),
            detail: "bagTreeOffsets length mismatch".to_owned(),
        });
    }
    let n_trees = ens.tree_roots.len();
    if ens.bag_tree_offsets[0] != 0 || ens.bag_tree_offsets[n_bags] != n_trees {
        return Err(AudienceError::InvalidGbdtStructure {
            label: label.to_owned(),
            detail: format!("bagTreeOffsets must span [0, {n_trees}]"),
        });
    }
    for (bag, win) in ens.bag_tree_offsets.windows(2).enumerate() {
        if win[0] > win[1] {
            return Err(AudienceError::InvalidGbdtStructure {
                label: label.to_owned(),
                detail: format!(
                    "bagTreeOffsets is non-monotonic at bag {bag}: {} > {}",
                    win[0], win[1]
                ),
            });
        }
    }
    let n_nodes = ens.node_feature.len();
    if n_nodes < 1 || ens.node_right.len() != n_nodes || ens.node_val.len() != n_nodes {
        return Err(AudienceError::InvalidGbdtStructure {
            label: label.to_owned(),
            detail: "parallel node arrays are empty or differ in length".to_owned(),
        });
    }
    for i in 0..n_nodes {
        let f = ens.node_feature[i];
        let val = ens.node_val[i];
        if !val.is_finite() {
            return Err(AudienceError::InvalidGbdtStructure {
                label: label.to_owned(),
                detail: format!("node {i} has non-finite value"),
            });
        }
        if f < -1 || (f >= 0 && (f as usize) >= max_feat) {
            return Err(AudienceError::InvalidGbdtStructure {
                label: label.to_owned(),
                detail: format!("node {i} has out-of-range featureIdx {f}"),
            });
        }
        if f >= 0 {
            let r = ens.node_right[i];
            if i + 1 >= n_nodes || r <= i + 1 || r >= n_nodes {
                return Err(AudienceError::InvalidGbdtStructure {
                    label: label.to_owned(),
                    detail: format!("node {i} has invalid right child {r}"),
                });
            }
        }
    }

    for t in 0..n_trees {
        let root = ens.tree_roots[t];
        let tree_limit = if t + 1 < n_trees {
            ens.tree_roots[t + 1]
        } else {
            n_nodes
        };
        if root >= n_nodes || tree_limit <= root || tree_limit > n_nodes {
            return Err(AudienceError::InvalidGbdtStructure {
                label: label.to_owned(),
                detail: format!("tree {t} has invalid root {root} or bound {tree_limit}"),
            });
        }
        let _ = walk_gbdt_subtree(ens, label, t, root, root, tree_limit, monotone_constraints)?;
    }
    Ok(())
}

pub fn parse_and_validate_cqr_model_v3(raw_json: &str) -> AudienceResult<BggCqrModelV3> {
    let model: BggCqrModelV3 = serde_json::from_str(raw_json)?;
    validate_cqr_model_v3(&model)?;
    let _ = model.tag_cache();
    Ok(model)
}

fn validate_ridge_block(
    ridge: &SerializedRidgeWeights,
    expected_dim: usize,
    field: &'static str,
) -> AudienceResult<()> {
    if !ridge.intercept.is_finite() {
        return Err(AudienceError::NonFiniteParameter {
            name: field,
            value: ridge.intercept,
        });
    }
    if ridge.beta_std.len() != expected_dim {
        return Err(AudienceError::DimensionMismatch {
            field,
            actual: ridge.beta_std.len(),
            expected: expected_dim,
        });
    }
    if ridge.means.len() != expected_dim {
        return Err(AudienceError::DimensionMismatch {
            field,
            actual: ridge.means.len(),
            expected: expected_dim,
        });
    }
    if ridge.sds.len() != expected_dim {
        return Err(AudienceError::DimensionMismatch {
            field,
            actual: ridge.sds.len(),
            expected: expected_dim,
        });
    }
    for (j, ((&mean, &sd), &beta)) in ridge
        .means
        .iter()
        .zip(ridge.sds.iter())
        .zip(ridge.beta_std.iter())
        .enumerate()
    {
        if !mean.is_finite() {
            return Err(AudienceError::NonFiniteParameter {
                name: field,
                value: mean,
            });
        }
        if !beta.is_finite() {
            return Err(AudienceError::NonFiniteParameter {
                name: field,
                value: beta,
            });
        }
        if !sd.is_finite() || sd <= 0.0 {
            return Err(AudienceError::InvalidInput(format!(
                "CQR v3 ridge `{field}` has invalid sd {sd} at column {j} (must be finite and > 0)"
            )));
        }
    }
    Ok(())
}

pub fn validate_cqr_model_v3(model: &BggCqrModelV3) -> AudienceResult<()> {
    if model.version != 3 {
        return Err(AudienceError::InvalidVersion(model.version));
    }
    let rev = &model.within_game_review_model;
    for (param_name, param_val) in [
        ("residualGbdtWeight", model.residual_gbdt_weight),
        ("cqrPad80Pts", model.cqr_pad80_pts),
        ("cqrPad90Pts", model.cqr_pad90_pts),
        ("cqrPadLo10Pts", model.cqr_pad_lo10_pts),
        ("cqrPadHi90Pts", model.cqr_pad_hi90_pts),
        ("cqrPadLo05Pts", model.cqr_pad_lo05_pts),
        ("cqrPadHi95Pts", model.cqr_pad_hi95_pts),
        ("totalRatingsDemeaned", rev.total_ratings_demeaned),
        ("totalSubstantiveComments", rev.total_substantive_comments),
        ("apDowntimeBeta", rev.ap_downtime_beta),
        ("chaosRandomBeta", rev.chaos_random_beta),
        ("ruleClutterBeta", rev.rule_clutter_beta),
        ("flatToothlessBeta", rev.flat_toothless_beta),
        ("takeThatMeanBeta", rev.take_that_mean_beta),
        ("visualPraiseBeta", rev.visual_praise_beta),
        ("agencyComboBeta", rev.agency_combo_beta),
        ("goodChaosFunBeta", rev.good_chaos_fun_beta),
        ("baselineApRate", rev.baseline_ap_rate),
        ("baselineChaosRate", rev.baseline_chaos_rate),
        ("baselineClutterRate", rev.baseline_clutter_rate),
        ("baselineFlatRate", rev.baseline_flat_rate),
        ("baselineMeanTakeThatRate", rev.baseline_mean_take_that_rate),
    ] {
        if !param_val.is_finite() {
            return Err(AudienceError::NonFiniteParameter {
                name: param_name,
                value: param_val,
            });
        }
    }
    let expected_hash = compute_feature_spec_hash(&model.selected_tags);
    if model.feature_spec_hash != expected_hash {
        return Err(AudienceError::FeatureSpecHashMismatch {
            actual: model.feature_spec_hash.clone(),
            expected: expected_hash,
        });
    }
    let expected_len = DENSE_FEATURE_SPECS.len() + model.selected_tags.len();
    if model.feature_names.len() != expected_len {
        return Err(AudienceError::DimensionMismatch {
            field: "featureNames",
            actual: model.feature_names.len(),
            expected: expected_len,
        });
    }
    {
        let mut seen_tags = std::collections::HashSet::with_capacity(model.selected_tags.len());
        for tag in &model.selected_tags {
            if !seen_tags.insert(tag.as_str()) {
                return Err(AudienceError::InvalidInput(format!(
                    "CQR v3 selectedTags contains duplicate tag `{tag}`"
                )));
            }
        }
    }
    let ridge = &model.full_mult_ridge;
    validate_ridge_block(ridge, expected_len, "fullMultRidge")?;
    for (j, &(name, sign)) in DENSE_FEATURE_SPECS.iter().enumerate() {
        if model.feature_names[j] != name {
            return Err(AudienceError::FeatureNameMismatch {
                index: j,
                actual: model.feature_names[j].clone(),
                expected: name,
            });
        }
        let beta = ridge.beta_std[j];
        if sign == -1 && beta > 1e-6 {
            return Err(AudienceError::MonotonicityViolation {
                feature: name.to_owned(),
                sign: -1,
                detail: format!("expected <= 0, got {beta}"),
            });
        }
        if sign == 1 && beta < -1e-6 {
            return Err(AudienceError::MonotonicityViolation {
                feature: name.to_owned(),
                sign: 1,
                detail: format!("expected >= 0, got {beta}"),
            });
        }
    }

    if model.voter_arrival_heads.len() != 6 {
        return Err(AudienceError::DimensionMismatch {
            field: "voterArrivalHeads",
            actual: model.voter_arrival_heads.len(),
            expected: 6,
        });
    }
    for head in &model.voter_arrival_heads {
        validate_ridge_block(head, DENSE_FEATURE_SPECS.len(), "voterArrivalHeads")?;
    }

    let tree_dim = 1 + DENSE_FEATURE_SPECS.len() + 6;
    validate_ridge_block(
        &model.residual_q05_head.irls_ridge,
        tree_dim,
        "residualQ05Head.irlsRidge",
    )?;
    validate_ridge_block(
        &model.residual_q10_head.irls_ridge,
        tree_dim,
        "residualQ10Head.irlsRidge",
    )?;
    validate_ridge_block(
        &model.residual_q50_head.irls_ridge,
        tree_dim,
        "residualQ50Head.irlsRidge",
    )?;
    validate_ridge_block(
        &model.residual_q90_head.irls_ridge,
        tree_dim,
        "residualQ90Head.irlsRidge",
    )?;
    validate_ridge_block(
        &model.residual_q95_head.irls_ridge,
        tree_dim,
        "residualQ95Head.irlsRidge",
    )?;
    validate_ridge_block(&model.full_stddev_ridge, tree_dim, "fullStddevRidge")?;
    validate_ridge_block(&model.full_churn_ridge, tree_dim, "fullChurnRidge")?;

    let mut main_monotone = Vec::with_capacity(tree_dim);
    main_monotone.push(1i8);
    for &(_, sign) in &DENSE_FEATURE_SPECS {
        main_monotone.push(sign);
    }
    main_monotone.extend_from_slice(&[0i8; 6]);
    validate_flat_gbdt_block(
        &model.full_residual_gbdt,
        1 + DENSE_FEATURE_SPECS.len(),
        "fullResidualGbdt",
        Some(&main_monotone),
    )?;
    for (ens, label) in [
        (
            &model.residual_q05_head.gbdt_ensemble,
            "residualQ05Head.gbdtEnsemble",
        ),
        (
            &model.residual_q10_head.gbdt_ensemble,
            "residualQ10Head.gbdtEnsemble",
        ),
        (
            &model.residual_q50_head.gbdt_ensemble,
            "residualQ50Head.gbdtEnsemble",
        ),
        (
            &model.residual_q90_head.gbdt_ensemble,
            "residualQ90Head.gbdtEnsemble",
        ),
        (
            &model.residual_q95_head.gbdt_ensemble,
            "residualQ95Head.gbdtEnsemble",
        ),
    ] {
        validate_flat_gbdt_block(ens, tree_dim, label, None)?;
    }
    Ok(())
}

pub fn load_cqr_model_v3(path: &Path) -> AudienceResult<BggCqrModelV3> {
    let raw = std::fs::read_to_string(path).map_err(|source| AudienceError::ModelIo {
        path: path.display().to_string(),
        source,
    })?;
    parse_and_validate_cqr_model_v3(&raw)
}

#[inline]
fn std_normal_cdf(z: f64) -> f64 {
    let sign = if z < 0.0 { -1.0 } else { 1.0 };
    let x = z.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let erf = 1.0
        - ((((1.061_405_429 * t - 1.453_152_027) * t + 1.421_413_741) * t - 0.284_496_736) * t
            + 0.254_829_592)
            * t
            * (-x * x).exp();
    f64::midpoint(1.0, sign * erf)
}

/// 5-knot piecewise-probit exceedance probability `P(Y >= threshold)`.
#[must_use]
pub fn exceedance_from_calibrated_quantiles(
    threshold: f64,
    q05: f64,
    q10: f64,
    q50: f64,
    q90: f64,
    q95: f64,
) -> f64 {
    let k05 = q05;
    let k10 = q10.max(k05 + 0.015);
    let k50 = q50.max(k10 + 0.03);
    let k90 = q90.max(k50 + 0.03);
    let k95 = q95.max(k90 + 0.015);

    let z = if threshold <= k05 {
        let tail_slope = (PROBIT_10 - PROBIT_05) / (k10 - k05).max(0.02);
        PROBIT_05 + (threshold - k05) * tail_slope.min(12.0)
    } else if threshold <= k10 {
        let frac = (threshold - k05) / (k10 - k05);
        PROBIT_05 + frac * (PROBIT_10 - PROBIT_05)
    } else if threshold <= k50 {
        let frac = (threshold - k10) / (k50 - k10);
        PROBIT_10 + frac * (PROBIT_50 - PROBIT_10)
    } else if threshold <= k90 {
        let frac = (threshold - k50) / (k90 - k50);
        PROBIT_50 + frac * (PROBIT_90 - PROBIT_50)
    } else if threshold <= k95 {
        let frac = (threshold - k90) / (k95 - k90);
        PROBIT_90 + frac * (PROBIT_95 - PROBIT_90)
    } else {
        let tail_slope = (PROBIT_95 - PROBIT_90) / (k95 - k90).max(0.02);
        PROBIT_95 + (threshold - k95) * tail_slope.min(12.0)
    };
    (1.0 - std_normal_cdf(z)).clamp(0.0, 1.0)
}

#[inline]
#[must_use]
pub fn predict_ridge_checked(model: &SerializedRidgeWeights, x: &[f64]) -> f64 {
    let mut out = model.intercept;
    for j in 0..model.beta_std.len() {
        let xj = x.get(j).copied().unwrap_or(model.means[j]);
        out += model.beta_std[j] * ((xj - model.means[j]) / model.sds[j]);
    }
    out
}

#[inline]
#[must_use]
pub fn predict_flat_gbdt_mean(ens: &FlatGbdtEnsemble, x: &[f64]) -> f64 {
    let n_bags = ens.base_values.len();
    if n_bags == 0 {
        return 0.0;
    }
    let lr = ens.learning_rate;
    let mut sum = 0.0;
    for b in 0..n_bags {
        let mut acc = ens.base_values[b];
        let t_start = ens.bag_tree_offsets[b];
        let t_end = ens.bag_tree_offsets[b + 1];
        for &root in &ens.tree_roots[t_start..t_end] {
            let mut idx = root;
            while ens.node_feature[idx] >= 0 {
                let f = ens.node_feature[idx] as usize;
                let xf = x.get(f).copied().unwrap_or(0.0);
                idx = if xf <= ens.node_val[idx] {
                    idx + 1
                } else {
                    ens.node_right[idx]
                };
            }
            acc += lr * ens.node_val[idx];
        }
        sum += acc;
    }
    sum / (n_bags as f64)
}

#[inline]
#[must_use]
pub fn predict_residual_quantile_head(head: &SerializedResidualQuantileHead, xt: &[f64]) -> f64 {
    0.55 * predict_ridge_checked(&head.irls_ridge, xt)
        + 0.45 * predict_flat_gbdt_mean(&head.gbdt_ensemble, xt)
}

#[must_use]
pub fn predict_voter_arrival_shares6(
    heads: &[SerializedRidgeWeights],
    dense76: &[f64],
) -> [f64; 6] {
    if heads.len() != 6 {
        return [0.1667, 0.1667, 0.1667, 0.1667, 0.1667, 0.1665];
    }
    let mut raw = [0.0f64; 6];
    let mut sum = 0.0;
    for (i, h) in heads.iter().enumerate() {
        let v = predict_ridge_checked(h, dense76).clamp(0.01, 0.85);
        raw[i] = v;
        sum += v;
    }
    let denom = sum.max(1e-9);
    for v in &mut raw {
        *v /= denom;
    }
    raw
}
