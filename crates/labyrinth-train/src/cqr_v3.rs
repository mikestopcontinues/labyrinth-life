//! Pure zero-I/O Rust implementation of the BGG CQR v3 runtime scorer,
//! bit-for-bit aligned with `@labyrinth-life/audience` (`packages/audience/src/{axes,features,model}.ts`)
//! and verified against all 20 cases in `data/audience/bgg-cqr-golden-parity.json`.

use crate::v7_lab::V7Axes;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::collections::HashSet;
use std::path::Path;

pub const MATURE_STANDALONE_YEAR: f64 = 2022.0;
pub const MATURE_STANDALONE_MIN_AGE: f64 = 12.0;
const PROBIT_05: f64 = -1.644_853_6;
const PROBIT_10: f64 = -1.281_551_6;
const PROBIT_50: f64 = 0.0;
const PROBIT_90: f64 = 1.281_551_6;
const PROBIT_95: f64 = 1.644_853_6;

const STANDALONE_GRAPH_AND_TIME_6: [f64; 6] = [0.0, 0.0, 0.0, 0.45, 0.12, 0.25];
const NEUTRAL_DEBUT_CREATOR_HALO_3: [f64; 3] = [0.0, 0.0, 0.0];

#[inline]
fn clamp(val: f64, lo: f64, hi: f64) -> f64 {
    val.clamp(lo, hi)
}

#[inline]
fn clamp01(val: f64) -> f64 {
    val.clamp(0.0, 1.0)
}

/// Matches JavaScript `Math.round` (round half toward +∞) so negative half-way ties
/// (e.g. `-0.0575 -> -0.057`) agree bit-for-bit with `@labyrinth-life/audience`.
#[inline]
fn js_round(val: f64) -> f64 {
    (val + 0.5).floor()
}

#[inline]
fn round3(val: f64) -> f64 {
    js_round(val * 1_000.0) / 1_000.0
}

#[inline]
fn round4(val: f64) -> f64 {
    js_round(val * 10_000.0) / 10_000.0
}

#[inline]
fn round2(val: f64) -> f64 {
    js_round(val * 100.0) / 100.0
}

/// Ordered 76 dense feature specs with monotonicity sign constraints (`-1`, `0`, `1`).
pub const DENSE_FEATURE_SPECS: [(&str, i8); 76] = [
    ("weight_centered", 0),
    ("play_time_centered", 0),
    ("log_play_time", 0),
    ("brisk_pacing", 1),
    ("big_group_flag", 0),
    ("community_2to4_approval", 1),
    ("community_5to6_approval", 1),
    ("scale_overclaim", -1),
    ("living_spatial_map", 1),
    ("multi_use_card_combo", 1),
    ("direct_conflict_teeth", 0),
    ("peaceful_cozy_signal", 0),
    ("agency_control", 1),
    ("curated_light_tactical_spark", 1),
    ("arbitrary_chaos_risk", -1),
    ("stall_ap_lockout_risk", -1),
    ("craft_visual_presence", 1),
    ("ergonomic_legibility", 1),
    ("character_satire_warmth", 1),
    ("sterile_nameless_abstract", -1),
    ("fomo_withheld_risk", -1),
    ("honest_expectation_framing", 1),
    ("core_loop_x_craft", 1),
    ("core_loop_x_warmth", 1),
    ("agency_x_low_chaos", 1),
    ("brisk_x_low_stall", 1),
    ("conflict_x_big_group_unfit", -1),
    ("conflict_x_peaceful_clash", -1),
    ("weight_centered_sq", 0),
    ("weight_hinge_above_215", 0),
    ("weight_hinge_below_155", -1),
    ("conflict_centered_sq", 0),
    ("combo_x_agency", 1),
    ("sterile_x_low_agency", -1),
    ("release_era_norm", 0),
    ("era_knot_2010", 0),
    ("era_knot_2017", 0),
    ("era_knot_2021", 0),
    ("era_2017_x_weight", 0),
    ("era_2017_x_conflict", 0),
    ("min_age_norm", 0),
    ("pre_2005_vintage", 0),
    ("is_sequel_or_collector", 0),
    ("is_pure_coop", 0),
    ("is_collectible_or_lcg", 0),
    ("is_licensed_major_ip", 0),
    ("is_meta_system_umbrella", 0),
    ("early_honeymoon_scarcity", 1),
    ("uncredited_entry_flag", -1),
    ("seat_supported_1p", 0),
    ("seat_supported_2p", 0),
    ("seat_supported_3p", 0),
    ("seat_supported_4p", 0),
    ("seat_supported_5p", 0),
    ("seat_supported_6p", 0),
    ("in_box_best_1p", 1),
    ("in_box_best_2p", 1),
    ("in_box_best_3p", 1),
    ("in_box_best_4p", 1),
    ("in_box_best_5p", 1),
    ("in_box_best_6p", 1),
    ("in_box_not_rec_excess_1p", -1),
    ("in_box_not_rec_excess_2p", -1),
    ("in_box_not_rec_excess_3p", -1),
    ("in_box_not_rec_excess_4p", -1),
    ("in_box_not_rec_excess_5p", -1),
    ("in_box_not_rec_excess_6p", -1),
    ("has_reimplementation_lineage", 0),
    ("log_integrations_count", 0),
    ("has_compilation_lineage", 0),
    ("max_over_min_time_ratio", 0),
    ("minutes_per_extra_player", 0),
    ("language_dependence_norm", 0),
    ("lofo_designer_halo", 1),
    ("lofo_publisher_halo", 1),
    ("lofo_artist_halo", 1),
];

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedRidgeWeights {
    pub intercept: f64,
    pub means: Vec<f64>,
    pub sds: Vec<f64>,
    pub beta_std: Vec<f64>,
}

#[derive(Debug, Clone, Deserialize)]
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

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedResidualQuantileHead {
    pub irls_ridge: SerializedRidgeWeights,
    pub gbdt_ensemble: FlatGbdtEnsemble,
}

#[derive(Debug, Clone, Deserialize)]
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

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BggCqrModelV3 {
    pub version: u32,
    pub generated_at: String,
    pub feature_spec_hash: String,
    pub feature_names: Vec<String>,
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
}

impl BggCqrModelV3 {
    /// Exact fingerprint matching `computeCqrModelFingerprint` in `apps/lllab/src/lib/server/cqrRuntimeScorer.ts`.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        format!(
            "{}@{}:{}:{}",
            self.feature_spec_hash, self.generated_at, self.cqr_pad_lo10_pts, self.cqr_pad_hi90_pts
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CqrTelemetryInput {
    pub skill: f64,
    pub pacing: f64,
    pub arc: f64,
    pub fairness: f64,
    pub turns: f64,
    pub p95: f64,
    pub sd_pct: f64,
    pub loss_pct: f64,
    pub ded: f64,
    pub vl: f64,
    pub avg_n: f64,
    pub scoring_rate: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
pub struct CqrAudienceSummaryInput {
    pub loss_aversion: f64,
    pub teach_min: Option<f64>,
    pub play_time_min: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
pub struct CqrUncertaintyOptions {
    pub is_surrogate: bool,
    pub avg_n: Option<f64>,
    pub surrogate_bgg_ci90: Option<[f64; 2]>,
    pub include_bridge_epistemic_sd: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct CqrEvaluationOutput {
    pub cqr_bgg: f64,
    pub cqr_median_bgg: f64,
    pub cqr_catalog_bgg: f64,
    pub cqr_ridge_bgg: f64,
    pub cqr_exec_delta: f64,
    pub cqr80: [f64; 2],
    pub cqr90: [f64; 2],
    pub prob_bgg750: f64,
    pub prob_bgg785: f64,
    pub prob_below650: f64,
    pub predicted_voter_stddev: f64,
    pub predicted_churn_rate: f64,
    pub bgg_norm_100: f64,
    /// Unrounded continuous mean BGG (`catalog_bgg + exec_delta`) for smooth central-difference gradients.
    pub raw_mean_bgg: f64,
    raw_median_bgg: f64,
    raw_exec_delta: f64,
    ep_lo80: f64,
    ep_hi80: f64,
    ep_lo90: f64,
    ep_hi90: f64,
}

impl CqrEvaluationOutput {
    /// Recomputes CQR 80%/90% intervals and exceedance probabilities with updated uncertainty
    /// options (e.g. post-Stage-5 `surrogate_bgg_ci90`) in O(1) without re-running GBDT ensembles.
    #[must_use]
    pub fn with_uncertainty(mut self, unc: CqrUncertaintyOptions) -> Self {
        let bridge_sd = if unc.include_bridge_epistemic_sd {
            0.048 + 0.07 * self.raw_exec_delta.abs()
        } else {
            0.0
        };
        let is_surr = unc.is_surrogate || unc.avg_n.is_some_and(|n| n == 0.0);
        let sim_bgg_sd = if is_surr {
            let from_ci = unc
                .surrogate_bgg_ci90
                .map_or(0.12, |ci| (0.5 * (ci[1] - ci[0])) / 1.644_853_6);
            from_ci.max(0.09)
        } else if let Some(avg_n) = unc.avg_n {
            0.09 / avg_n.max(4.0).sqrt()
        } else {
            0.0
        };
        let extra_var = bridge_sd * bridge_sd + sim_bgg_sd * sim_bgg_sd;
        let inflate_half = |half_width: f64, z_q: f64| -> f64 {
            if extra_var <= 0.0 {
                return half_width.max(0.06);
            }
            let base_sd = half_width.max(0.06) / z_q;
            z_q * (base_sd * base_sd + extra_var).sqrt()
        };
        let median_bgg = self.raw_median_bgg;
        let q10 = median_bgg - inflate_half(median_bgg - self.ep_lo80, 1.281_551_6);
        let q90 = median_bgg + inflate_half(self.ep_hi80 - median_bgg, 1.281_551_6);
        let q05 = (median_bgg - inflate_half(median_bgg - self.ep_lo90, 1.644_853_6)).min(q10 - 0.025);
        let q95 = (median_bgg + inflate_half(self.ep_hi90 - median_bgg, 1.644_853_6)).max(q90 + 0.025);
        self.cqr80 = [round3(q10), round3(q90)];
        self.cqr90 = [round3(q05), round3(q95)];
        self.prob_bgg750 = round4(exceedance_from_calibrated_quantiles(
            7.5, q05, q10, median_bgg, q90, q95,
        ));
        self.prob_bgg785 = round4(exceedance_from_calibrated_quantiles(
            7.85, q05, q10, median_bgg, q90, q95,
        ));
        self.prob_below650 = round4(
            1.0 - exceedance_from_calibrated_quantiles(6.5, q05, q10, median_bgg, q90, q95),
        );
        self
    }
}

#[derive(Debug, Clone)]
pub struct CqrIntermediateDebug {
    pub dense76: Vec<f64>,
    pub active_tags_sorted: Vec<String>,
    pub ridge_pred: f64,
    pub arrival6: [f64; 6],
    pub gbdt_residual_mean: f64,
}

#[derive(Debug, Clone, Copy)]
struct ExecutionDiagnostics {
    ap_turn_drag_incidence: f64,
    arbitrary_chaos_incidence: f64,
    rule_clutter_incidence: f64,
    flat_toothless_incidence: f64,
    mean_take_that_incidence: f64,
    tactical_combo_crispness_centered: f64,
    craft_loop_coupling_alpha: f64,
}

/// Exact double-lane 32-bit FNV-1a feature registry hash matching `computeFeatureSpecHash` in TS.
#[must_use]
pub fn compute_feature_spec_hash(selected_tags: &[String]) -> String {
    let mut h1: u32 = 0x811c_9dc5;
    let mut h2: u32 = 0x0100_0193;
    let feed = |i: usize, name: &str, sign: i8, h1: &mut u32, h2: &mut u32| {
        let token = format!("{i}:{name}:{sign};");
        for b in token.bytes() {
            let code = u32::from(b);
            *h1 ^= code;
            *h1 = h1.wrapping_mul(0x0100_0193);
            *h2 ^= code ^ (((i + 1) & 0xff) as u32);
            *h2 = h2.wrapping_mul(0x85eb_ca6b);
        }
    };
    for (i, &(name, sign)) in DENSE_FEATURE_SPECS.iter().enumerate() {
        feed(i, name, sign, &mut h1, &mut h2);
    }
    for (k, tag) in selected_tags.iter().enumerate() {
        let full = format!("tag:{tag}");
        feed(DENSE_FEATURE_SPECS.len() + k, &full, 0, &mut h1, &mut h2);
    }
    format!("{h1:08x}{h2:08x}")
}

fn walk_gbdt_subtree(
    ens: &FlatGbdtEnsemble,
    label: &str,
    tree_idx: usize,
    root: usize,
    idx: usize,
    end_limit: usize,
    monotone: Option<&[i8]>,
) -> Result<(usize, f64, f64)> {
    if idx < root || idx >= end_limit {
        bail!("CQR v3 {label} tree {tree_idx} escaped partition at node {idx}");
    }
    let f = ens.node_feature[idx];
    if f == -1 {
        let v = ens.node_val[idx];
        return Ok((idx + 1, v, v));
    }
    let r_ptr = ens.node_right[idx];
    if r_ptr <= idx + 1 || r_ptr >= end_limit {
        bail!(
            "CQR v3 {label} tree {tree_idx} node {idx} right pointer {r_ptr} violates preorder partition"
        );
    }
    let (left_next, left_min, left_max) =
        walk_gbdt_subtree(ens, label, tree_idx, root, idx + 1, r_ptr, monotone)?;
    if left_next != r_ptr {
        bail!(
            "CQR v3 {label} tree {tree_idx} left subtree ended at {left_next} != right pointer {r_ptr}"
        );
    }
    let (right_next, right_min, right_max) =
        walk_gbdt_subtree(ens, label, tree_idx, root, r_ptr, end_limit, monotone)?;
    if let Some(mc_slice) = monotone {
        let mc = mc_slice.get(f as usize).copied().unwrap_or(0);
        if mc == 1 && left_max > right_min + 1e-6 {
            bail!(
                "CQR v3 {label} tree {tree_idx} node {idx} violates +1 monotonicity on feature {f} ({left_max} > {right_min})"
            );
        }
        if mc == -1 && left_min < right_max - 1e-6 {
            bail!(
                "CQR v3 {label} tree {tree_idx} node {idx} violates -1 monotonicity on feature {f} ({left_min} < {right_max})"
            );
        }
    }
    Ok((right_next, left_min.min(right_min), left_max.max(right_max)))
}

fn validate_flat_gbdt_block(
    ens: &FlatGbdtEnsemble,
    max_feat: usize,
    label: &str,
    monotone_constraints: Option<&[i8]>,
) -> Result<()> {
    if !ens.learning_rate.is_finite() || ens.learning_rate < 0.0 {
        bail!("CQR v3 {label} has invalid learningRate");
    }
    let n_bags = ens.base_values.len();
    if n_bags < 1 {
        bail!("CQR v3 {label} must have at least 1 bag");
    }
    if ens.bag_tree_offsets.len() != n_bags + 1 {
        bail!("CQR v3 {label} bagTreeOffsets length mismatch");
    }
    let n_trees = ens.tree_roots.len();
    if ens.bag_tree_offsets[0] != 0 || ens.bag_tree_offsets[n_bags] != n_trees {
        bail!("CQR v3 {label} bagTreeOffsets must span [0, {n_trees}]");
    }
    let n_nodes = ens.node_feature.len();
    if n_nodes < 1 || ens.node_right.len() != n_nodes || ens.node_val.len() != n_nodes {
        bail!("CQR v3 {label} parallel node arrays are empty or differ in length");
    }
    for i in 0..n_nodes {
        let f = ens.node_feature[i];
        let val = ens.node_val[i];
        if !val.is_finite() {
            bail!("CQR v3 {label} node {i} has non-finite value");
        }
        if f < -1 || (f >= 0 && (f as usize) >= max_feat) {
            bail!("CQR v3 {label} node {i} has out-of-range featureIdx {f}");
        }
        if f >= 0 {
            let r = ens.node_right[i];
            if i + 1 >= n_nodes || r <= i + 1 || r >= n_nodes {
                bail!("CQR v3 {label} node {i} has invalid right child {r}");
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
            bail!("CQR v3 {label} tree {t} has invalid root {root} or bound {tree_limit}");
        }
        let _ = walk_gbdt_subtree(ens, label, t, root, root, tree_limit, monotone_constraints)?;
    }
    Ok(())
}

pub fn parse_and_validate_cqr_model_v3(raw_json: &str) -> Result<BggCqrModelV3> {
    let model: BggCqrModelV3 =
        serde_json::from_str(raw_json).context("parse BGG CQR v3 runtime model JSON")?;
    if model.version != 3 {
        bail!("expected CQR runtime model version 3, got {}", model.version);
    }
    for (pad_name, pad_val) in [
        ("cqrPadLo10Pts", model.cqr_pad_lo10_pts),
        ("cqrPadHi90Pts", model.cqr_pad_hi90_pts),
        ("cqrPadLo05Pts", model.cqr_pad_lo05_pts),
        ("cqrPadHi95Pts", model.cqr_pad_hi95_pts),
    ] {
        if !pad_val.is_finite() {
            bail!("CQR v3 {pad_name} must be finite");
        }
    }
    let expected_hash = compute_feature_spec_hash(&model.selected_tags);
    if model.feature_spec_hash != expected_hash {
        bail!(
            "CQR v3 featureSpecHash mismatch: model has {}, expected {expected_hash}",
            model.feature_spec_hash
        );
    }
    let expected_len = DENSE_FEATURE_SPECS.len() + model.selected_tags.len();
    if model.feature_names.len() != expected_len {
        bail!(
            "CQR v3 featureNames length ({}) != expected ({expected_len})",
            model.feature_names.len()
        );
    }
    let ridge = &model.full_mult_ridge;
    if ridge.beta_std.len() != expected_len
        || ridge.means.len() != expected_len
        || ridge.sds.len() != expected_len
    {
        bail!(
            "CQR v3 fullMultRidge dimension ({}) != expected ({expected_len})",
            ridge.beta_std.len()
        );
    }
    for (j, &(name, sign)) in DENSE_FEATURE_SPECS.iter().enumerate() {
        if model.feature_names[j] != name {
            bail!(
                "CQR v3 feature name mismatch at col {j}: got {}, expected {name}",
                model.feature_names[j]
            );
        }
        let beta = ridge.beta_std[j];
        if sign == -1 && beta > 1e-6 {
            bail!("CQR v3 monotonicity violation on {name}: expected <= 0, got {beta}");
        }
        if sign == 1 && beta < -1e-6 {
            bail!("CQR v3 monotonicity violation on {name}: expected >= 0, got {beta}");
        }
    }
    let tree_dim = 1 + DENSE_FEATURE_SPECS.len() + 6;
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
        (&model.residual_q05_head.gbdt_ensemble, "residualQ05Head.gbdtEnsemble"),
        (&model.residual_q10_head.gbdt_ensemble, "residualQ10Head.gbdtEnsemble"),
        (&model.residual_q50_head.gbdt_ensemble, "residualQ50Head.gbdtEnsemble"),
        (&model.residual_q90_head.gbdt_ensemble, "residualQ90Head.gbdtEnsemble"),
        (&model.residual_q95_head.gbdt_ensemble, "residualQ95Head.gbdtEnsemble"),
    ] {
        validate_flat_gbdt_block(ens, tree_dim, label, None)?;
    }
    Ok(model)
}

pub fn load_cqr_model_v3(path: &Path) -> Result<BggCqrModelV3> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("read CQR v3 model at {}", path.display()))?;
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

fn exceedance_from_calibrated_quantiles(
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
    clamp01(1.0 - std_normal_cdf(z))
}

#[inline]
fn predict_ridge_checked(model: &SerializedRidgeWeights, x: &[f64]) -> f64 {
    let mut out = model.intercept;
    for j in 0..model.beta_std.len() {
        let xj = x.get(j).copied().unwrap_or(model.means[j]);
        out += model.beta_std[j] * ((xj - model.means[j]) / model.sds[j]);
    }
    out
}

#[inline]
fn predict_flat_gbdt_mean(ens: &FlatGbdtEnsemble, x: &[f64]) -> f64 {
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
fn predict_residual_quantile_head(head: &SerializedResidualQuantileHead, xt: &[f64]) -> f64 {
    0.55 * predict_ridge_checked(&head.irls_ridge, xt)
        + 0.45 * predict_flat_gbdt_mean(&head.gbdt_ensemble, xt)
}

fn predict_voter_arrival_shares6(heads: &[SerializedRidgeWeights], dense76: &[f64]) -> [f64; 6] {
    if heads.len() != 6 {
        return [0.1667, 0.1667, 0.1667, 0.1667, 0.1667, 0.1665];
    }
    let mut raw = [0.0f64; 6];
    let mut sum = 0.0;
    for (i, h) in heads.iter().enumerate() {
        let v = clamp(predict_ridge_checked(h, dense76), 0.01, 0.85);
        raw[i] = v;
        sum += v;
    }
    let denom = sum.max(1e-9);
    for v in &mut raw {
        *v /= denom;
    }
    raw
}

fn resolve_hazard_channels(hazards: &str) -> Result<(u8, u8, u8)> {
    match hazards {
        "canonical" => Ok((1, 1, 0)),
        "all-three" => Ok((1, 1, 1)),
        "mismatch-only" => Ok((1, 0, 0)),
        "physical-only" => Ok((0, 1, 1)),
        "dead-end-only" => Ok((0, 1, 0)),
        "mismatch-void" => Ok((1, 0, 1)),
        "void-only" => Ok((0, 0, 1)),
        "zero-stakes" => Ok((0, 0, 0)),
        other => bail!("Invalid hazards axis value: \"{other}\""),
    }
}

fn resolve_effective_know_how<'a>(sanctuary_slot: &str, kh_override: &'a str) -> Result<&'a str> {
    match sanctuary_slot {
        "know-how" => Ok("sanctuary"),
        "none" => match kh_override {
            "" | "default" | "remove-only" => Ok("remove-only"),
            "remove-and-draw" => Ok("remove-and-draw"),
            other => bail!("Invalid know_how_override axis value: \"{other}\""),
        },
        "deviance" => match kh_override {
            "" | "default" | "remove-and-draw" => Ok("remove-and-draw"),
            "remove-only" => Ok("remove-only"),
            other => bail!("Invalid know_how_override axis value: \"{other}\""),
        },
        other => bail!("Invalid sanctuary_slot axis value: \"{other}\""),
    }
}

fn project_ruleset_internal(
    axes: &V7Axes,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
) -> Result<([f64; 76], HashSet<&'static str>, ExecutionDiagnostics)> {
    let (is_choice, base_sec_4p, turn_agency, turn_teach, turn_crisp) = match axes.turn_order.as_str() {
        "choice" => (true, 43.0, 0.02, 0.45, 0.06),
        "play-move-power" => (false, 37.0, 0.01, 0.1, 0.02),
        "play-then-move" => (false, 36.0, 0.005, 0.05, 0.0),
        "move-first" => (false, 35.0, 0.0, 0.0, -0.05),
        other => bail!("Invalid turn_order axis value: \"{other}\""),
    };

    let move_steps_str = if axes.move_steps.is_empty() {
        "5"
    } else {
        axes.move_steps.as_str()
    };
    let (steps_sec, steps_spatial, steps_chaos) = match move_steps_str {
        "5" => (0.0, 0.0, 0.0),
        "6" => (1.8, 0.008, 0.006),
        "7" => (3.6, 0.01, 0.016),
        other => bail!("Invalid move_steps axis value: \"{other}\""),
    };

    let power_use_str = if axes.power_use.is_empty() {
        "mandatory"
    } else {
        axes.power_use.as_str()
    };
    let (power_agency, power_teach, power_fizzle_relief) = match power_use_str {
        "mandatory" => (0.0, 0.0, 0.0),
        "optional" => (0.02, -0.15, 0.015),
        other => bail!("Invalid power_use axis value: \"{other}\""),
    };

    let fresh_hex_str = if axes.fresh_hex.is_empty() {
        "off"
    } else {
        axes.fresh_hex.as_str()
    };
    let (fresh_spatial, fresh_agency, fresh_teach, fresh_clutter) = match fresh_hex_str {
        "off" => (0.0, 0.0, 0.0, 0.0),
        "once-per-turn" => (0.018, 0.022, 0.1, 0.0),
        "exclude-turn-start" => (0.008, 0.006, 0.24, 0.028),
        other => bail!("Invalid fresh_hex axis value: \"{other}\""),
    };

    let goal_swap_str = if axes.goal_swap.is_empty() {
        "blind-top"
    } else {
        axes.goal_swap.as_str()
    };
    let (swap_agency, swap_chaos, swap_ap_tax, swap_legib_tax, swap_teach) =
        match axes.void_rule.as_str() {
            "auto-replace" => (0.0, 0.0, 0.0, 0.0, 0.0),
            "optional-swap" => match goal_swap_str {
                "blind-top" => (0.0, 0.0, 0.0, 0.0, 0.12),
                "draw2-pick1" => (0.032, -0.022, 0.0, 0.0, 0.22),
                "crossroads3" => (0.024, -0.016, 0.045, 0.042, 0.38),
                other => bail!("Invalid goal_swap axis value: \"{other}\""),
            },
            other => bail!("Invalid void_rule axis value: \"{other}\""),
        };

    let (cmd_sharpness, cmd_active_chaos, cmd_crowd_factor, cmd_teach) =
        match axes.command.as_str() {
            "canon5" => (0.28, 0.07, 1.28, 0.0),
            "canon3" => (0.25, 0.025, 1.12, 0.0),
            "pos5" => (0.15, 0.02, 1.05, 0.08),
            "pos3" => (0.13, 0.0, 0.96, 0.08),
            "target5" => (0.2, 0.015, 0.92, 0.06),
            "target3" => (0.18, 0.0, 0.85, 0.06),
            "target-pos5" => (0.12, 0.0, 0.85, 0.12),
            "target-pos3" => (0.11, 0.0, 0.82, 0.12),
            "hijack4" => (0.23, 0.022, 1.16, 0.18),
            "hijack3" => (0.21, 0.012, 1.06, 0.18),
            other => bail!("Invalid command axis value: \"{other}\""),
        };

    let (luck_filter, luck_chaos, luck_teach) = match axes.luck.as_str() {
        "replace-hand" => (0.0, 0.0, 0.0),
        "draw2-keep3" => (0.05, 0.0, 0.0),
        "draw3-keep3" => (0.052, 0.0, 0.0),
        "top-deck-power" => (0.02, 0.025, 0.1),
        other => bail!("Invalid luck axis value: \"{other}\""),
    };

    let deck_str = match axes.deck_exhaustion.as_str() {
        "" | "reshuffle" | "reshuffle-sd" => "reshuffle",
        other => other,
    };
    let (deck_chaos, deck_teach) = match deck_str {
        "reshuffle" => (0.0, 0.0),
        "no-reshuffle-sd" | "sudden-death-only" => (0.025, 0.14),
        "no-reshuffle-draw" => (0.018, 0.12),
        other => bail!("Invalid deck_exhaustion axis value: \"{other}\""),
    };

    let (infinite_playmat, board_spatial, board_table_bonus, board_teach) =
        match axes.board.as_str() {
            "open" => (false, 0.94, 0.0, 0.0),
            "pm18" => (true, 0.91, 0.03, 0.1),
            "pm9" => (true, 0.93, 0.03, 0.12),
            "pm0" => (true, 0.89, 0.025, 0.1),
            other => bail!("Invalid board axis value: \"{other}\""),
        };

    let (neg_mismatch, neg_dead_end, neg_void) = resolve_hazard_channels(&axes.hazards)?;
    let neg_channels = f64::from(neg_mismatch + neg_dead_end + neg_void);
    let deduction_mag_sum = neg_channels;
    let has_sanctuary = axes.sanctuary_slot != "none";
    let know_how_mode =
        resolve_effective_know_how(&axes.sanctuary_slot, &axes.know_how_override)?;

    let (hm_blind_void, hm_soft_wall, hm_legib_tax, hm_teach) = match axes.hazard_move.as_str() {
        "stop" => (0.0, 0.0, 0.0, 0.0),
        "ricochet" => (
            if neg_void > 0 || axes.void_rule != "auto-replace" {
                -0.018
            } else {
                -0.01
            },
            if neg_dead_end == 0 { -0.025 } else { 0.0 },
            0.008,
            0.14,
        ),
        "ricochet-walls-stop-void" => (
            0.0,
            if neg_dead_end == 0 { -0.025 } else { 0.0 },
            0.014,
            0.22,
        ),
        other => bail!("Invalid hazard_move axis value: \"{other}\""),
    };

    let sd_frac = clamp01(ai.sd_pct / 100.0);
    let mean_sd = 0.9 * sd_frac;
    let mean_dl = 0.1 * sd_frac;
    let mean_fizzle = clamp(
        0.1 - 0.075 * (clamp(ai.fairness, 0.0, 100.0) / 100.0) - power_fizzle_relief,
        0.012,
        0.14,
    );
    let empirical_skill = clamp(
        0.16 + 0.62 * (clamp(ai.skill, 0.0, 100.0) / 100.0),
        0.08,
        0.88,
    );
    let loss_frac = clamp01(ai.loss_pct / 100.0);
    let mean_hazards = (loss_frac * ai.turns.max(8.0)).max(0.4);
    let dead_turn_excess = match ai.scoring_rate {
        Some(sr) => clamp(0.55 - sr, 0.0, 0.35),
        None => clamp((90.0 - clamp(ai.pacing, 30.0, 100.0)) / 180.0, 0.0, 0.25),
    };

    let sec_per_turn_4p: f64 = base_sec_4p + steps_sec + if infinite_playmat { -2.0 } else { 0.0 };
    // Anchor playtime strictly to simulated `ai.turns` (never legacy rounded `audience.playTimeMin`,
    // which would algebraically cancel `sec_per_turn_4p` and invert `move_steps` turn-drag penalties).
    let est_turns_4p = clamp(ai.turns * 0.93, 10.0, 160.0);
    let play_time_minutes = js_round(clamp((est_turns_4p * sec_per_turn_4p) / 60.0, 10.0, 120.0));
    let brisk_pacing = round4(clamp01(
        1.0 - (play_time_minutes - 22.0).max(0.0) / 68.0 - 0.22 * dead_turn_excess,
    ));

    let mut best_share_by_seat = [0.0f64; 7];
    let mut not_rec_by_seat = [0.0f64; 7];
    let mut sum_24 = 0.0;
    let mut sum_56 = 0.0;
    let mut sweet_max = 2usize;
    for p_count in 2usize..=6usize {
        let turns_scale = match p_count {
            2 => 0.84,
            3 => 0.93,
            4 => 1.0,
            5 => 1.06,
            _ => 1.15,
        };
        let seat_turns = (est_turns_4p * turns_scale).max(8.0);
        let seat_sec_per_turn = sec_per_turn_4p * 0.72 + (p_count.saturating_sub(3) as f64) * 2.1;
        let seat_min = (seat_turns * seat_sec_per_turn * 1.18) / 60.0;
        let wait_sec = ((p_count - 1) as f64) * seat_sec_per_turn;
        let downtime_pen = clamp((wait_sec - 120.0) / 110.0, 0.0, 1.0);
        let duration_pen = clamp((seat_min - 45.0) / 40.0, 0.0, 1.0);
        let sd_pen = clamp(1.85 * sd_frac, 0.0, 1.0);
        let two_p_solitaire = if p_count == 2 {
            0.1 - 0.35 * fresh_spatial
        } else {
            0.0
        };
        let crowd_chaos = if p_count >= 5 {
            0.115 * ((p_count - 4) as f64) * cmd_crowd_factor
                + steps_chaos * ((p_count - 4) as f64)
        } else {
            0.0
        };
        let quality = clamp(
            0.78 + 0.22 * empirical_skill
                - 0.34 * downtime_pen
                - 0.24 * duration_pen
                - 0.48 * sd_pen
                - two_p_solitaire
                - crowd_chaos
                - 0.35 * swap_ap_tax,
            0.04,
            0.96,
        );
        let not_rec_pct = clamp((1.0 - quality) * 100.0 * 0.92, 2.0, 92.0);
        let remaining = 100.0 - not_rec_pct;
        let best_ratio = clamp(
            (quality - 0.42) * 1.35 * if p_count == 3 || p_count == 4 { 1.12 } else { 0.85 },
            0.05,
            0.76,
        );
        let best_pct = remaining * best_ratio;
        let rec_pct = (100.0 - not_rec_pct - best_pct).max(0.0);
        if best_pct + rec_pct >= 68.0 {
            sweet_max = sweet_max.max(p_count);
        }
        let seat_approval = clamp01((best_pct + 0.8 * rec_pct) / 100.0);
        if p_count <= 4 {
            sum_24 += seat_approval;
        } else {
            sum_56 += seat_approval;
        }
        best_share_by_seat[p_count] = best_pct / 100.0;
        not_rec_by_seat[p_count] = not_rec_pct / 100.0;
    }

    let approval_2to4 = round4(sum_24 / 3.0);
    let approval_5to6 = round4(sum_56 / 2.0);
    let scale_overclaim = round4(clamp01((6usize.saturating_sub(sweet_max) as f64) / 4.0));

    let mut seat_curve_18 = [0.0f64; 18];
    for n in 1usize..=6usize {
        let is_sup = usize::from((2..=6).contains(&n));
        seat_curve_18[n - 1] = is_sup as f64;
        if is_sup == 1 {
            seat_curve_18[6 + n - 1] = round4(clamp01(best_share_by_seat[n]));
            seat_curve_18[12 + n - 1] = round4((clamp01(not_rec_by_seat[n]) - 0.15).max(0.0));
        }
    }

    let excess_live_void_per_100t = (ai.vl - 0.58).max(0.0);
    let wall_dodge_term = 0.16 * clamp(ai.ded / 1.1, 0.0, 1.6);
    let live_void_exploit_term = 0.22 * clamp(excess_live_void_per_100t / 1.0, 0.0, 1.6);
    let scaled_exploit_penalty = clamp(wall_dodge_term + live_void_exploit_term, 0.0, 0.45);

    let scaled_flatness_penalty = if neg_dead_end == 0 && neg_mismatch == 0 && neg_void == 0 {
        0.36
    } else if neg_dead_end == 0 && neg_mismatch == 0 {
        0.25
    } else if neg_dead_end == 0 {
        0.12
    } else if neg_void == 0 && neg_mismatch == 0 {
        0.03
    } else {
        0.0
    };

    let derived_loss_penalty = clamp(
        0.45 * loss_frac + 0.65 * clamp(audience.loss_aversion, 0.0, 1.0),
        0.0,
        0.95,
    );

    // Derive teach time & unprinted exception load purely from all 16 normalized v10 axes
    // (never masked by legacy `audience.teachMin` edit-distance approximations).
    let computed_teach_min = (4.64
        + turn_teach
        + board_teach
        + hm_teach
        + if know_how_mode == "remove-and-draw" {
            0.28
        } else {
            0.0
        }
        + match axes.sanctuary_slot.as_str() {
            "know-how" => 0.18,
            "deviance" => 0.14,
            _ => 0.0,
        }
        + cmd_teach
        + luck_teach
        + power_teach
        + fresh_teach
        + swap_teach
        + deck_teach
        + 0.16 * (neg_channels - 2.0).max(0.0))
    .max(2.5);
    let teach_extra = (computed_teach_min - 4.64).max(0.0);

    let excess_live_void_ratio = clamp(excess_live_void_per_100t / 1.0, 0.0, 1.8);
    let unprinted_legib_tax = if know_how_mode == "remove-and-draw" {
        0.032
    } else {
        0.0
    } + hm_legib_tax
        + fresh_clutter
        + swap_legib_tax;
    let unprinted_hesit_tax = if know_how_mode == "remove-and-draw" {
        0.016
    } else {
        0.0
    } + if neg_channels >= 3.0 { 0.024 } else { 0.0 }
        + 0.6 * fresh_clutter;

    let weight = round4(clamp(
        1.5 + 0.025 * 16.0
            + if is_choice { 0.11 } else { 0.0 }
            + if has_sanctuary { 0.03 } else { 0.0 }
            + 0.025 * neg_channels.min(2.0)
            + if infinite_playmat { 0.02 } else { 0.0 }
            + 0.08 * teach_extra
            + 0.35 * unprinted_legib_tax,
        1.2,
        3.2,
    ));

    let living_spatial_map = round4(clamp(
        board_spatial + fresh_spatial + steps_spatial
            - 0.34 * scaled_exploit_penalty
            - 0.42 * scaled_flatness_penalty,
        0.35,
        0.96,
    ));

    let agency_control = round4(clamp(
        0.42 + 0.38 * empirical_skill
            + turn_agency
            + if has_sanctuary { 0.02 } else { 0.0 }
            + power_agency
            + fresh_agency
            + swap_agency
            + luck_filter
            + hm_blind_void
            + hm_soft_wall
            - 0.18 * dead_turn_excess
            - 0.35 * mean_sd
            - 0.25 * mean_fizzle
            - 0.16 * derived_loss_penalty
            - 0.36 * scaled_exploit_penalty
            - 0.38 * scaled_flatness_penalty,
        0.08,
        0.98,
    ));

    let stall_ap_lockout_risk = round4(clamp(
        0.04 + 0.55 * mean_dl
            + 0.38 * mean_sd
            + 0.28 * clamp((est_turns_4p + steps_sec * 0.8 - 36.0) / 28.0, 0.0, 1.0)
            + 0.32 * derived_loss_penalty
            + 0.05 * (deduction_mag_sum - 1.0).max(0.0) * clamp(mean_hazards / 6.0, 0.0, 1.0)
            + 0.07 * (5usize.saturating_sub(sweet_max) as f64)
            + 0.14 * excess_live_void_ratio
            + swap_ap_tax
            + unprinted_hesit_tax,
        0.02,
        0.95,
    ));

    let theft_sharpness = 0.2 + if axes.sanctuary_slot == "deviance" {
        0.0
    } else {
        0.08
    };
    let wall_trap_teeth_factor = if scaled_flatness_penalty >= 0.3 {
        0.56
    } else if scaled_flatness_penalty >= 0.2 {
        0.68
    } else if scaled_flatness_penalty >= 0.1 {
        0.86
    } else {
        1.0
    };
    let direct_conflict_teeth = round4(clamp(
        (0.24 + cmd_sharpness + theft_sharpness) * wall_trap_teeth_factor,
        0.08,
        0.95,
    ));
    let peaceful_cozy_signal = round4(clamp(0.08 + 1.55 * scaled_flatness_penalty, 0.08, 0.72));

    let arbitrary_chaos_risk = round4(clamp(
        0.08 + 0.32 * mean_sd
            + 0.22 * derived_loss_penalty
            + 0.32 * scaled_exploit_penalty
            + if has_sanctuary { 0.0 } else { 0.025 }
            + cmd_active_chaos
            + luck_chaos
            + deck_chaos
            + steps_chaos
            + swap_chaos
            - luck_filter,
        0.03,
        0.88,
    ));

    let core_loop_health = clamp01(
        0.45 * agency_control + 0.25 * brisk_pacing + 0.3 * living_spatial_map
            - 0.35 * stall_ap_lockout_risk
            - 0.28 * arbitrary_chaos_risk,
    );
    let craft_loop_coupling_alpha = 0.5;
    let coupling_multiplier =
        1.0 - craft_loop_coupling_alpha * (1.0 - clamp(0.35 + 0.72 * core_loop_health, 0.35, 1.05));
    let effective_craft = clamp((0.9 + board_table_bonus) * coupling_multiplier, 0.15, 0.98);
    let aligned_craft = round4(clamp(0.12 + 0.84 * effective_craft, 0.12, 0.92));
    let character_satire_warmth = round4(clamp(0.84 * (0.5 + 0.5 * coupling_multiplier), 0.15, 0.96));
    let multi_use_card_combo = round4(clamp(0.72 + 0.012 * 16.0, 0.4, 0.95));

    let curated_light_tactical_spark = round4(clamp01(
        brisk_pacing
            * (0.32 * multi_use_card_combo
                + 0.26 * agency_control
                + 0.22 * aligned_craft
                + 0.16 * character_satire_warmth),
    ));
    let ergonomic_legibility = round4(clamp(
        0.91 + board_table_bonus * 0.5 - unprinted_legib_tax,
        0.2,
        0.98,
    ));

    let rule_clutter_incidence = round4(clamp01(
        0.03 + 0.11 * teach_extra
            + 2.1 * unprinted_legib_tax
            + if neg_channels >= 3.0 { 0.14 } else { 0.0 },
    ));
    let flat_toothless_incidence = round4(clamp01(
        1.15 * scaled_flatness_penalty
            + if neg_dead_end == 0 && neg_void == 0 {
                0.12
            } else {
                0.0
            },
    ));
    let tactical_combo_crispness_centered = round4(clamp(
        empirical_skill - 0.58 + 1.1 * luck_filter + turn_crisp
            + if has_sanctuary { 0.04 } else { -0.04 }
            + 0.8 * swap_agency
            - 0.4 * mean_fizzle
            - 0.3 * mean_sd,
        -0.45,
        0.45,
    ));

    let core_loop_quality = clamp(
        0.36 * agency_control
            + 0.2 * brisk_pacing
            + 0.18 * multi_use_card_combo
            + 0.16 * living_spatial_map
            + 0.18 * curated_light_tactical_spark
            + 0.18 * approval_2to4
            - 0.38 * stall_ap_lockout_risk
            - 0.36 * arbitrary_chaos_risk,
        -0.4,
        1.2,
    );
    let w_centered = (weight - 1.95) / 0.55;
    let conflict_centered = direct_conflict_teeth - 0.35;
    let big_group_flag = 1.0; // maxPlayers = 6 >= 5
    let eff_yr = MATURE_STANDALONE_YEAR;
    let k2010 = ((eff_yr - 2010.0) / 10.0).max(0.0);
    let k2017 = ((eff_yr - 2017.0) / 8.0).max(0.0);
    let k2021 = ((eff_yr - 2021.0) / 4.0).max(0.0);
    let age_norm = clamp(MATURE_STANDALONE_MIN_AGE - 10.0, -5.0, 6.0) / 4.0;
    let release_era_norm = round4((MATURE_STANDALONE_YEAR - 2005.0) / 20.0);

    let mut dense76 = [0.0f64; 76];
    let base49 = [
        w_centered,
        (play_time_minutes - 36.0) / 18.0,
        (play_time_minutes.max(10.0) / 35.0).ln(),
        brisk_pacing,
        big_group_flag,
        approval_2to4,
        approval_5to6,
        scale_overclaim,
        living_spatial_map,
        multi_use_card_combo,
        direct_conflict_teeth,
        peaceful_cozy_signal,
        agency_control,
        curated_light_tactical_spark,
        arbitrary_chaos_risk,
        stall_ap_lockout_risk,
        aligned_craft,
        ergonomic_legibility,
        character_satire_warmth,
        0.0, // sterile_nameless_abstract
        0.0, // fomo_withheld_risk
        0.94, // honest_expectation_framing
        core_loop_quality.max(0.0) * aligned_craft,
        core_loop_quality.max(0.0) * character_satire_warmth,
        agency_control * (1.0 - arbitrary_chaos_risk),
        brisk_pacing * (1.0 - stall_ap_lockout_risk),
        direct_conflict_teeth * big_group_flag * (1.0 - approval_5to6),
        direct_conflict_teeth * peaceful_cozy_signal,
        w_centered * w_centered,
        (weight - 2.15).max(0.0),
        (1.55 - weight).max(0.0),
        conflict_centered * conflict_centered,
        multi_use_card_combo * agency_control,
        0.0, // sterile * (1 - agency)
        release_era_norm,
        k2010,
        k2017,
        k2021,
        k2017 * w_centered,
        k2017 * direct_conflict_teeth,
        age_norm,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
    ];
    dense76[0..49].copy_from_slice(&base49);
    dense76[49..67].copy_from_slice(&seat_curve_18);
    dense76[67..73].copy_from_slice(&STANDALONE_GRAPH_AND_TIME_6);
    dense76[73..76].copy_from_slice(&NEUTRAL_DEBUT_CREATOR_HALO_3);

    let mut active_tags: HashSet<&'static str> = HashSet::from([
        "m:Hexagon Grid",
        "m:Tile Placement",
        "m:Connections",
        "m:Map Addition",
        "m:Map Deformation",
        "m:Multi-Use Cards",
        "m:Hand Management",
        "m:Variable Player Powers",
        "m:Chaining",
        "m:Take That",
        "m:Race",
        "m:Grid Movement",
        "c:Abstract Strategy",
        "c:Card Game",
        "c:Maze",
        "c:Humor",
        "f:Components: Hexagonal Tiles",
        "f:Components: Multi-Use Cards",
    ]);
    if axes.board == "open" {
        active_tags.insert("m:Modular Board");
    }
    if know_how_mode != "sanctuary" {
        active_tags.insert("m:Map Reduction");
    }

    let exec = ExecutionDiagnostics {
        ap_turn_drag_incidence: stall_ap_lockout_risk,
        arbitrary_chaos_incidence: round4(clamp01(
            arbitrary_chaos_risk
                + 0.12 * excess_live_void_ratio
                + if hm_blind_void < 0.0 { 0.035 } else { 0.0 },
        )),
        rule_clutter_incidence,
        flat_toothless_incidence,
        mean_take_that_incidence: round4(clamp01(
            direct_conflict_teeth * if has_sanctuary { 0.42 } else { 0.78 },
        )),
        tactical_combo_crispness_centered,
        craft_loop_coupling_alpha,
    };

    Ok((dense76, active_tags, exec))
}

fn compute_within_game_exec_delta(exec: &ExecutionDiagnostics, rm: &WithinGameReviewModel) -> f64 {
    let d_ap = clamp(exec.ap_turn_drag_incidence, 0.0, 1.0) - clamp(rm.baseline_ap_rate, 0.02, 0.25);
    let d_chaos =
        clamp(exec.arbitrary_chaos_incidence, 0.0, 1.0) - clamp(rm.baseline_chaos_rate, 0.02, 0.28);
    let d_clutter =
        clamp(exec.rule_clutter_incidence, 0.0, 1.0) - clamp(rm.baseline_clutter_rate, 0.02, 0.25);
    let d_flat =
        clamp(exec.flat_toothless_incidence, 0.0, 1.0) - clamp(rm.baseline_flat_rate, 0.01, 0.2);
    let d_mean = (clamp(exec.mean_take_that_incidence, 0.0, 1.0)
        - clamp(rm.baseline_mean_take_that_rate, 0.05, 0.35))
    .max(0.0);
    let crisp = clamp(exec.tactical_combo_crispness_centered, -0.5, 0.5);
    let alpha = clamp01(exec.craft_loop_coupling_alpha);

    let direct = rm.ap_downtime_beta * d_ap
        + rm.chaos_random_beta * d_chaos
        + rm.rule_clutter_beta * d_clutter
        + rm.flat_toothless_beta * d_flat
        + rm.take_that_mean_beta * d_mean
        + (rm.agency_combo_beta + 0.25 * rm.good_chaos_fun_beta) * crisp;

    let excess_defect_load = clamp01(
        0.32 * d_chaos.max(0.0)
            + 0.28 * d_ap.max(0.0)
            + 0.22 * d_flat.max(0.0)
            + 0.18 * d_clutter.max(0.0),
    );
    let craft_cancel = -alpha * (1.25 * rm.visual_praise_beta.max(0.0)) * excess_defect_load;
    let compound_collapse = -0.55 * (excess_defect_load - 0.24).max(0.0).powf(1.35);
    round4(direct + craft_cancel + compound_collapse)
}

pub fn evaluate_cqr_ruleset_with_debug(
    model: &BggCqrModelV3,
    axes: &V7Axes,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
    unc: Option<CqrUncertaintyOptions>,
) -> Result<(CqrEvaluationOutput, CqrIntermediateDebug)> {
    let (dense76, active_tags, exec) = project_ruleset_internal(axes, ai, audience)?;
    let mut xm = Vec::with_capacity(76 + model.selected_tags.len());
    xm.extend_from_slice(&dense76);
    for t in &model.selected_tags {
        xm.push(if active_tags.contains(t.as_str()) {
            1.0
        } else {
            0.0
        });
    }

    let spline_pred = predict_ridge_checked(&model.full_mult_ridge, &xm);
    let arrival6 = predict_voter_arrival_shares6(&model.voter_arrival_heads, &dense76);
    let mut xt = [0.0f64; 83];
    xt[0] = spline_pred;
    xt[1..77].copy_from_slice(&dense76);
    xt[77..83].copy_from_slice(&arrival6);

    let gbdt_resid_mean = predict_flat_gbdt_mean(&model.full_residual_gbdt, &xt);
    let catalog_bgg = spline_pred + model.residual_gbdt_weight * gbdt_resid_mean;

    let r50 = clamp(
        predict_residual_quantile_head(&model.residual_q50_head, &xt),
        -0.35,
        0.35,
    );
    let q50_base = catalog_bgg + r50;
    let r10 = predict_residual_quantile_head(&model.residual_q10_head, &xt).min(r50 - 0.08);
    let r90 = predict_residual_quantile_head(&model.residual_q90_head, &xt).max(r50 + 0.08);
    let r05 = predict_residual_quantile_head(&model.residual_q05_head, &xt).min(r10 - 0.04);
    let r95 = predict_residual_quantile_head(&model.residual_q95_head, &xt).max(r90 + 0.04);

    let exec_delta = compute_within_game_exec_delta(&exec, &model.within_game_review_model);
    let mean_bgg = catalog_bgg + exec_delta;
    let median_bgg = q50_base + exec_delta;

    // Per-tail one-sided signed conformal calibration (`P(Y < ep_lo80) ~= 0.10`, `P(Y > ep_hi80) ~= 0.10`)
    let ep_lo80 = catalog_bgg + r10 - model.cqr_pad_lo10_pts + exec_delta;
    let ep_hi80 = catalog_bgg + r90 + model.cqr_pad_hi90_pts + exec_delta;
    let ep_lo90 = catalog_bgg + r05 - model.cqr_pad_lo05_pts + exec_delta;
    let ep_hi90 = catalog_bgg + r95 + model.cqr_pad_hi95_pts + exec_delta;

    let mut extra_var = 0.0;
    if let Some(u) = unc {
        let bridge_sd = if u.include_bridge_epistemic_sd {
            0.048 + 0.07 * exec_delta.abs()
        } else {
            0.0
        };
        let is_surr = u.is_surrogate || u.avg_n.is_some_and(|n| n == 0.0);
        let sim_bgg_sd = if is_surr {
            let from_ci = u
                .surrogate_bgg_ci90
                .map_or(0.12, |ci| (0.5 * (ci[1] - ci[0])) / 1.644_853_6);
            from_ci.max(0.09)
        } else if let Some(avg_n) = u.avg_n {
            0.09 / avg_n.max(4.0).sqrt()
        } else {
            0.0
        };
        extra_var = bridge_sd * bridge_sd + sim_bgg_sd * sim_bgg_sd;
    }

    let inflate_half = |half_width: f64, z_q: f64| -> f64 {
        if extra_var <= 0.0 {
            return half_width.max(0.06);
        }
        let base_sd = half_width.max(0.06) / z_q;
        z_q * (base_sd * base_sd + extra_var).sqrt()
    };

    let q10 = median_bgg - inflate_half(median_bgg - ep_lo80, 1.281_551_6);
    let q90 = median_bgg + inflate_half(ep_hi80 - median_bgg, 1.281_551_6);
    let q05 = (median_bgg - inflate_half(median_bgg - ep_lo90, 1.644_853_6)).min(q10 - 0.025);
    let q95 = (median_bgg + inflate_half(ep_hi90 - median_bgg, 1.644_853_6)).max(q90 + 0.025);

    let prob_bgg750 = exceedance_from_calibrated_quantiles(7.5, q05, q10, median_bgg, q90, q95);
    let prob_bgg785 = exceedance_from_calibrated_quantiles(7.85, q05, q10, median_bgg, q90, q95);
    let prob_below650 =
        1.0 - exceedance_from_calibrated_quantiles(6.5, q05, q10, median_bgg, q90, q95);

    let base_voter_sd = predict_ridge_checked(&model.full_stddev_ridge, &xt);
    let base_churn = predict_ridge_checked(&model.full_churn_ridge, &xt);
    let voter_sd = clamp(
        base_voter_sd + 0.18 * (exec.arbitrary_chaos_incidence - 0.15).max(0.0),
        0.95,
        2.2,
    );
    let churn = clamp(
        base_churn + if exec_delta < 0.0 { -0.018 * exec_delta } else { 0.0 },
        0.002,
        0.16,
    );
    let bgg_norm_100 = round2(clamp((mean_bgg - 3.0) * 20.0, 0.0, 100.0));

    let mut active_tags_sorted: Vec<String> =
        active_tags.into_iter().map(str::to_owned).collect();
    active_tags_sorted.sort();

    let out = CqrEvaluationOutput {
        cqr_bgg: round3(mean_bgg),
        cqr_median_bgg: round3(median_bgg),
        cqr_catalog_bgg: round3(catalog_bgg),
        cqr_ridge_bgg: round3(spline_pred),
        cqr_exec_delta: round3(exec_delta),
        cqr80: [round3(q10), round3(q90)],
        cqr90: [round3(q05), round3(q95)],
        prob_bgg750: round4(prob_bgg750),
        prob_bgg785: round4(prob_bgg785),
        prob_below650: round4(prob_below650),
        predicted_voter_stddev: round4(voter_sd),
        predicted_churn_rate: round4(churn),
        bgg_norm_100,
        raw_mean_bgg: mean_bgg,
        raw_median_bgg: median_bgg,
        raw_exec_delta: exec_delta,
        ep_lo80,
        ep_hi80,
        ep_lo90,
        ep_hi90,
    };
    let dbg = CqrIntermediateDebug {
        dense76: dense76.to_vec(),
        active_tags_sorted,
        ridge_pred: spline_pred,
        arrival6,
        gbdt_residual_mean: gbdt_resid_mean,
    };
    Ok((out, dbg))
}

pub fn evaluate_cqr_ruleset(
    model: &BggCqrModelV3,
    axes: &V7Axes,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
    unc: Option<CqrUncertaintyOptions>,
) -> Result<CqrEvaluationOutput> {
    Ok(evaluate_cqr_ruleset_with_debug(model, axes, ai, audience, unc)?.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenFixture {
        version: u32,
        feature_spec_hash: String,
        cases: Vec<GoldenCase>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenCase {
        case_id: String,
        axes: GoldenAxes,
        ai: GoldenAi,
        audience: GoldenAud,
        avg_n: f64,
        is_surrogate: bool,
        intermediate: GoldenIntermediate,
        expected: GoldenExpected,
    }

    #[derive(Deserialize)]
    struct GoldenAxes {
        board: String,
        turn_order: String,
        hazards: String,
        void_rule: String,
        hazard_move: String,
        luck: String,
        sanctuary_slot: String,
        #[serde(default)]
        sanctuary_mode: String,
        command: String,
        #[serde(default)]
        rules_weight: u8,
        #[serde(default)]
        know_how_override: String,
        #[serde(default)]
        deck_exhaustion: String,
        #[serde(default)]
        target_offset: i16,
        #[serde(default)]
        move_steps: String,
        #[serde(default)]
        power_use: String,
        #[serde(default)]
        fresh_hex: String,
        #[serde(default)]
        goal_swap: String,
    }

    impl GoldenAxes {
        fn to_v7(&self) -> V7Axes {
            V7Axes {
                board: self.board.clone(),
                turn_order: self.turn_order.clone(),
                hazards: self.hazards.clone(),
                void_rule: self.void_rule.clone(),
                hazard_move: self.hazard_move.clone(),
                luck: self.luck.clone(),
                sanctuary_slot: self.sanctuary_slot.clone(),
                sanctuary_mode: self.sanctuary_mode.clone(),
                command: self.command.clone(),
                rules_weight: self.rules_weight,
                know_how_override: self.know_how_override.clone(),
                deck_exhaustion: self.deck_exhaustion.clone(),
                target_offset: self.target_offset,
                move_steps: self.move_steps.clone(),
                power_use: self.power_use.clone(),
                fresh_hex: self.fresh_hex.clone(),
                goal_swap: self.goal_swap.clone(),
            }
        }
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenAi {
        skill: f64,
        pacing: f64,
        arc: f64,
        fairness: f64,
        turns: f64,
        p95: f64,
        sd_pct: f64,
        loss_pct: f64,
        ded: f64,
        vl: f64,
        avg_n: f64,
        #[serde(default)]
        scoring_rate: Option<f64>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenAud {
        loss_aversion: f64,
        #[serde(default)]
        teach_min: Option<f64>,
        #[serde(default)]
        play_time_min: Option<f64>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenIntermediate {
        dense76: Vec<f64>,
        active_tags_sorted: Vec<String>,
        ridge_pred: f64,
        arrival6: Vec<f64>,
        gbdt_residual_mean: f64,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenExpected {
        cqr_bgg: f64,
        cqr_median_bgg: f64,
        cqr_catalog_bgg: f64,
        cqr_exec_delta: f64,
        cqr80: [f64; 2],
        cqr90: [f64; 2],
        prob_bgg750: f64,
        prob_bgg785: f64,
        bgg_norm100: f64,
    }

    #[test]
    fn cqr_v3_matches_20_case_golden_parity_fixture() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("repo root")
            .to_path_buf();
        let model_path = repo_root.join("data/audience/bgg-cqr-runtime-model.json");
        let fixture_path = repo_root.join("data/audience/bgg-cqr-golden-parity.json");

        let model = load_cqr_model_v3(&model_path).expect("load CQR v3 model");
        let raw_fix = std::fs::read_to_string(&fixture_path).expect("read golden parity fixture");
        let fixture: GoldenFixture = serde_json::from_str(&raw_fix).expect("parse golden fixture");
        assert_eq!(fixture.version, 3);
        assert_eq!(fixture.feature_spec_hash, model.feature_spec_hash);
        assert_eq!(fixture.cases.len(), 20);

        for c in &fixture.cases {
            let ai_in = CqrTelemetryInput {
                skill: c.ai.skill,
                pacing: c.ai.pacing,
                arc: c.ai.arc,
                fairness: c.ai.fairness,
                turns: c.ai.turns,
                p95: c.ai.p95,
                sd_pct: c.ai.sd_pct,
                loss_pct: c.ai.loss_pct,
                ded: c.ai.ded,
                vl: c.ai.vl,
                avg_n: c.ai.avg_n,
                scoring_rate: c.ai.scoring_rate,
            };
            let aud_in = CqrAudienceSummaryInput {
                loss_aversion: c.audience.loss_aversion,
                teach_min: c.audience.teach_min,
                play_time_min: c.audience.play_time_min,
            };
            let v7_axes = c.axes.to_v7();
            let (out, dbg) = evaluate_cqr_ruleset_with_debug(
                &model,
                &v7_axes,
                &ai_in,
                &aud_in,
                Some(CqrUncertaintyOptions {
                    is_surrogate: c.is_surrogate,
                    avg_n: Some(c.avg_n),
                    surrogate_bgg_ci90: None,
                    include_bridge_epistemic_sd: true,
                }),
            )
            .unwrap_or_else(|e| panic!("case {} failed: {e}", c.case_id));

            assert_eq!(
                dbg.active_tags_sorted, c.intermediate.active_tags_sorted,
                "active_tags mismatch on {}",
                c.case_id
            );
            for (j, (&got, &want)) in dbg
                .dense76
                .iter()
                .zip(c.intermediate.dense76.iter())
                .enumerate()
            {
                assert!(
                    (got - want).abs() < 1e-5,
                    "case {} dense76[{j}] ({}): got {got} want {want}",
                    c.case_id,
                    DENSE_FEATURE_SPECS[j].0
                );
            }
            assert!(
                (round4(dbg.ridge_pred) - c.intermediate.ridge_pred).abs() < 1e-5,
                "case {} ridge_pred: got {} (round4={}) want {}",
                c.case_id,
                dbg.ridge_pred,
                round4(dbg.ridge_pred),
                c.intermediate.ridge_pred
            );
            for (j, (&got, &want)) in dbg
                .arrival6
                .iter()
                .zip(c.intermediate.arrival6.iter())
                .enumerate()
            {
                assert!(
                    (round4(got) - want).abs() < 1e-5,
                    "case {} arrival6[{j}]: got {got} (round4={}) want {want}",
                    c.case_id,
                    round4(got)
                );
            }
            assert!(
                (round4(dbg.gbdt_residual_mean) - c.intermediate.gbdt_residual_mean).abs() < 1e-5,
                "case {} gbdt_residual_mean: got {} (round4={}) want {}",
                c.case_id,
                dbg.gbdt_residual_mean,
                round4(dbg.gbdt_residual_mean),
                c.intermediate.gbdt_residual_mean
            );
            assert!(
                (out.cqr_bgg - c.expected.cqr_bgg).abs() <= 1e-3,
                "case {} cqr_bgg: got {} want {}",
                c.case_id,
                out.cqr_bgg,
                c.expected.cqr_bgg
            );
            assert!(
                (out.cqr_median_bgg - c.expected.cqr_median_bgg).abs() <= 1e-3,
                "case {} cqr_median_bgg: got {} want {}",
                c.case_id,
                out.cqr_median_bgg,
                c.expected.cqr_median_bgg
            );
            assert!(
                (out.cqr_catalog_bgg - c.expected.cqr_catalog_bgg).abs() <= 1e-3,
                "case {} cqr_catalog_bgg: got {} want {}",
                c.case_id,
                out.cqr_catalog_bgg,
                c.expected.cqr_catalog_bgg
            );
            assert!(
                (out.cqr_exec_delta - c.expected.cqr_exec_delta).abs() <= 1e-3,
                "case {} cqr_exec_delta: got {} want {}",
                c.case_id,
                out.cqr_exec_delta,
                c.expected.cqr_exec_delta
            );
            assert!((out.cqr80[0] - c.expected.cqr80[0]).abs() <= 1e-3);
            assert!((out.cqr80[1] - c.expected.cqr80[1]).abs() <= 1e-3);
            assert!((out.cqr90[0] - c.expected.cqr90[0]).abs() <= 1e-3);
            assert!((out.cqr90[1] - c.expected.cqr90[1]).abs() <= 1e-3);
            assert!((out.prob_bgg750 - c.expected.prob_bgg750).abs() <= 1e-3);
            assert!((out.prob_bgg785 - c.expected.prob_bgg785).abs() <= 1e-3);
            assert!((out.bgg_norm_100 - c.expected.bgg_norm100).abs() <= 1e-2);
        }
        assert_eq!(
            model.fingerprint(),
            format!(
                "{}@{}:{}:{}",
                model.feature_spec_hash,
                model.generated_at,
                model.cqr_pad_lo10_pts,
                model.cqr_pad_hi90_pts
            )
        );
        assert!(model.fingerprint().contains('@'));
    }
}
