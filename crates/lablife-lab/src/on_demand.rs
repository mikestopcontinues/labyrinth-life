//! Self-describing `FeaturePlanSpec` on-demand surrogate evaluator + fail-loud CQR v3 scorer.
//!
//! Replaces the duplicated 1,300-LOC TypeScript `onDemandSurrogate.ts` with a single canonical
//! Rust evaluator reading `featurePlanJson` + packed `f32` `surrogate_models` from SQLite WAL.

use crate::store::{LoadedSurrogateModel, SweepSqliteReader};
use crate::surrogate::{
    AiCellScore, FeaturePlanSpec, METRIC_BOUNDS, METRIC_DEFAULTS, METRIC_NAMES, MetricId,
    NUM_METRICS, PRIMARY_PLAYERS, RidgeFit, eval_feature_sparse_for_cell, predict_ridge_sparse,
    score_cell_ai,
};
use anyhow::{Context, Result};
use lablife_audience::{
    BggCqrModelV3, CqrAudienceSummaryInput, CqrEvaluationOutput, CqrTelemetryInput,
    CqrUncertaintyOptions, RulesetAxes, evaluate_cqr_ruleset,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnDemandCellPrediction {
    pub players: usize,
    pub target: i16,
    pub metrics: [f64; NUM_METRICS],
    pub turns_se: f64,
    pub ai: AiCellScore,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnDemandEvaluation {
    pub cells: Vec<OnDemandCellPrediction>,
    pub ai_eb5: f64,
    pub ai_eb246: f64,
    pub ok_all: bool,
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
    models_by_p: [HashMap<String, RidgeFit>; 5],
    audience_models: HashMap<String, RidgeFit>,
}

impl OnDemandSurrogateEngine {
    /// Loads a self-describing surrogate bundle directly from a SQLite sweep database.
    pub async fn load_from_sqlite(db_path: &Path) -> Result<Self> {
        let reader = SweepSqliteReader::open_read_only(db_path).await?;
        let feature_plan = reader.read_feature_plan().await?;
        let models = reader.read_surrogate_models().await?;
        reader.close().await;
        Self::try_from_parts(feature_plan, models)
    }

    /// Constructs the engine after validating every loaded Ridge model's dimension matches `feature_plan.dim`.
    pub fn try_from_parts(
        feature_plan: FeaturePlanSpec,
        models: Vec<LoadedSurrogateModel>,
    ) -> Result<Self> {
        let mut models_by_p: [HashMap<String, RidgeFit>; 5] = Default::default();
        let mut audience_models = HashMap::new();
        for m in models {
            if m.fit.dim != feature_plan.dim || m.fit.beta.len() != feature_plan.dim {
                anyhow::bail!(
                    "surrogate model {} (players={}) dim {} does not match feature_plan.dim {}",
                    m.metric,
                    m.players,
                    m.fit.dim,
                    feature_plan.dim
                );
            }
            if m.players == 0 {
                audience_models.insert(m.metric, m.fit);
            } else if (2..=6).contains(&m.players) {
                let pi = (m.players - 2) as usize;
                models_by_p[pi].insert(m.metric, m.fit);
            }
        }
        Ok(Self {
            feature_plan,
            models_by_p,
            audience_models,
        })
    }

    #[must_use]
    pub const fn feature_plan(&self) -> &FeaturePlanSpec {
        &self.feature_plan
    }

    #[must_use]
    pub fn has_audience_model(&self, metric: &str) -> bool {
        self.audience_models.contains_key(metric)
    }

    /// Evaluates a single `(players, target)` cell using the loaded Ridge surrogate models.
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
        let mut turns_se = 0.0;
        for mi in 0..NUM_METRICS {
            let name = METRIC_NAMES[mi];
            let (lo, hi) = METRIC_BOUNDS[mi];
            if let Some(fit) = self.models_by_p[pi].get(name) {
                let (mean, var) = predict_ridge_sparse(fit, &sp);
                raw_m[mi] = mean.clamp(lo, hi);
                if mi == MetricId::Turns.index() {
                    turns_se = var.max(0.0).sqrt();
                }
            } else {
                raw_m[mi] = METRIC_DEFAULTS[mi];
            }
        }
        let ai = score_cell_ai(&raw_m, players);
        OnDemandCellPrediction {
            players,
            target,
            metrics: raw_m,
            turns_se,
            ai,
        }
    }

    /// Evaluates an arbitrary ruleset + `[2P..6P]` target vector on demand across active box
    /// player counts (`2P..=5P`), failing loud if a `BggCqrModelV3` rejects the ruleset/axes.
    pub fn evaluate(
        &self,
        axes: &RulesetAxes,
        targets_by_p: [i16; 5],
        cqr_model: Option<&BggCqrModelV3>,
    ) -> Result<OnDemandEvaluation> {
        let mut cells = Vec::with_capacity(PRIMARY_PLAYERS.len());
        for (pi, &p) in PRIMARY_PLAYERS.iter().enumerate() {
            cells.push(self.evaluate_cell(axes, p, targets_by_p[pi]));
        }

        let n_p = PRIMARY_PLAYERS.len() as f64;
        let ai_eb5 = cells.iter().map(|c| c.ai.pm).sum::<f64>() / n_p;
        let ai_eb246 = f64::midpoint(cells[0].ai.pm, cells[2].ai.pm);
        let ok_all = cells.iter().all(|c| c.ai.ok);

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
                loss_aversion: 0.12,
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
            )
            .context("fail-loud CQR v3 evaluation inside OnDemandSurrogateEngine")?;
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
