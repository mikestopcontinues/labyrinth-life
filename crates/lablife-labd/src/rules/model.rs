//! Typed wire-exact structs for multiplayer ruleset summaries, target curves, and details,
//! using `#[serde(flatten)]` extra maps for lossless SQLite JSON column round-tripping.

use super::confidence::PlayerTargetPosteriorWire;
use lablife_audience::{CqrAudienceSummaryInput, CqrTelemetryInput, RulesetAxes};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

pub(crate) fn parse_json_column_warn<T: DeserializeOwned>(
    key: &str,
    column: &str,
    raw: &str,
) -> Option<T> {
    match serde_json::from_str(raw) {
        Ok(val) => Some(val),
        Err(err) => {
            tracing::warn!(
                config_key = %key,
                column,
                error = %err,
                "failed to parse rules SQLite JSON column"
            );
            None
        }
    }
}

/// Lightweight metadata header read solely from the SQLite `meta` table.
#[derive(Debug, Clone, Default)]
pub struct RulesMetaHeader {
    pub model: Option<String>,
    pub generated_at: Option<String>,
}

/// Optimal & monotonic per-player-count victory target summary.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetOptWire {
    pub optimal: [i16; 5],
    pub monotonic: [i16; 5],
    pub at_bounds: [bool; 5],
    pub range: [i16; 2],
}

/// Single `(players, target)` point on a ruleset's target curve.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetCurvePoint {
    pub players: i64,
    pub target: i64,
    pub n: i64,
    pub is_opt: bool,
    pub pm: f64,
    pub se: f64,
    pub ci90_lo: f64,
    pub ci90_hi: f64,
    pub turns: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p95: Option<f64>,
    pub sd_pct: f64,
    pub skill: f64,
    pub pacing: f64,
    pub arc: f64,
    pub fairness: f64,
    pub loss_pct: f64,
    pub p_ok: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bgg_delta: Option<f64>,
    pub joint_p: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_key: Option<String>,
}

impl From<lablife_store::mp::MpTargetCurveRecord> for TargetCurvePoint {
    fn from(r: lablife_store::mp::MpTargetCurveRecord) -> Self {
        Self {
            players: r.players,
            target: r.target,
            n: r.n,
            is_opt: r.is_opt,
            pm: r.pm,
            se: r.se,
            ci90_lo: r.ci90_lo,
            ci90_hi: r.ci90_hi,
            turns: r.turns,
            p95: r.p95,
            sd_pct: r.sd_pct,
            skill: r.skill,
            pacing: r.pacing,
            arc: r.arc,
            fairness: r.fairness,
            loss_pct: r.loss_pct,
            p_ok: r.p_ok,
            bgg_delta: r.bgg_delta,
            joint_p: r.joint_p,
            cell_key: None,
        }
    }
}

/// Per-player-count simulation or surrogate cell inside `JointConfigDetailRecord`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerCellWire {
    pub p: usize,
    pub t: i16,
    pub n: u32,
    pub pm: f64,
    pub sk: f64,
    pub pc: f64,
    pub ar: f64,
    pub fr: f64,
    pub tr: f64,
    pub p95: f64,
    pub sd: f64,
    pub ls: f64,
    pub vl: f64,
    pub de: f64,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub se: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ci90: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p_ok: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Typed `ai` summary sub-object with lossless `extra` pass-through.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AiSummaryWire {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw246: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eb246: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eb5: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub se: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ci90_lo: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ci90_hi: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_n: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pacing: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arc: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fairness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turns: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p95: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sd_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loss_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ded: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vl: Option<f64>,
    #[serde(
        default,
        alias = "scoring_rate",
        skip_serializing_if = "Option::is_none"
    )]
    pub scoring_rate: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AiSummaryWire {
    #[must_use]
    pub fn pareto_x(&self) -> Option<f64> {
        self.eb5.or(self.eb246)
    }

    #[must_use]
    pub fn to_cqr_telemetry(&self) -> CqrTelemetryInput {
        CqrTelemetryInput {
            skill: self.skill.unwrap_or(70.0),
            pacing: self.pacing.unwrap_or(80.0),
            arc: self.arc.unwrap_or(75.0),
            fairness: self.fairness.unwrap_or(80.0),
            turns: self.turns.unwrap_or(40.0),
            p95: self.p95.unwrap_or(70.0),
            sd_pct: self.sd_pct.unwrap_or(0.0),
            loss_pct: self.loss_pct.unwrap_or(10.0),
            ded: self.ded.unwrap_or(0.0),
            vl: self.vl.unwrap_or(0.4),
            avg_n: self.avg_n.unwrap_or(0.0),
            scoring_rate: self.scoring_rate,
        }
    }
}

/// Typed `audience` summary sub-object with lossless `extra` pass-through.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AudienceSummaryWire {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coalition: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "bggNorm100")]
    pub bgg_norm100: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub core_bgg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub addr_bgg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buyer_bgg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub churn_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "strategy24p")]
    pub strategy_24p: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "social46p")]
    pub social_46p: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loss_aversion: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teach_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_time_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sweet_max_p: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pareto_audience: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cqr_bgg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cqr_catalog_bgg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cqr_exec_delta: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cqr80: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cqr90: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "probBgg750")]
    pub prob_bgg750: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "probBgg785")]
    pub prob_bgg785: Option<f64>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub frictions: Vec<Value>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub cohorts: Vec<Value>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub poll: Vec<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AudienceSummaryWire {
    #[must_use]
    pub fn pareto_y(&self) -> Option<f64> {
        self.cqr_bgg.or(self.coalition)
    }

    #[must_use]
    pub const fn has_complete_cqr(&self) -> bool {
        self.cqr_bgg.is_some()
            && self.cqr80.is_some()
            && self.cqr90.is_some()
            && self.prob_bgg750.is_some()
            && self.prob_bgg785.is_some()
    }

    #[must_use]
    pub fn to_cqr_audience_input(&self) -> CqrAudienceSummaryInput {
        CqrAudienceSummaryInput {
            loss_aversion: self.loss_aversion.unwrap_or(0.1),
            teach_min: self.teach_min,
            play_time_min: self.play_time_min,
        }
    }
}

/// Typed `bayes` posterior sub-object with lossless `extra` pass-through.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BayesSummaryWire {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joint5_mean: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joint5_sd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joint5_ci90: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joint5_ci95: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bgg_ci90: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p_gate_pass: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p_pareto: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p_top_k: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acquisition_score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acquisition_bucket: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_cell_n: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_cell_n: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_games: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_opt: Option<TargetOptWire>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Wire-exact summary record emitted in `GET /api/rules` and `POST /api/rules/tuner`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JointSummaryRecord {
    pub key: String,
    pub id: String,
    pub label: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub tags: Vec<String>,
    pub axes: RulesetAxes,
    pub coherent: bool,
    pub ok_all: bool,
    pub ai: AiSummaryWire,
    pub cell_count: u32,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub cells: Vec<Value>,
    pub audience: AudienceSummaryWire,
    pub joint_score: f64,
    #[serde(rename = "jointScore5p")]
    pub joint_score_5p: f64,
    pub joint_pareto_std: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bayes: Option<BayesSummaryWire>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl JointSummaryRecord {
    #[must_use]
    pub fn is_surrogate(&self) -> bool {
        self.bayes.as_ref().and_then(|b| b.source.as_deref()) == Some("surrogate")
            || self.ai.avg_n.unwrap_or(0.0) < 1.0
    }
}

/// Wire-exact config detail payload emitted in `POST /api/rules/details` and `initialDetails`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct JointConfigDetailRecord {
    pub key: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub cells: Vec<PlayerCellWire>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub cohorts: Vec<Value>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub poll: Vec<Value>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub frictions: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_opt: Option<TargetOptWire>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_curves: Option<Vec<TargetCurvePoint>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_posteriors: Option<Vec<PlayerTargetPosteriorWire>>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl JointSummaryRecord {
    pub(crate) fn parse_from_summary_row(
        row: &lablife_store::mp::SqliteConfigSummaryRow,
    ) -> Option<Self> {
        let tags: Vec<String> =
            parse_json_column_warn(&row.key, "tags_json", &row.tags_json).unwrap_or_default();
        let axes: RulesetAxes = parse_json_column_warn(&row.key, "axes_json", &row.axes_json)?;
        let ai: AiSummaryWire = parse_json_column_warn(&row.key, "ai_json", &row.ai_json)?;
        let audience: AudienceSummaryWire = parse_json_column_warn(
            &row.key,
            "audience_summary_json",
            &row.audience_summary_json,
        )?;
        let bayes = row
            .bayes_json
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|s| parse_json_column_warn::<BayesSummaryWire>(&row.key, "bayes_json", s));

        Some(Self {
            key: row.key.clone(),
            id: row.id.clone(),
            label: row.label.clone(),
            tags,
            axes,
            coherent: row.coherent,
            ok_all: row.ok_all,
            ai,
            cell_count: 4,
            cells: Vec::new(),
            audience,
            joint_score: row.joint_score,
            joint_score_5p: row.joint_score_5p,
            joint_pareto_std: row.joint_pareto_std,
            bayes,
            extra: Map::new(),
        })
    }
}

impl JointConfigDetailRecord {
    pub(crate) fn parse_from_json(key: &str, raw: &str) -> Option<Self> {
        let mut det: Self = parse_json_column_warn(key, "detail_json", raw)?;
        key.clone_into(&mut det.key);
        Some(det)
    }
}

impl Default for JointConfigDetailRecord {
    fn default() -> Self {
        Self {
            key: String::new(),
            cells: Vec::new(),
            cohorts: Vec::new(),
            poll: Vec::new(),
            frictions: Vec::new(),
            target_opt: None,
            target_curves: None,
            target_posteriors: None,
            extra: Map::new(),
        }
    }
}
