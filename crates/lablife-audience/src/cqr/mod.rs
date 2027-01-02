//! Pure zero-I/O Rust implementation of the BGG CQR v3 runtime scorer & trainer,
//! bit-for-bit aligned with the 20-case golden parity fixture (`data/audience/bgg-cqr-golden-parity.json`).

mod features;
mod model;
mod specs;
pub mod train;
mod validate;
mod wave_features;

pub use features::project_ruleset_internal;
pub use model::{
    BggCqrModelV3, FlatGbdtEnsemble, PROJECTION_VERSION, SerializedResidualQuantileHead,
    SerializedRidgeWeights, WithinGameReviewModel, exceedance_from_calibrated_quantiles,
    load_cqr_model_v3, parse_and_validate_cqr_model_v3, predict_flat_gbdt_mean,
    predict_residual_quantile_head, predict_ridge_checked, predict_voter_arrival_shares6,
};
pub use specs::{
    DENSE_FEATURE_SPECS, ExecutionDiagnostics, MATURE_STANDALONE_MIN_AGE, MATURE_STANDALONE_YEAR,
    compute_feature_spec_hash, compute_feature_spec_hash_id, compute_within_game_exec_delta,
};
pub use validate::{validate_cqr_model_v3, validate_flat_gbdt_block};

use crate::axes::RulesetAxes;
use crate::error::AudienceResult;
use crate::overhead::OverheadElasticity;

#[inline]
pub(super) fn js_round(val: f64) -> f64 {
    (val + 0.5).floor()
}

#[inline]
pub(super) fn round2(val: f64) -> f64 {
    js_round(val * 100.0) / 100.0
}

#[inline]
pub(super) fn round3(val: f64) -> f64 {
    js_round(val * 1_000.0) / 1_000.0
}

#[inline]
pub(super) fn round4(val: f64) -> f64 {
    js_round(val * 10_000.0) / 10_000.0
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
        let q05 =
            (median_bgg - inflate_half(median_bgg - self.ep_lo90, 1.644_853_6)).min(q10 - 0.025);
        let q95 =
            (median_bgg + inflate_half(self.ep_hi90 - median_bgg, 1.644_853_6)).max(q90 + 0.025);
        self.cqr80 = [round3(q10), round3(q90)];
        self.cqr90 = [round3(q05), round3(q95)];
        self.prob_bgg750 = round4(exceedance_from_calibrated_quantiles(
            7.5, q05, q10, median_bgg, q90, q95,
        ));
        self.prob_bgg785 = round4(exceedance_from_calibrated_quantiles(
            7.85, q05, q10, median_bgg, q90, q95,
        ));
        self.prob_below650 =
            round4(1.0 - exceedance_from_calibrated_quantiles(6.5, q05, q10, median_bgg, q90, q95));
        self
    }
}

use features::{DynamicTagFlags, STATIC_ACTIVE_TAGS, project_ruleset_fast_with_elasticity};

/// Precomputed static base-tag ridge contribution and column indices/terms for the 2 dynamic tags,
/// enabling zero-allocation `evaluate_cqr_ruleset` inference over `[f64; 76]`.
#[derive(Debug, Clone, Copy)]
pub(super) struct CqrTagRidgeCache {
    static_tag_contrib: f64,
    map_reduction: Option<(usize, f64, f64)>,
    open_drafting: Option<(usize, f64, f64)>,
}

impl CqrTagRidgeCache {
    pub(super) fn build(model: &BggCqrModelV3) -> Self {
        let ridge = &model.full_mult_ridge;
        let dense_len = DENSE_FEATURE_SPECS.len();
        let mut static_tag_contrib = 0.0;
        let mut map_reduction = None;
        let mut open_drafting = None;

        for (k, tag) in model.selected_tags.iter().enumerate() {
            let col = dense_len + k;
            if col >= ridge.beta_std.len() || col >= ridge.means.len() || col >= ridge.sds.len() {
                break;
            }
            let beta = ridge.beta_std[col];
            let mean = ridge.means[col];
            let sd = ridge.sds[col];
            let off_contrib = beta * (-mean / sd);
            let on_contrib = beta * ((1.0 - mean) / sd);

            match tag.as_str() {
                "m:Map Reduction" => map_reduction = Some((col, off_contrib, on_contrib)),
                "m:Open Drafting" => open_drafting = Some((col, off_contrib, on_contrib)),
                other => {
                    if STATIC_ACTIVE_TAGS.contains(&other) {
                        static_tag_contrib += on_contrib;
                    } else {
                        static_tag_contrib += off_contrib;
                    }
                }
            }
        }

        Self {
            static_tag_contrib,
            map_reduction,
            open_drafting,
        }
    }

    #[inline]
    fn predict_mult_ridge(
        &self,
        ridge: &SerializedRidgeWeights,
        dense76: &[f64; 76],
        flags: DynamicTagFlags,
    ) -> f64 {
        let mut out = ridge.intercept;
        let n = ridge.beta_std.len().min(76);
        for j in 0..n {
            out += ridge.beta_std[j] * ((dense76[j] - ridge.means[j]) / ridge.sds[j]);
        }
        out += self.static_tag_contrib;
        if let Some((_, off, on)) = self.map_reduction {
            out += if flags.map_reduction { on } else { off };
        }
        if let Some((_, off, on)) = self.open_drafting {
            out += if flags.open_drafting { on } else { off };
        }
        out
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

fn score_cqr_from_dense_and_ridge(
    model: &BggCqrModelV3,
    dense76: &[f64; 76],
    spline_pred: f64,
    exec: &ExecutionDiagnostics,
    unc: Option<CqrUncertaintyOptions>,
) -> (CqrEvaluationOutput, [f64; 6], f64) {
    let arrival6 = predict_voter_arrival_shares6(&model.voter_arrival_heads, dense76);
    let mut xt = [0.0f64; 83];
    xt[0] = spline_pred;
    xt[1..77].copy_from_slice(dense76);
    xt[77..83].copy_from_slice(&arrival6);

    let gbdt_resid_mean = predict_flat_gbdt_mean(&model.full_residual_gbdt, &xt);
    let catalog_bgg = spline_pred + model.residual_gbdt_weight * gbdt_resid_mean;

    let r50 = predict_residual_quantile_head(&model.residual_q50_head, &xt).clamp(-0.35, 0.35);
    let q50_base = catalog_bgg + r50;
    let r10 = predict_residual_quantile_head(&model.residual_q10_head, &xt).min(r50 - 0.08);
    let r90 = predict_residual_quantile_head(&model.residual_q90_head, &xt).max(r50 + 0.08);
    let r05 = predict_residual_quantile_head(&model.residual_q05_head, &xt).min(r10 - 0.04);
    let r95 = predict_residual_quantile_head(&model.residual_q95_head, &xt).max(r90 + 0.04);

    let exec_delta = compute_within_game_exec_delta(exec, &model.within_game_review_model);
    let mean_bgg = catalog_bgg + exec_delta;
    let median_bgg = q50_base + exec_delta;

    let ep_lo80 = catalog_bgg + r10 - model.cqr_pad_lo10_pts + exec_delta;
    let ep_hi80 = catalog_bgg + r90 + model.cqr_pad_hi90_pts + exec_delta;
    let ep_lo90 = catalog_bgg + r05 - model.cqr_pad_lo05_pts + exec_delta;
    let ep_hi90 = catalog_bgg + r95 + model.cqr_pad_hi95_pts + exec_delta;

    let base_voter_sd = predict_ridge_checked(&model.full_stddev_ridge, &xt);
    let base_churn = predict_ridge_checked(&model.full_churn_ridge, &xt);
    let voter_sd =
        (base_voter_sd + 0.18 * (exec.arbitrary_chaos_incidence - 0.15).max(0.0)).clamp(0.95, 2.2);
    let churn = (base_churn
        + if exec_delta < 0.0 {
            -0.018 * exec_delta
        } else {
            0.0
        })
    .clamp(0.002, 0.16);
    let bgg_norm_100 = round2(((mean_bgg - 3.0) * 20.0).clamp(0.0, 100.0));

    let unc_opts = unc.unwrap_or(CqrUncertaintyOptions {
        is_surrogate: false,
        avg_n: None,
        surrogate_bgg_ci90: None,
        include_bridge_epistemic_sd: false,
    });
    let out = CqrEvaluationOutput {
        cqr_bgg: round3(mean_bgg),
        cqr_median_bgg: round3(median_bgg),
        cqr_catalog_bgg: round3(catalog_bgg),
        cqr_ridge_bgg: round3(spline_pred),
        cqr_exec_delta: round3(exec_delta),
        cqr80: [0.0; 2],
        cqr90: [0.0; 2],
        prob_bgg750: 0.0,
        prob_bgg785: 0.0,
        prob_below650: 0.0,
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
    }
    .with_uncertainty(unc_opts);

    (out, arrival6, gbdt_resid_mean)
}

pub fn evaluate_cqr_ruleset_with_debug(
    model: &BggCqrModelV3,
    axes: &RulesetAxes,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
    unc: Option<CqrUncertaintyOptions>,
) -> AudienceResult<(CqrEvaluationOutput, CqrIntermediateDebug)> {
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
    let (out, arrival6, gbdt_resid_mean) =
        score_cqr_from_dense_and_ridge(model, &dense76, spline_pred, &exec, unc);

    let mut active_tags_sorted: Vec<String> = active_tags.into_iter().map(str::to_owned).collect();
    active_tags_sorted.sort();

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
    axes: &RulesetAxes,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
    unc: Option<CqrUncertaintyOptions>,
) -> AudienceResult<CqrEvaluationOutput> {
    evaluate_cqr_ruleset_with_elasticity(
        model,
        axes,
        ai,
        audience,
        unc,
        OverheadElasticity::Empirical1x,
    )
}

/// Evaluates CQR v3 under an explicit [`OverheadElasticity`] scale (production uses
/// [`OverheadElasticity::Empirical1x`]; [`OverheadElasticity::Sensitivity13x`] is strictly a
/// 95% CI upper-edge diagnostic).
pub fn evaluate_cqr_ruleset_with_elasticity(
    model: &BggCqrModelV3,
    axes: &RulesetAxes,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
    unc: Option<CqrUncertaintyOptions>,
    elasticity: OverheadElasticity,
) -> AudienceResult<CqrEvaluationOutput> {
    let (dense76, flags, exec) =
        project_ruleset_fast_with_elasticity(axes, ai, audience, elasticity)?;
    let spline_pred = model
        .tag_cache()
        .predict_mult_ridge(&model.full_mult_ridge, &dense76, flags);
    let (out, _, _) = score_cqr_from_dense_and_ridge(model, &dense76, spline_pred, &exec, unc);
    Ok(out)
}

/// Mean-only CQR v3 fast path returning the unrounded continuous mean BGG (`raw_mean_bgg`),
/// skipping the 5 quantile heads (`Q05..Q95`), voter-arrival heads, stddev/churn ridges, and
/// probit exceedance while staying bit-identical to `evaluate_cqr_ruleset(...).raw_mean_bgg`.
pub fn evaluate_cqr_mean_bgg(
    model: &BggCqrModelV3,
    axes: &RulesetAxes,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
) -> AudienceResult<f64> {
    evaluate_cqr_mean_bgg_with_elasticity(
        model,
        axes,
        ai,
        audience,
        OverheadElasticity::Empirical1x,
    )
}

/// Mean-only CQR v3 fast path parameterized by [`OverheadElasticity`].
pub fn evaluate_cqr_mean_bgg_with_elasticity(
    model: &BggCqrModelV3,
    axes: &RulesetAxes,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
    elasticity: OverheadElasticity,
) -> AudienceResult<f64> {
    let (dense76, flags, exec) =
        project_ruleset_fast_with_elasticity(axes, ai, audience, elasticity)?;
    let spline_pred = model
        .tag_cache()
        .predict_mult_ridge(&model.full_mult_ridge, &dense76, flags);
    let mut xt = [0.0f64; 77];
    xt[0] = spline_pred;
    xt[1..77].copy_from_slice(&dense76);

    let gbdt_resid_mean = predict_flat_gbdt_mean(&model.full_residual_gbdt, &xt);
    let catalog_bgg = spline_pred + model.residual_gbdt_weight * gbdt_resid_mean;
    let exec_delta = compute_within_game_exec_delta(&exec, &model.within_game_review_model);
    Ok(catalog_bgg + exec_delta)
}
