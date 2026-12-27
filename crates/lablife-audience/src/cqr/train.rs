//! Pure-Rust CQR v3 trainer: sign-constrained Ridge (projected coordinate descent),
//! monotone flat-preorder GBDT builder, and split-conformal quantile calibration.

use super::model::{FlatGbdtEnsemble, SerializedRidgeWeights, predict_flat_gbdt_mean};
use crate::error::{AudienceError, AudienceResult};
use lablife_core::rng::SplitMix64;

/// Fits a sign-constrained L2-regularized Ridge model using projected cyclic coordinate descent.
///
/// `signs[j]` enforces `beta_std[j] >= 0.0` (`+1`), `beta_std[j] <= 0.0` (`-1`), or unconstrained (`0`).
pub fn fit_sign_constrained_ridge(
    xs: &[Vec<f64>],
    ys: &[f64],
    weights: Option<&[f64]>,
    signs: &[i8],
    l2_lambda: f64,
    max_iters: usize,
) -> AudienceResult<SerializedRidgeWeights> {
    let n = xs.len();
    if n == 0 || n != ys.len() {
        return Err(AudienceError::InvalidInput(
            "fit_sign_constrained_ridge requires non-empty matching X and y".to_owned(),
        ));
    }
    let d = xs[0].len();
    if d == 0 || d != signs.len() {
        return Err(AudienceError::InvalidInput(format!(
            "feature dimension ({d}) must match signs length ({})",
            signs.len()
        )));
    }
    let mut w_norm = vec![1.0 / (n as f64); n];
    if let Some(ws) = weights {
        if ws.len() != n {
            return Err(AudienceError::InvalidInput(
                "weights length must match sample count".to_owned(),
            ));
        }
        let w_sum: f64 = ws.iter().map(|v| v.max(0.0)).sum();
        if w_sum <= 0.0 {
            return Err(AudienceError::InvalidInput(
                "weights sum must be positive".to_owned(),
            ));
        }
        for i in 0..n {
            w_norm[i] = ws[i].max(0.0) / w_sum;
        }
    }

    let mut means = vec![0.0; d];
    let mut sds = vec![1.0; d];
    for j in 0..d {
        let mean: f64 = (0..n).map(|i| w_norm[i] * xs[i][j]).sum();
        let var: f64 = (0..n).map(|i| w_norm[i] * (xs[i][j] - mean).powi(2)).sum();
        means[j] = mean;
        sds[j] = var.sqrt().max(1e-6);
    }

    let mut z = vec![vec![0.0; d]; n];
    for i in 0..n {
        for j in 0..d {
            z[i][j] = (xs[i][j] - means[j]) / sds[j];
        }
    }

    let y_mean: f64 = (0..n).map(|i| w_norm[i] * ys[i]).sum();
    let mut beta = vec![0.0; d];
    let mut resid: Vec<f64> = ys.iter().map(|&y| y - y_mean).collect();
    let col_norm2: Vec<f64> = (0..d)
        .map(|j| (0..n).map(|i| w_norm[i] * z[i][j] * z[i][j]).sum::<f64>())
        .collect();
    let reg = l2_lambda.max(1e-6) / (n as f64);

    for _ in 0..max_iters.max(1) {
        let mut max_delta = 0.0f64;
        for j in 0..d {
            let old = beta[j];
            let mut grad = 0.0;
            for i in 0..n {
                grad += w_norm[i] * z[i][j] * (resid[i] + old * z[i][j]);
            }
            let denom = col_norm2[j] + reg;
            let mut next = if denom > 1e-12 { grad / denom } else { 0.0 };
            if signs[j] > 0 {
                next = next.max(0.0);
            } else if signs[j] < 0 {
                next = next.min(0.0);
            }
            let delta = next - old;
            if delta.abs() > 1e-12 {
                beta[j] = next;
                for i in 0..n {
                    resid[i] -= delta * z[i][j];
                }
                max_delta = max_delta.max(delta.abs());
            }
        }
        if max_delta < 1e-8 {
            break;
        }
    }

    Ok(SerializedRidgeWeights {
        intercept: y_mean,
        means,
        sds,
        beta_std: beta,
    })
}

/// Configuration for fitting a monotone flat-preorder `FlatGbdtEnsemble`.
#[derive(Debug, Clone, Copy)]
pub struct GbdtTrainConfig {
    pub n_bags: usize,
    pub trees_per_bag: usize,
    pub learning_rate: f64,
    pub min_leaf_samples: usize,
    pub l2_leaf: f64,
    pub seed: u64,
}

impl Default for GbdtTrainConfig {
    fn default() -> Self {
        Self {
            n_bags: 3,
            trees_per_bag: 12,
            learning_rate: 0.08,
            min_leaf_samples: 4,
            l2_leaf: 2.0,
            seed: 0x5EED_C0DE_0003,
        }
    }
}

/// Fits a bagged ensemble of monotone-constrained depth-1 decision stumps serialized directly
/// into the flat-preorder `FlatGbdtEnsemble` format validated by `parse_and_validate_cqr_model_v3`.
pub fn fit_monotone_gbdt(
    xs: &[Vec<f64>],
    ys: &[f64],
    monotone_signs: &[i8],
    cfg: GbdtTrainConfig,
) -> AudienceResult<FlatGbdtEnsemble> {
    let n = xs.len();
    if n == 0 || n != ys.len() {
        return Err(AudienceError::InvalidInput(
            "fit_monotone_gbdt requires non-empty matching X and y".to_owned(),
        ));
    }
    let d = xs[0].len();
    if d == 0 || d != monotone_signs.len() {
        return Err(AudienceError::InvalidInput(
            "feature dimension must match monotone_signs length".to_owned(),
        ));
    }
    let n_bags = cfg.n_bags.max(1);
    let mut rng = SplitMix64::new(cfg.seed);

    let mut base_values = Vec::with_capacity(n_bags);
    let mut bag_tree_offsets = Vec::with_capacity(n_bags + 1);
    let mut tree_roots = Vec::new();
    let mut node_feature = Vec::new();
    let mut node_right = Vec::new();
    let mut node_val = Vec::new();
    bag_tree_offsets.push(0);

    for _bag in 0..n_bags {
        let mut bag_indices = Vec::with_capacity(n);
        for _ in 0..n {
            bag_indices.push((rng.next_u64() as usize) % n);
        }
        let base = bag_indices.iter().map(|&i| ys[i]).sum::<f64>() / (n as f64);
        base_values.push(base);
        let mut preds = vec![base; n];

        for _t in 0..cfg.trees_per_bag {
            let mut best_gain = 0.0f64;
            let mut best_split: Option<(usize, f64, f64, f64)> = None;
            let parent_g: f64 = bag_indices.iter().map(|&i| ys[i] - preds[i]).sum();
            let parent_score = (parent_g * parent_g) / (n as f64 + cfg.l2_leaf);

            for (feat, &sign) in monotone_signs.iter().enumerate() {
                let mut pairs: Vec<(f64, f64)> = bag_indices
                    .iter()
                    .map(|&i| (xs[i][feat], ys[i] - preds[i]))
                    .collect();
                pairs.sort_by(|a, b| a.0.total_cmp(&b.0));

                let mut left_g = 0.0;
                let mut left_n = 0usize;
                for k in 0..pairs.len().saturating_sub(1) {
                    left_g += pairs[k].1;
                    left_n += 1;
                    if (pairs[k + 1].0 - pairs[k].0).abs() <= 1e-12 {
                        continue;
                    }
                    let right_n = pairs.len() - left_n;
                    if left_n < cfg.min_leaf_samples || right_n < cfg.min_leaf_samples {
                        continue;
                    }
                    let right_g = parent_g - left_g;
                    let left_val = left_g / (left_n as f64 + cfg.l2_leaf);
                    let right_val = right_g / (right_n as f64 + cfg.l2_leaf);
                    if (sign > 0 && left_val > right_val) || (sign < 0 && left_val < right_val) {
                        continue;
                    }
                    let gain = (left_g * left_g) / (left_n as f64 + cfg.l2_leaf)
                        + (right_g * right_g) / (right_n as f64 + cfg.l2_leaf)
                        - parent_score;
                    if gain > best_gain {
                        best_gain = gain;
                        let thresh = f64::midpoint(pairs[k].0, pairs[k + 1].0);
                        best_split = Some((feat, thresh, left_val, right_val));
                    }
                }
            }

            let root = node_feature.len();
            tree_roots.push(root);
            if let Some((feat, thresh, left_val, right_val)) = best_split {
                node_feature.push(feat as i32);
                node_right.push(root + 2);
                node_val.push(thresh);

                node_feature.push(-1);
                node_right.push(0);
                node_val.push(left_val);

                node_feature.push(-1);
                node_right.push(0);
                node_val.push(right_val);

                for i in 0..n {
                    let delta = if xs[i][feat] <= thresh {
                        left_val
                    } else {
                        right_val
                    };
                    preds[i] += cfg.learning_rate * delta;
                }
            } else {
                node_feature.push(-1);
                node_right.push(0);
                node_val.push(0.0);
            }
        }
        bag_tree_offsets.push(tree_roots.len());
    }

    Ok(FlatGbdtEnsemble {
        learning_rate: cfg.learning_rate,
        base_values,
        bag_tree_offsets,
        tree_roots,
        node_feature,
        node_right,
        node_val,
    })
}

/// Computes finite-sample one-sided split-conformal quantile padding `(pad_lo, pad_hi)` at
/// miscoverage `alpha_side` (e.g. `0.10` for an 80% interval or `0.05` for a 90% interval).
#[must_use]
pub fn calibrate_conformal_pads(
    y_true: &[f64],
    q_lo_pred: &[f64],
    q_hi_pred: &[f64],
    alpha_side: f64,
) -> (f64, f64) {
    let n = y_true.len().min(q_lo_pred.len()).min(q_hi_pred.len());
    if n == 0 {
        return (0.0, 0.0);
    }
    let mut lo_scores: Vec<f64> = (0..n).map(|i| q_lo_pred[i] - y_true[i]).collect();
    let mut hi_scores: Vec<f64> = (0..n).map(|i| y_true[i] - q_hi_pred[i]).collect();
    lo_scores.sort_by(f64::total_cmp);
    hi_scores.sort_by(f64::total_cmp);

    let level = ((1.0 - alpha_side.clamp(0.001, 0.49)) * ((n + 1) as f64)).ceil() as usize;
    let idx = level.saturating_sub(1).min(n - 1);
    (lo_scores[idx], hi_scores[idx])
}

/// Evaluates RMSE of a fitted `FlatGbdtEnsemble` on a held-out set.
#[must_use]
pub fn evaluate_gbdt_rmse(ens: &FlatGbdtEnsemble, xs: &[Vec<f64>], ys: &[f64]) -> f64 {
    let n = xs.len().min(ys.len());
    if n == 0 {
        return 0.0;
    }
    let mse = (0..n)
        .map(|i| (predict_flat_gbdt_mean(ens, &xs[i]) - ys[i]).powi(2))
        .sum::<f64>()
        / (n as f64);
    mse.sqrt()
}
