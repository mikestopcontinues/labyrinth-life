//! Pure zero-I/O Rust implementation of the BGG CQR v3 runtime scorer & trainer,
//! bit-for-bit aligned with the 20-case golden parity fixture (`data/audience/bgg-cqr-golden-parity.json`).

mod features;
mod model;
mod specs;
pub mod train;
mod wave_features;

pub use features::project_ruleset_internal;
pub use model::{
    BggCqrModelV3, FlatGbdtEnsemble, SerializedResidualQuantileHead, SerializedRidgeWeights,
    WithinGameReviewModel, exceedance_from_calibrated_quantiles, load_cqr_model_v3,
    parse_and_validate_cqr_model_v3, predict_flat_gbdt_mean, predict_residual_quantile_head,
    predict_ridge_checked, predict_voter_arrival_shares6, validate_cqr_model_v3,
};
pub use specs::{
    DENSE_FEATURE_SPECS, ExecutionDiagnostics, MATURE_STANDALONE_MIN_AGE, MATURE_STANDALONE_YEAR,
    compute_feature_spec_hash, compute_within_game_exec_delta,
};

use crate::axes::RulesetAxes;
use crate::error::AudienceResult;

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
    let arrival6 = predict_voter_arrival_shares6(&model.voter_arrival_heads, &dense76);
    let mut xt = [0.0f64; 83];
    xt[0] = spline_pred;
    xt[1..77].copy_from_slice(&dense76);
    xt[77..83].copy_from_slice(&arrival6);

    let gbdt_resid_mean = predict_flat_gbdt_mean(&model.full_residual_gbdt, &xt);
    let catalog_bgg = spline_pred + model.residual_gbdt_weight * gbdt_resid_mean;

    let r50 = predict_residual_quantile_head(&model.residual_q50_head, &xt).clamp(-0.35, 0.35);
    let q50_base = catalog_bgg + r50;
    let r10 = predict_residual_quantile_head(&model.residual_q10_head, &xt).min(r50 - 0.08);
    let r90 = predict_residual_quantile_head(&model.residual_q90_head, &xt).max(r50 + 0.08);
    let r05 = predict_residual_quantile_head(&model.residual_q05_head, &xt).min(r10 - 0.04);
    let r95 = predict_residual_quantile_head(&model.residual_q95_head, &xt).max(r90 + 0.04);

    let exec_delta = compute_within_game_exec_delta(&exec, &model.within_game_review_model);
    let mean_bgg = catalog_bgg + exec_delta;
    let median_bgg = q50_base + exec_delta;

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
    let voter_sd =
        (base_voter_sd + 0.18 * (exec.arbitrary_chaos_incidence - 0.15).max(0.0)).clamp(0.95, 2.2);
    let churn = (base_churn + if exec_delta < 0.0 { -0.018 * exec_delta } else { 0.0 })
        .clamp(0.002, 0.16);
    let bgg_norm_100 = round2(((mean_bgg - 3.0) * 20.0).clamp(0.0, 100.0));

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
    axes: &RulesetAxes,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
    unc: Option<CqrUncertaintyOptions>,
) -> AudienceResult<CqrEvaluationOutput> {
    Ok(evaluate_cqr_ruleset_with_debug(model, axes, ai, audience, unc)?.0)
}
