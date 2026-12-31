//! Server-side target-override rescoring (`POST /api/rules/target-overrides`) backed by
//! `lablife_audience::exceedance_from_calibrated_quantiles` and canonical 4-tuple `[2P..=5P]`
//! active targets (zero silent 6P→5P slot aliasing).

use super::confidence::enrich_detail_curves;
use super::db::{
    fetch_surrogate_source_tx, load_materialized_details_tx, resolve_surrogate_source,
};
use super::model::{
    JointConfigDetailRecord, JointSummaryRecord, PlayerCellWire, TargetCurvePoint, TargetOptWire,
};
use super::should_trust_persisted_cqr;
use super::synth::{enrich_summary_record_with_cqr, synthesize_unmaterialized_config_typed};
use crate::cache::{LabdCache, stat_sqlite_wal};
use crate::config::{LabdConfig, safe_resolve};
use crate::error::{LabdError, LabdResult};
use crate::manifest::MP_SQLITE_FILENAME;
use lablife_audience::{BggCqrModelV3, exceedance_from_calibrated_quantiles};
use lablife_store::mp::SweepSqliteReader;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const PLAYERS: [i64; 4] = [2, 3, 4, 5];

#[inline]
fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

#[inline]
fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

#[inline]
fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

#[inline]
fn avg_slice(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        0.0
    } else {
        xs.iter().sum::<f64>() / (xs.len() as f64)
    }
}

#[inline]
fn point_bgg_delta(pt: &TargetCurvePoint) -> f64 {
    pt.bgg_delta
        .unwrap_or((pt.joint_p - 0.55 * pt.pm) / 9.0 - 4.4)
}

#[inline]
fn target_opt_four(opt: &TargetOptWire) -> [i64; 4] {
    [
        i64::from(opt.optimal[0]),
        i64::from(opt.optimal[1]),
        i64::from(opt.optimal[2]),
        i64::from(opt.optimal[3]),
    ]
}

/// Request payload for `POST /api/rules/target-overrides`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetOverridesRequest {
    pub key: String,
    #[serde(default)]
    pub overrides: HashMap<String, i64>,
}

/// Summary of the live delta introduced by user point-target overrides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetOverrideSummaryWire {
    pub d_ai5: f64,
    pub d_bgg: f64,
    pub d_joint5: f64,
    pub d_turns: f64,
    /// Canonical 4-tuple `[2P, 3P, 4P, 5P]` active target schedule.
    pub active_targets: [i64; 4],
}

/// Response payload for `POST /api/rules/target-overrides`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedTargetOverridesWire {
    pub record: JointSummaryRecord,
    pub detail: Option<JointConfigDetailRecord>,
    pub is_overridden: bool,
    pub active_targets: Option<[i64; 4]>,
    pub override_summary: Option<TargetOverrideSummaryWire>,
}

fn parse_overrides_map(raw: &HashMap<String, i64>) -> LabdResult<BTreeMap<i64, i64>> {
    let mut parsed = BTreeMap::new();
    for (k, &t) in raw {
        let p = k
            .parse::<i64>()
            .map_err(|_| LabdError::BadRequest(format!("invalid player count key `{k}`")))?;
        if !PLAYERS.contains(&p) {
            return Err(LabdError::BadRequest(format!(
                "player count `{p}` must be in 2..=5"
            )));
        }
        if !(3..=50).contains(&t) {
            return Err(LabdError::BadRequest(format!(
                "target `{t}` for {p}P must be in 3..=50"
            )));
        }
        parsed.insert(p, t);
    }
    Ok(parsed)
}

fn rescore_poll_entries(
    poll: &[Value],
    opt_pts: &[&TargetCurvePoint],
    cur_pts: &[&TargetCurvePoint],
) -> Vec<Value> {
    poll.iter()
        .map(|entry| {
            let Some(obj) = entry.as_object() else {
                return entry.clone();
            };
            let Some(p) = obj.get("p").and_then(Value::as_i64) else {
                return entry.clone();
            };
            let idx = (p - 2) as usize;
            if p < 2 || idx >= PLAYERS.len() {
                return entry.clone();
            }
            let o_turns = opt_pts[idx].turns;
            let c_turns = cur_pts[idx].turns;
            let ratio = if o_turns > 1.0 {
                c_turns / o_turns
            } else {
                1.0
            };
            let mut next = obj.clone();
            if let Some(min_val) = obj.get("min").and_then(Value::as_f64) {
                next.insert(
                    "min".to_owned(),
                    Value::from((min_val * ratio).round().max(8.0) as i64),
                );
            }
            Value::Object(next)
        })
        .collect()
}

fn rescore_cohort_entries(cohorts: &[Value], d_bgg: f64) -> Vec<Value> {
    cohorts
        .iter()
        .map(|entry| {
            let Some(obj) = entry.as_object() else {
                return entry.clone();
            };
            let mut next = obj.clone();
            if let Some(bgg) = obj.get("bgg").and_then(Value::as_f64) {
                next.insert(
                    "bgg".to_owned(),
                    Value::from(round3((bgg + d_bgg).clamp(3.0, 9.5))),
                );
            }
            Value::Object(next)
        })
        .collect()
}

/// Pure deterministic target-override rescoring over a `JointSummaryRecord` and optional
/// `JointConfigDetailRecord`, using `lablife_audience::exceedance_from_calibrated_quantiles`.
#[must_use]
pub fn apply_target_overrides_pure(
    record: &JointSummaryRecord,
    detail: Option<&JointConfigDetailRecord>,
    overrides: &BTreeMap<i64, i64>,
) -> AppliedTargetOverridesWire {
    let target_opt = detail
        .and_then(|d| d.target_opt.as_ref())
        .or_else(|| record.bayes.as_ref().and_then(|b| b.target_opt.as_ref()));

    let Some(curves) = detail
        .and_then(|d| d.target_curves.as_deref())
        .filter(|c| !c.is_empty())
    else {
        return AppliedTargetOverridesWire {
            record: record.clone(),
            detail: detail.cloned(),
            is_overridden: false,
            active_targets: target_opt.map(target_opt_four),
            override_summary: None,
        };
    };

    let mut opt_pts: Vec<&TargetCurvePoint> = Vec::with_capacity(PLAYERS.len());
    let mut cur_pts: Vec<&TargetCurvePoint> = Vec::with_capacity(PLAYERS.len());
    let mut any_diff = false;

    for (i, &p) in PLAYERS.iter().enumerate() {
        let opt_target = target_opt.map(|o| i64::from(o.optimal[i]));
        let opt_pt = opt_target
            .and_then(|t| curves.iter().find(|pt| pt.players == p && pt.target == t))
            .or_else(|| curves.iter().find(|pt| pt.players == p && pt.is_opt))
            .or_else(|| curves.iter().find(|pt| pt.players == p));
        let Some(opt_pt) = opt_pt else {
            return AppliedTargetOverridesWire {
                record: record.clone(),
                detail: detail.cloned(),
                is_overridden: false,
                active_targets: target_opt.map(target_opt_four),
                override_summary: None,
            };
        };
        let cur_pt = overrides
            .get(&p)
            .and_then(|&desired| {
                curves
                    .iter()
                    .find(|pt| pt.players == p && pt.target == desired)
            })
            .unwrap_or(opt_pt);
        if cur_pt.target != opt_pt.target {
            any_diff = true;
        }
        opt_pts.push(opt_pt);
        cur_pts.push(cur_pt);
    }

    let active_targets = [
        cur_pts[0].target,
        cur_pts[1].target,
        cur_pts[2].target,
        cur_pts[3].target,
    ];

    if !any_diff {
        return AppliedTargetOverridesWire {
            record: record.clone(),
            detail: detail.cloned(),
            is_overridden: false,
            active_targets: Some(active_targets),
            override_summary: None,
        };
    }

    let mut existing_by_p: HashMap<usize, PlayerCellWire> = HashMap::new();
    if let Some(d) = detail {
        for c in &d.cells {
            existing_by_p.insert(c.p, c.clone());
        }
    } else {
        for raw in &record.cells {
            if let Ok(c) = serde_json::from_value::<PlayerCellWire>(raw.clone()) {
                existing_by_p.insert(c.p, c);
            }
        }
    }

    let next_cells: Vec<PlayerCellWire> = cur_pts
        .iter()
        .map(|pt| {
            let p_usize = pt.players as usize;
            let prev = existing_by_p.get(&p_usize);
            PlayerCellWire {
                p: p_usize,
                t: pt.target as i16,
                n: pt.n.max(0) as u32,
                pm: round2(pt.pm),
                sk: round2(pt.skill),
                pc: round2(pt.pacing),
                ar: round2(pt.arc),
                fr: round2(pt.fairness),
                tr: round2(pt.turns),
                p95: pt
                    .p95
                    .or_else(|| prev.map(|c| c.p95))
                    .unwrap_or(pt.turns * 1.45)
                    .round(),
                sd: round2(pt.sd_pct),
                ls: round2(pt.loss_pct),
                vl: prev.map_or(0.0, |c| c.vl),
                de: prev.map_or(0.0, |c| c.de),
                ok: pt.p_ok >= 0.5,
                se: Some(round2(pt.se)),
                ci90: Some([round2(pt.ci90_lo), round2(pt.ci90_hi)]),
                p_ok: Some(round3(pt.p_ok)),
                extra: Map::new(),
            }
        })
        .collect();

    let base_eb246 = record.ai.eb246.unwrap_or(0.0);
    let base_ai5 = record.ai.eb5.unwrap_or(base_eb246);
    let base_raw = record.ai.raw.unwrap_or(base_ai5);
    let opt_pm_avg = avg_slice(&opt_pts.iter().map(|pt| pt.pm).collect::<Vec<_>>());
    let cur_pm_avg = avg_slice(&cur_pts.iter().map(|pt| pt.pm).collect::<Vec<_>>());
    let d_ai5 = cur_pm_avg - opt_pm_avg;

    let opt_pm246 = f64::midpoint(opt_pts[0].pm, opt_pts[2].pm);
    let cur_pm246 = f64::midpoint(cur_pts[0].pm, cur_pts[2].pm);
    let d_ai246 = cur_pm246 - opt_pm246;

    // Each curve point's `bggDelta` (`g_p * dx_p`) already carries its 1/4 slice weight across
    // 2P..=5P, so total BGG shift is the SUM across the 4 player counts.
    let d_bgg: f64 = cur_pts
        .iter()
        .zip(&opt_pts)
        .map(|(c, o)| point_bgg_delta(c) - point_bgg_delta(o))
        .sum();

    let next_eb5 = round2((base_ai5 + d_ai5).clamp(0.0, 100.0));
    let next_eb246 = round2((base_eb246 + d_ai246).clamp(0.0, 100.0));
    let next_raw = round2((base_raw + d_ai5).clamp(0.0, 100.0));

    let next_coalition = round3((record.audience.coalition.unwrap_or(7.0) + d_bgg).clamp(3.0, 9.5));
    let next_cqr_bgg = record
        .audience
        .cqr_bgg
        .map(|v| round3((v + d_bgg).clamp(3.0, 9.5)));
    let next_primary_bgg = next_cqr_bgg.unwrap_or(next_coalition);
    let next_bgg_norm = round2(((next_primary_bgg - 3.0) * 20.0).clamp(0.0, 100.0));
    let next_joint_score = round2(0.55 * next_eb246 + 0.45 * next_bgg_norm);
    let next_joint_5p = round2(0.55 * next_eb5 + 0.45 * next_bgg_norm);
    let base_joint_5p = record.joint_score_5p;

    let opt_turns_avg = avg_slice(&opt_pts.iter().map(|pt| pt.turns).collect::<Vec<_>>());
    let cur_turns_avg = avg_slice(&cur_pts.iter().map(|pt| pt.turns).collect::<Vec<_>>());
    let d_turns = cur_turns_avg - opt_turns_avg;
    let turn_scale = if opt_turns_avg > 1.0 {
        cur_turns_avg / opt_turns_avg
    } else {
        1.0
    };

    let src_poll = detail.map_or(record.audience.poll.as_slice(), |d| d.poll.as_slice());
    let next_poll = rescore_poll_entries(src_poll, &opt_pts, &cur_pts);

    let src_cohorts = detail.map_or(record.audience.cohorts.as_slice(), |d| d.cohorts.as_slice());
    let next_cohorts = rescore_cohort_entries(src_cohorts, d_bgg);

    let mut next_record = record.clone();
    next_record.ok_all = next_cells.iter().all(|c| c.ok);
    next_record.ai.raw = Some(next_raw);
    next_record.ai.raw246 = Some(next_eb246);
    next_record.ai.eb246 = Some(next_eb246);
    next_record.ai.eb5 = Some(next_eb5);
    next_record.ai.skill = Some(round2(avg_slice(
        &next_cells.iter().map(|c| c.sk).collect::<Vec<_>>(),
    )));
    next_record.ai.pacing = Some(round2(avg_slice(
        &next_cells.iter().map(|c| c.pc).collect::<Vec<_>>(),
    )));
    next_record.ai.arc = Some(round2(avg_slice(
        &next_cells.iter().map(|c| c.ar).collect::<Vec<_>>(),
    )));
    next_record.ai.fairness = Some(round2(avg_slice(
        &next_cells.iter().map(|c| c.fr).collect::<Vec<_>>(),
    )));
    next_record.ai.turns = Some(round2(cur_turns_avg));
    let max_p95 = next_cells
        .iter()
        .map(|c| c.p95)
        .fold(0.0f64, f64::max)
        .round();
    next_record.ai.p95 = Some(max_p95);
    next_record.ai.sd_pct = Some(round2(avg_slice(
        &next_cells.iter().map(|c| c.sd).collect::<Vec<_>>(),
    )));
    next_record.ai.loss_pct = Some(round2(avg_slice(
        &next_cells.iter().map(|c| c.ls).collect::<Vec<_>>(),
    )));
    next_record.ai.vl = Some(round2(avg_slice(
        &next_cells.iter().map(|c| c.vl).collect::<Vec<_>>(),
    )));
    next_record.ai.ded = Some(round2(avg_slice(
        &next_cells.iter().map(|c| c.de).collect::<Vec<_>>(),
    )));
    next_record.ai.avg_n = Some(
        avg_slice(
            &next_cells
                .iter()
                .map(|c| f64::from(c.n))
                .collect::<Vec<_>>(),
        )
        .round(),
    );

    next_record.audience.coalition = Some(next_coalition);
    next_record.audience.bgg_norm100 = Some(next_bgg_norm);
    if let Some(v) = record.audience.core_bgg {
        next_record.audience.core_bgg = Some(round3((v + d_bgg).clamp(3.0, 9.5)));
    }
    if let Some(v) = record.audience.addr_bgg {
        next_record.audience.addr_bgg = Some(round3((v + d_bgg).clamp(3.0, 9.5)));
    }
    if let Some(v) = record.audience.buyer_bgg {
        next_record.audience.buyer_bgg = Some(round3((v + d_bgg).clamp(3.0, 9.5)));
    }
    if let Some(v) = record.audience.strategy_24p {
        next_record.audience.strategy_24p = Some(round3((v + d_bgg).clamp(3.0, 9.5)));
    }
    if let Some(v) = record.audience.social_46p {
        next_record.audience.social_46p = Some(round3((v + d_bgg).clamp(3.0, 9.5)));
    }
    if let Some(pt) = record.audience.play_time_min {
        next_record.audience.play_time_min = Some((pt * turn_scale).round().max(10.0));
    }
    if let Some(cqr_bgg) = next_cqr_bgg {
        next_record.audience.cqr_bgg = Some(cqr_bgg);
    }
    if let Some(cat_bgg) = record.audience.cqr_catalog_bgg {
        next_record.audience.cqr_catalog_bgg = Some(round3((cat_bgg + d_bgg).clamp(3.0, 9.5)));
    }
    if let Some(c80) = record.audience.cqr80 {
        next_record.audience.cqr80 = Some([
            round3((c80[0] + d_bgg).clamp(3.0, 9.5)),
            round3((c80[1] + d_bgg).clamp(3.0, 9.5)),
        ]);
    }
    if let Some(c90) = record.audience.cqr90 {
        next_record.audience.cqr90 = Some([
            round3((c90[0] + d_bgg).clamp(3.0, 9.5)),
            round3((c90[1] + d_bgg).clamp(3.0, 9.5)),
        ]);
    }
    if let (Some(cqr_bgg), Some(c80), Some(c90)) =
        (next_cqr_bgg, record.audience.cqr80, record.audience.cqr90)
    {
        let q05 = (c90[0] + d_bgg).clamp(3.0, 9.5);
        let q10 = (c80[0] + d_bgg).clamp(3.0, 9.5);
        let q90 = (c80[1] + d_bgg).clamp(3.0, 9.5);
        let q95 = (c90[1] + d_bgg).clamp(3.0, 9.5);
        let lo_q50 = q10 + 0.015;
        let hi_q50 = (q90 - 0.015).max(lo_q50);
        let q50 = cqr_bgg.clamp(lo_q50, hi_q50);
        next_record.audience.prob_bgg750 = Some(round4(exceedance_from_calibrated_quantiles(
            7.5, q05, q10, q50, q90, q95,
        )));
        next_record.audience.prob_bgg785 = Some(round4(exceedance_from_calibrated_quantiles(
            7.85, q05, q10, q50, q90, q95,
        )));
    }
    next_record.joint_score = next_joint_score;
    next_record.joint_score_5p = next_joint_5p;

    let next_detail = detail.map(|d| {
        let mut out = d.clone();
        out.cells = next_cells;
        out.cohorts = next_cohorts;
        out.poll = next_poll;
        out
    });

    AppliedTargetOverridesWire {
        record: next_record,
        detail: next_detail,
        is_overridden: true,
        active_targets: Some(active_targets),
        override_summary: Some(TargetOverrideSummaryWire {
            d_ai5: round2(d_ai5),
            d_bgg: round3(d_bgg),
            d_joint5: round2(next_joint_5p - base_joint_5p),
            d_turns: round2(d_turns),
            active_targets,
        }),
    }
}

/// Evaluates `POST /api/rules/target-overrides` against the authoritative `mp-sweep.sqlite`
/// row (or on-demand surrogate synthesis when unmaterialized).
pub async fn evaluate_target_overrides_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    req: &TargetOverridesRequest,
    cqr_model: Option<Arc<BggCqrModelV3>>,
) -> LabdResult<AppliedTargetOverridesWire> {
    let key = req.key.trim();
    if key.is_empty() {
        return Err(LabdError::BadRequest(
            "target-overrides request missing `key`".to_owned(),
        ));
    }
    let overrides = parse_overrides_map(&req.overrides)?;
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return Err(LabdError::NotFound(format!(
            "rules dataset unavailable for `{key}`"
        )));
    };
    if !db_path.is_file() {
        return Err(LabdError::NotFound(format!(
            "rules dataset unavailable for `{key}`"
        )));
    }

    let key_owned = key.to_owned();
    let db_path_ref = &db_path;
    let cqr_ref = cqr_model.as_deref();
    let Some((_, post_wal, _, Some((pre_wal, publish_seq, trust_cqr, rec_opt, det_opt, surr_opt)))) =
        cache
            .pools
            .open_consistent(db_path_ref, 4, |cp| {
                let k = key_owned.clone();
                async move {
                    let pre_wal = stat_sqlite_wal(db_path_ref).map(|(w, _)| w);
                    let mut tx = cp.pool.begin().await?;
                    if let Err(err) = SweepSqliteReader::verify_schema_version(&mut tx).await {
                        tracing::warn!(error = %err, "MP sweep DB schema incompatible with v13; skipping target override");
                        return Ok(None);
                    }
                    let meta = SweepSqliteReader::read_meta_keys(
                        &mut tx,
                        &["publishSeq", "cqrModelFingerprint"],
                    )
                    .await?;
                    let publish_seq = meta.get("publishSeq").cloned().unwrap_or_default();
                    let trust_cqr = should_trust_persisted_cqr(&meta, cqr_ref);

                    let rows = SweepSqliteReader::read_summary_configs_by_keys(
                        &mut tx,
                        std::slice::from_ref(&k),
                    )
                    .await?;
                    let rec_opt = rows
                        .first()
                        .and_then(JointSummaryRecord::parse_from_summary_row);
                    let mut details =
                        load_materialized_details_tx(&mut tx, std::slice::from_ref(&k)).await?;
                    let det_opt = details.remove(&k);

                    let surr_opt = if rec_opt.is_none() || det_opt.is_none() {
                        Some(
                            fetch_surrogate_source_tx(
                                &mut tx,
                                db_path_ref,
                                pre_wal,
                                &publish_seq,
                                cache,
                            )
                            .await,
                        )
                    } else {
                        None
                    };
                    tx.commit().await?;
                    Ok(Some((pre_wal, publish_seq, trust_cqr, rec_opt, det_opt, surr_opt)))
                }
            })
            .await?
    else {
        return Err(LabdError::NotFound(format!(
            "rules dataset unavailable for `{key}`"
        )));
    };

    let engine_opt = match surr_opt {
        Some(surr_src) => {
            let stable_wal = (pre_wal == Some(post_wal)).then_some(post_wal);
            resolve_surrogate_source(surr_src, &db_path, stable_wal, &publish_seq, cache)
                .await
                .ok()
        }
        None => None,
    };

    let key_for_block = key.to_owned();
    tokio::task::spawn_blocking(move || -> LabdResult<AppliedTargetOverridesWire> {
        let (mut record, mut detail) = match (rec_opt, det_opt) {
            (Some(mut r), Some(d)) => {
                enrich_summary_record_with_cqr(&mut r, cqr_model.as_deref(), trust_cqr);
                (r, Some(d))
            }
            (Some(mut r), None) => {
                enrich_summary_record_with_cqr(&mut r, cqr_model.as_deref(), trust_cqr);
                let det = engine_opt.as_deref().and_then(|eng| {
                    synthesize_unmaterialized_config_typed(
                        &key_for_block,
                        eng,
                        cqr_model.as_deref(),
                        true,
                    )
                    .and_then(|(_, d)| d)
                });
                (r, det)
            }
            (None, _) => {
                let Some(engine) = engine_opt.as_deref() else {
                    return Err(LabdError::NotFound(format!(
                        "ruleset `{key_for_block}` not found"
                    )));
                };
                let Some((r, d)) = synthesize_unmaterialized_config_typed(
                    &key_for_block,
                    engine,
                    cqr_model.as_deref(),
                    true,
                ) else {
                    return Err(LabdError::NotFound(format!(
                        "ruleset `{key_for_block}` could not be synthesized"
                    )));
                };
                (r, d)
            }
        };

        if let Some(det) = detail.as_mut() {
            enrich_detail_curves(&key_for_block, det);
        }
        let _ = &mut record;
        Ok(apply_target_overrides_pure(
            &record,
            detail.as_ref(),
            &overrides,
        ))
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("target override task failed: {e}")))?
}
