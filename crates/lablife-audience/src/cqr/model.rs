use super::validate::validate_cqr_model_v3;
use crate::error::{AudienceError, AudienceResult};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Projection schema version folded into [`BggCqrModelV3::fingerprint`] so persisted CQR
/// caches invalidate cleanly whenever feature projection math changes.
pub const PROJECTION_VERSION: &str = "proj-v4-board-neutral";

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
    /// Canonical model fingerprint matching `computeCqrModelFingerprint`, stamped with
    /// [`PROJECTION_VERSION`] so persisted CQR outputs automatically re-score on projection changes.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        format!(
            "{}@{}:{}:{}:{}",
            self.feature_spec_hash,
            PROJECTION_VERSION,
            self.generated_at,
            self.cqr_pad_lo10_pts,
            self.cqr_pad_hi90_pts
        )
    }

    /// Returns the validated branded [`lablife_core::SpecHash`] for this model's feature schema.
    pub fn typed_feature_spec_hash(&self) -> AudienceResult<lablife_core::SpecHash> {
        lablife_core::SpecHash::new(self.feature_spec_hash.as_str()).map_err(|_| {
            AudienceError::FeatureSpecHashMismatch {
                actual: self.feature_spec_hash.clone(),
                expected: super::compute_feature_spec_hash(&self.selected_tags),
            }
        })
    }

    #[inline]
    pub(super) fn tag_cache(&self) -> &super::CqrTagRidgeCache {
        self.tag_cache
            .get_or_init(|| super::CqrTagRidgeCache::build(self))
    }
}

pub fn parse_and_validate_cqr_model_v3(raw_json: &str) -> AudienceResult<BggCqrModelV3> {
    let model: BggCqrModelV3 = serde_json::from_str(raw_json)?;
    validate_cqr_model_v3(&model)?;
    let _ = model.tag_cache();
    Ok(model)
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
