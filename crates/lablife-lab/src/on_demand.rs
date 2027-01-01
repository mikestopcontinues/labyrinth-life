//! Self-describing `FeaturePlanSpec` on-demand surrogate evaluator + fail-loud CQR v3 scorer.
//!
//! Replaces the duplicated 1,300-LOC TypeScript `onDemandSurrogate.ts` with a single canonical
//! Rust evaluator reading `featurePlanJson` + packed `f32` `surrogate_models` from SQLite WAL.

use crate::error::{LabError, LabResult};
use crate::surrogate::{
    AiCellScore, FeaturePlanSpec, METRIC_BASE_PRIOR_SD, METRIC_BOUNDS, METRIC_DEFAULTS,
    METRIC_NAMES, MetricId, NUM_METRICS, NormalSampler, PRIMARY_PLAYERS, RidgeFit,
    RuleBaseFeatures, TargetCurveBasis, eval_feature_sparse_avg, eval_feature_sparse_for_cell,
    precompute_rule_base, predict_ridge_sparse, predict_ridge_target_curve_exact, quantile,
    score_cell_ai,
};
use lablife_audience::{
    BggCqrModelV3, CqrAudienceSummaryInput, CqrEvaluationOutput, CqrTelemetryInput,
    CqrUncertaintyOptions, RulesetAxes, evaluate_cqr_ruleset,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Decoded surrogate model row ready for zero-overhead on-demand evaluation.
#[derive(Debug, Clone)]
pub struct LoadedSurrogateModel {
    pub players: i32,
    pub metric: String,
    pub fit: RidgeFit,
    pub grand_mean: f64,
}

const ON_DEMAND_PM_MC_DRAWS: usize = 64;
const FALLBACK_LOSS_AVERSION: f64 = 0.12;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnDemandCellPrediction {
    pub players: usize,
    pub target: i16,
    pub metrics: [f64; NUM_METRICS],
    pub turns_se: f64,
    pub pm_se: f64,
    pub pm_ci90: [f64; 2],
    pub p_ok: f64,
    pub ai: AiCellScore,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnDemandEvaluation {
    pub cells: Vec<OnDemandCellPrediction>,
    pub ai_eb5: f64,
    pub ai_eb246: f64,
    pub ok_all: bool,
    pub loss_aversion: f64,
    pub cqr_bgg: Option<f64>,
    pub cqr80: Option<[f64; 2]>,
    pub cqr90: Option<[f64; 2]>,
    pub prob_bgg750: Option<f64>,
    pub prob_bgg785: Option<f64>,
    pub bgg_norm_100: Option<f64>,
    pub joint_score_5p: Option<f64>,
}

/// Self-describing on-demand surrogate engine backed directly by a SQLite sweep's `FeaturePlanSpec`
/// and packed `f32` `surrogate_models` BLOBs.
pub struct OnDemandSurrogateEngine {
    feature_plan: FeaturePlanSpec,
    target_basis: TargetCurveBasis,
    models_by_p: [[Option<RidgeFit>; NUM_METRICS]; 5],
    audience_models: HashMap<String, RidgeFit>,
}

fn finish_cell_prediction(
    players: usize,
    target: i16,
    raw_m: [f64; NUM_METRICS],
    raw_sd: [f64; NUM_METRICS],
    turns_se: f64,
    ai: AiCellScore,
) -> OnDemandCellPrediction {
    let seed = (players as u32)
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add((i32::from(target) as u32).wrapping_mul(0x85eb_ca77))
        ^ 0x243f_6a88;
    let mut sampler = NormalSampler::new(seed);
    let mut pm_draws = [0.0f64; ON_DEMAND_PM_MC_DRAWS];
    let mut sample_m = [0.0f64; NUM_METRICS];
    let mut ok_count = 0usize;
    for slot in &mut pm_draws {
        for mi in 0..NUM_METRICS {
            let (lo, hi) = METRIC_BOUNDS[mi];
            sample_m[mi] = (raw_m[mi] + raw_sd[mi] * sampler.sample()).clamp(lo, hi);
        }
        let sc = score_cell_ai(&sample_m, players);
        *slot = sc.pm;
        if sc.ok {
            ok_count += 1;
        }
    }
    let pm_mean = pm_draws.iter().sum::<f64>() / (ON_DEMAND_PM_MC_DRAWS as f64);
    let pm_var = pm_draws
        .iter()
        .map(|&v| {
            let d = v - pm_mean;
            d * d
        })
        .sum::<f64>()
        / ((ON_DEMAND_PM_MC_DRAWS - 1) as f64);
    let pm_se = pm_var.max(0.0).sqrt();
    pm_draws.sort_by(f64::total_cmp);
    let pm_ci90 = [
        quantile(&pm_draws, 0.05).min(ai.pm).clamp(0.0, 100.0),
        quantile(&pm_draws, 0.95).max(ai.pm).clamp(0.0, 100.0),
    ];
    let p_ok = (ok_count as f64) / (ON_DEMAND_PM_MC_DRAWS as f64);

    OnDemandCellPrediction {
        players,
        target,
        metrics: raw_m,
        turns_se,
        pm_se,
        pm_ci90,
        p_ok,
        ai,
    }
}

impl OnDemandSurrogateEngine {
    /// Constructs the engine after validating every loaded Ridge model's dimension matches `feature_plan.dim`.
    pub fn try_from_parts(
        feature_plan: FeaturePlanSpec,
        models: Vec<LoadedSurrogateModel>,
    ) -> LabResult<Self> {
        let mut models_by_p: [[Option<RidgeFit>; NUM_METRICS]; 5] =
            std::array::from_fn(|_| std::array::from_fn(|_| None));
        let mut audience_models = HashMap::new();
        for m in models {
            if m.fit.dim != feature_plan.dim || m.fit.beta.len() != feature_plan.dim {
                return Err(LabError::DimensionMismatch {
                    metric: m.metric,
                    players: m.players,
                    model_dim: m.fit.dim,
                    expected_dim: feature_plan.dim,
                });
            }
            if m.players == 0 {
                audience_models.insert(m.metric, m.fit);
            } else if (2..=6).contains(&m.players)
                && let Some(mi) = METRIC_NAMES.iter().position(|&n| n == m.metric)
            {
                let pi = (m.players - 2) as usize;
                models_by_p[pi][mi] = Some(m.fit);
            }
        }
        let t_min = feature_plan.target_min;
        let t_max = feature_plan.target_max.max(t_min);
        let target_basis = TargetCurveBasis::new(&feature_plan, t_min, t_max);
        Ok(Self {
            feature_plan,
            target_basis,
            models_by_p,
            audience_models,
        })
    }

    #[must_use]
    pub const fn feature_plan(&self) -> &FeaturePlanSpec {
        &self.feature_plan
    }

    #[must_use]
    pub const fn target_basis(&self) -> &TargetCurveBasis {
        &self.target_basis
    }

    #[must_use]
    pub fn has_audience_model(&self, metric: &str) -> bool {
        self.audience_models.contains_key(metric)
    }

    /// Precomputes target-independent rule features once for evaluating an entire target curve.
    #[must_use]
    pub fn precompute_base(&self, axes: &RulesetAxes) -> RuleBaseFeatures {
        precompute_rule_base(&self.feature_plan, axes)
    }

    /// Evaluates a single `(players, target)` cell using the loaded Ridge surrogate models,
    /// propagating predictive variance across all 22 metrics into `pm_se`, `pm_ci90`, and `p_ok`.
    #[must_use]
    pub fn evaluate_cell(
        &self,
        axes: &RulesetAxes,
        players: usize,
        target: i16,
    ) -> OnDemandCellPrediction {
        let pi = players.saturating_sub(2).min(4);
        let sp = eval_feature_sparse_for_cell(&self.feature_plan, axes, players, target);
        let mut raw_m = [0.0f64; NUM_METRICS];
        let mut raw_sd = [0.0f64; NUM_METRICS];
        let mut turns_se = 0.0;
        for mi in 0..NUM_METRICS {
            let (lo, hi) = METRIC_BOUNDS[mi];
            if let Some(fit) = &self.models_by_p[pi][mi] {
                let (mean, var) = predict_ridge_sparse(fit, &sp);
                let sd = var.max(0.0).sqrt();
                raw_m[mi] = mean.clamp(lo, hi);
                raw_sd[mi] = sd;
                if mi == MetricId::Turns.index() {
                    turns_se = sd;
                }
            } else {
                raw_m[mi] = METRIC_DEFAULTS[mi];
                raw_sd[mi] = METRIC_BASE_PRIOR_SD[mi];
            }
        }
        let ai = score_cell_ai(&raw_m, players);
        finish_cell_prediction(players, target, raw_m, raw_sd, turns_se, ai)
    }

    /// Evaluates the full `target_min..=target_max` curve for player index `pi` (`0..4` => `2P..=5P`)
    /// using the bit-exact `predict_ridge_target_curve_exact` factorization + precomputed
    /// `TargetCurveBasis`. Returns `(curve_cells, best_idx)`.
    ///
    /// When `compute_mc_all` is `false`, Monte Carlo uncertainty propagation (`pm_se`, `pm_ci90`,
    /// `p_ok`) is computed ONLY for `best_idx` (identical optimal cell and monotonic curve points,
    /// skipping ~95% of MC work for summary-only neighbors that discard `target_curves`).
    #[must_use]
    pub fn evaluate_target_curve_exact(
        &self,
        base: &RuleBaseFeatures,
        pi: usize,
        compute_mc_all: bool,
    ) -> (Vec<OnDemandCellPrediction>, usize) {
        let players = PRIMARY_PLAYERS[pi];
        let basis = &self.target_basis;
        let n_t = basis.n_t;
        let t_min = basis.t_min;

        let mut raw_m_by_t = vec![METRIC_DEFAULTS; n_t];
        let mut raw_sd_by_t = vec![METRIC_BASE_PRIOR_SD; n_t];
        let mut turns_se_by_t = vec![0.0f64; n_t];
        let mut mean_buf = Vec::with_capacity(n_t);
        let mut var_buf = Vec::with_capacity(n_t);

        for mi in 0..NUM_METRICS {
            if let Some(fit) = &self.models_by_p[pi][mi] {
                let (lo, hi) = METRIC_BOUNDS[mi];
                predict_ridge_target_curve_exact(
                    fit,
                    base,
                    &self.feature_plan,
                    pi,
                    basis,
                    lo,
                    hi,
                    &mut mean_buf,
                    &mut var_buf,
                );
                let is_turns = mi == MetricId::Turns.index();
                for ti in 0..n_t {
                    let sd = var_buf[ti].max(0.0).sqrt();
                    raw_m_by_t[ti][mi] = mean_buf[ti];
                    raw_sd_by_t[ti][mi] = sd;
                    if is_turns {
                        turns_se_by_t[ti] = sd;
                    }
                }
            }
        }

        let mut best_ti = 0usize;
        let mut best_pm = f64::NEG_INFINITY;
        let mut ai_by_t = Vec::with_capacity(n_t);
        for (ti, raw_m) in raw_m_by_t.iter().enumerate() {
            let ai = score_cell_ai(raw_m, players);
            if ai.pm > best_pm {
                best_pm = ai.pm;
                best_ti = ti;
            }
            ai_by_t.push(ai);
        }

        let mut cells = Vec::with_capacity(n_t);
        for ti in 0..n_t {
            let target = t_min + (ti as i16);
            if compute_mc_all || ti == best_ti {
                cells.push(finish_cell_prediction(
                    players,
                    target,
                    raw_m_by_t[ti],
                    raw_sd_by_t[ti],
                    turns_se_by_t[ti],
                    ai_by_t[ti],
                ));
            } else {
                let ai = ai_by_t[ti];
                cells.push(OnDemandCellPrediction {
                    players,
                    target,
                    metrics: raw_m_by_t[ti],
                    turns_se: turns_se_by_t[ti],
                    pm_se: 0.0,
                    pm_ci90: [ai.pm, ai.pm],
                    p_ok: if ai.ok { 1.0 } else { 0.0 },
                    ai,
                });
            }
        }
        (cells, best_ti)
    }

    /// Evaluates an arbitrary ruleset + `[2P..6P]` target vector on demand across active box
    /// player counts (`2P..=5P`), failing loud if a `BggCqrModelV3` rejects the ruleset/axes.
    pub fn evaluate(
        &self,
        axes: &RulesetAxes,
        targets_by_p: [i16; 5],
        cqr_model: Option<&BggCqrModelV3>,
    ) -> LabResult<OnDemandEvaluation> {
        let mut cells = Vec::with_capacity(PRIMARY_PLAYERS.len());
        for (pi, &p) in PRIMARY_PLAYERS.iter().enumerate() {
            cells.push(self.evaluate_cell(axes, p, targets_by_p[pi]));
        }
        self.evaluate_from_cells(axes, targets_by_p, cells, cqr_model)
    }

    /// Completes an `OnDemandEvaluation` from already-computed `2P..=5P` optimal cells,
    /// avoiding redundant Ridge evaluations when called right after `evaluate_target_curve_exact`.
    pub fn evaluate_from_cells(
        &self,
        axes: &RulesetAxes,
        targets_by_p: [i16; 5],
        cells: Vec<OnDemandCellPrediction>,
        cqr_model: Option<&BggCqrModelV3>,
    ) -> LabResult<OnDemandEvaluation> {
        if cells.len() != PRIMARY_PLAYERS.len() {
            return Err(LabError::InvalidBlob(format!(
                "evaluate_from_cells expected {} primary player cells ({PRIMARY_PLAYERS:?}), got {}",
                PRIMARY_PLAYERS.len(),
                cells.len()
            )));
        }
        let mut seen_mask = 0u8;
        let mut p2_pm = None;
        let mut p4_pm = None;
        for cell in &cells {
            let Some(pos) = PRIMARY_PLAYERS.iter().position(|&p| p == cell.players) else {
                return Err(LabError::InvalidBlob(format!(
                    "evaluate_from_cells unexpected player count {} (expected {PRIMARY_PLAYERS:?})",
                    cell.players
                )));
            };
            let bit = 1u8 << pos;
            if (seen_mask & bit) != 0 {
                return Err(LabError::InvalidBlob(format!(
                    "evaluate_from_cells duplicate player count {} (expected exact {PRIMARY_PLAYERS:?})",
                    cell.players
                )));
            }
            seen_mask |= bit;
            if cell.players == 2 {
                p2_pm = Some(cell.ai.pm);
            } else if cell.players == 4 {
                p4_pm = Some(cell.ai.pm);
            }
        }
        let n_p = PRIMARY_PLAYERS.len() as f64;
        let ai_eb5 = cells.iter().map(|c| c.ai.pm).sum::<f64>() / n_p;
        let p2_pm = p2_pm.ok_or_else(|| {
            LabError::InvalidBlob("evaluate_from_cells missing 2P cell".to_owned())
        })?;
        let p4_pm = p4_pm.ok_or_else(|| {
            LabError::InvalidBlob("evaluate_from_cells missing 4P cell".to_owned())
        })?;
        let ai_eb246 = f64::midpoint(p2_pm, p4_pm);
        let ok_all = cells.iter().all(|c| c.ai.ok);

        let targets_7 = [
            0,
            0,
            targets_by_p[0],
            targets_by_p[1],
            targets_by_p[2],
            targets_by_p[3],
            targets_by_p[4],
        ];
        let aud_row = eval_feature_sparse_avg(&self.feature_plan, axes, &targets_7);
        let loss_aversion = self
            .audience_models
            .get("aud:lossAversion")
            .map_or(FALLBACK_LOSS_AVERSION, |fit| {
                predict_ridge_sparse(fit, &aud_row).0.clamp(0.0, 1.0)
            });

        let cqr_out: Option<CqrEvaluationOutput> = if let Some(model) = cqr_model {
            let ai_in = CqrTelemetryInput {
                skill: cells.iter().map(|c| c.ai.sk).sum::<f64>() / n_p,
                pacing: cells.iter().map(|c| c.ai.pc).sum::<f64>() / n_p,
                arc: cells.iter().map(|c| c.ai.ar).sum::<f64>() / n_p,
                fairness: cells.iter().map(|c| c.ai.fr).sum::<f64>() / n_p,
                turns: cells
                    .iter()
                    .map(|c| c.metrics[MetricId::Turns.index()])
                    .sum::<f64>()
                    / n_p,
                p95: cells
                    .iter()
                    .map(|c| c.metrics[MetricId::P95.index()])
                    .fold(0.0f64, f64::max),
                sd_pct: (cells
                    .iter()
                    .map(|c| c.metrics[MetricId::SdPlusDraw.index()])
                    .sum::<f64>()
                    / n_p)
                    * 100.0,
                loss_pct: (cells
                    .iter()
                    .map(|c| c.metrics[MetricId::UnclampLoss.index()])
                    .sum::<f64>()
                    / n_p)
                    * 100.0,
                ded: cells
                    .iter()
                    .map(|c| c.metrics[MetricId::Ded.index()])
                    .sum::<f64>()
                    / n_p,
                vl: cells
                    .iter()
                    .map(|c| c.metrics[MetricId::VoidLive.index()])
                    .sum::<f64>()
                    / n_p,
                avg_n: 0.0,
                scoring_rate: Some(
                    cells
                        .iter()
                        .map(|c| c.metrics[MetricId::ScoringRate.index()])
                        .sum::<f64>()
                        / n_p,
                ),
            };
            let aud_in = CqrAudienceSummaryInput {
                loss_aversion,
                teach_min: None,
                play_time_min: None,
            };
            let evaluated = evaluate_cqr_ruleset(
                model,
                axes,
                &ai_in,
                &aud_in,
                Some(CqrUncertaintyOptions {
                    is_surrogate: true,
                    avg_n: Some(0.0),
                    surrogate_bgg_ci90: None,
                    include_bridge_epistemic_sd: true,
                }),
            )?;
            Some(evaluated)
        } else {
            None
        };

        let joint_score_5p = cqr_out.map(|c| 0.55 * ai_eb5 + 0.45 * c.bgg_norm_100);
        Ok(OnDemandEvaluation {
            cells,
            ai_eb5,
            ai_eb246,
            ok_all,
            loss_aversion,
            cqr_bgg: cqr_out.map(|c| c.cqr_bgg),
            cqr80: cqr_out.map(|c| c.cqr80),
            cqr90: cqr_out.map(|c| c.cqr90),
            prob_bgg750: cqr_out.map(|c| c.prob_bgg750),
            prob_bgg785: cqr_out.map(|c| c.prob_bgg785),
            bgg_norm_100: cqr_out.map(|c| c.bgg_norm_100),
            joint_score_5p,
        })
    }
}
