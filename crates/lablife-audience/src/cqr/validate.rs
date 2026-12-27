//! Structural, finiteness, monotonicity, and tree-depth validation for BGG CQR v3 models.

use super::model::{BggCqrModelV3, FlatGbdtEnsemble, SerializedRidgeWeights};
use super::specs::{DENSE_FEATURE_SPECS, compute_feature_spec_hash};
use crate::error::{AudienceError, AudienceResult};

const MAX_GBDT_DEPTH: usize = 64;

#[allow(clippy::too_many_arguments)]
fn walk_gbdt_subtree(
    ens: &FlatGbdtEnsemble,
    label: &str,
    tree_idx: usize,
    root: usize,
    idx: usize,
    end_limit: usize,
    depth: usize,
    monotone: Option<&[i8]>,
) -> AudienceResult<(usize, f64, f64)> {
    if depth > MAX_GBDT_DEPTH {
        return Err(AudienceError::InvalidGbdtStructure {
            label: label.to_owned(),
            detail: format!("tree {tree_idx} exceeded max depth {MAX_GBDT_DEPTH} at node {idx}"),
        });
    }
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
    let (left_next, left_min, left_max) = walk_gbdt_subtree(
        ens,
        label,
        tree_idx,
        root,
        idx + 1,
        r_ptr,
        depth + 1,
        monotone,
    )?;
    if left_next != r_ptr {
        return Err(AudienceError::InvalidGbdtStructure {
            label: label.to_owned(),
            detail: format!(
                "tree {tree_idx} left subtree ended at {left_next} != right pointer {r_ptr}"
            ),
        });
    }
    let (right_next, right_min, right_max) = walk_gbdt_subtree(
        ens,
        label,
        tree_idx,
        root,
        r_ptr,
        end_limit,
        depth + 1,
        monotone,
    )?;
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
    if n_trees == 0 {
        return Err(AudienceError::InvalidGbdtStructure {
            label: label.to_owned(),
            detail: "treeRoots must not be empty when node arrays are non-empty".to_owned(),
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
        let _ = walk_gbdt_subtree(
            ens,
            label,
            t,
            root,
            root,
            tree_limit,
            0,
            monotone_constraints,
        )?;
    }
    Ok(())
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
    for (ridge_head, field) in [
        (
            &model.residual_q05_head.irls_ridge,
            "residualQ05Head.irlsRidge",
        ),
        (
            &model.residual_q10_head.irls_ridge,
            "residualQ10Head.irlsRidge",
        ),
        (
            &model.residual_q50_head.irls_ridge,
            "residualQ50Head.irlsRidge",
        ),
        (
            &model.residual_q90_head.irls_ridge,
            "residualQ90Head.irlsRidge",
        ),
        (
            &model.residual_q95_head.irls_ridge,
            "residualQ95Head.irlsRidge",
        ),
        (&model.full_stddev_ridge, "fullStddevRidge"),
        (&model.full_churn_ridge, "fullChurnRidge"),
    ] {
        validate_ridge_block(ridge_head, tree_dim, field)?;
    }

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
