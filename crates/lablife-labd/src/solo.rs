//! Solo (1P) SQLite dataset loader (`solo-*.sqlite`), rules report loader, and fingerprint helper.

use crate::config::{LabdConfig, read_json_with_stat, safe_resolve, stat_sqlite_with_wal};
use crate::error::LabdResult;
use serde_json::{Map, Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const SOLO_RULES_REPORT_FILENAME: &str = "solo-rules-report.json";

const SOLO_DATASETS: &[(&str, &str, &str)] = &[
    ("v7", "solo-v7-final.sqlite", "Wave 5 Final · solo-v7 AZ"),
    ("wave55", "solo-wave55.sqlite", "Wave 5.5 · Centering"),
    ("wave5", "solo-wave5.sqlite", "Wave 5 · 8.00+"),
    ("wave45", "solo-wave45.sqlite", "Wave 4.5 · Stacked"),
    ("wave4", "solo-wave4.sqlite", "Wave 4 · Breakthroughs"),
    ("v6", "solo-v6-final.sqlite", "Wave 3.5 Final · solo-v6 AZ"),
    ("wave35", "solo-wave35.sqlite", "Wave 3.5 · Zero-BFS"),
    ("wave3", "solo-wave3.sqlite", "Wave 3 · Unified"),
    ("phase2", "solo-phase2.sqlite", "Phase 2 · AlphaZero"),
    ("wave25", "solo-wave25.sqlite", "Wave 2.5 · Refined"),
    ("wave2", "solo-wave2.sqlite", "Wave 2 · Enhanced"),
    ("phase15", "solo-phase15.sqlite", "Phase 1.5 · Ablated"),
    ("phase1", "solo-phase1.sqlite", "Phase 1 · Calibrated"),
    ("phase0", "solo-sweep.sqlite", "Sweep · solo-sweep.sqlite"),
];

const TIER_ORDER: &[&str] = &[
    "rnd", "grd", "clb32", "exp128", "pol", "az", "orc128", "orc384", "az_orc",
];

fn resolve_solo_dbs(cfg: &LabdConfig) -> Vec<(&'static str, &'static str, &'static str, PathBuf)> {
    let dirs = [&cfg.data_dir, &cfg.solo_dir];
    let mut out = Vec::new();
    for &(key, file, label) in SOLO_DATASETS {
        for dir in dirs {
            if let Some(p) = safe_resolve(dir, file)
                && p.exists()
            {
                out.push((key, file, label, p));
                break;
            }
        }
    }
    out
}

#[must_use]
pub fn load_solo_rules_report(cfg: &LabdConfig) -> Option<Value> {
    let p = safe_resolve(&cfg.data_dir, SOLO_RULES_REPORT_FILENAME)?;
    read_json_with_stat(&p).map(|(v, _, _)| v)
}

#[must_use]
pub fn get_solo_fingerprint(cfg: &LabdConfig) -> String {
    let mut parts = Vec::new();
    for (key, _, _, path) in resolve_solo_dbs(cfg) {
        if let Some((sz, ms, _)) = stat_sqlite_with_wal(&path) {
            parts.push(format!("s/{key}:{sz}:{ms}"));
        }
    }
    if parts.is_empty() {
        "empty".to_owned()
    } else {
        parts.join("|")
    }
}

async fn open_ro(db_path: &Path) -> LabdResult<SqlitePool> {
    let opts = SqliteConnectOptions::new()
        .filename(db_path)
        .read_only(true)
        .busy_timeout(Duration::from_millis(5000))
        .pragma("query_only", "ON");
    Ok(SqlitePoolOptions::new()
        .max_connections(2)
        .connect_with(opts)
        .await?)
}

fn load_solo_audience_overlay(cfg: &LabdConfig) -> (Option<String>, Value, Value, Value) {
    for rel in [
        "audience/solo-cqr-v3-calibration.json",
        "audience/solo-cqr-v2-calibration.json",
        "audience/solo_phase15_bgg_study.json",
    ] {
        if let Some(p) = safe_resolve(&cfg.data_dir, rel)
            && let Some((doc, _, _)) = read_json_with_stat(&p)
        {
            let label = doc
                .get("studyId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            return (
                label,
                doc.get("byArchetype").cloned().unwrap_or_else(|| json!({})),
                doc.get("byVariant").cloned().unwrap_or_else(|| json!({})),
                doc.get("calibration").cloned().unwrap_or(Value::Null),
            );
        }
    }
    (None, json!({}), json!({}), Value::Null)
}

/// `GET /api/solo?dataset=<key>`
pub async fn load_solo_dataset(cfg: &LabdConfig, requested: Option<&str>) -> LabdResult<Value> {
    let found = resolve_solo_dbs(cfg);
    let available: Vec<&str> = found.iter().map(|(k, _, _, _)| *k).collect();
    let mut labels = Map::new();
    for &(k, _, l, _) in &found {
        labels.insert(k.to_owned(), Value::from(l));
    }
    let rules_report = load_solo_rules_report(cfg);
    let (study_label, by_arch, by_var, cal) = load_solo_audience_overlay(cfg);

    let chosen = requested
        .and_then(|req| found.iter().find(|(k, _, _, _)| *k == req))
        .or_else(|| found.first());

    let Some(&(ds_key, filename, _, ref db_path)) = chosen else {
        return Ok(json!({
            "ready": false,
            "dataset": requested.unwrap_or("phase2"),
            "availableDatasets": available,
            "datasetLabels": Value::Object(labels),
            "sourceFile": "solo-phase2.sqlite",
            "updatedAt": null,
            "run": null,
            "configs": [],
            "ablations": [],
            "audienceStudyLabel": study_label,
            "audienceByArchetype": by_arch,
            "audienceByVariant": by_var,
            "audienceCalibration": cal,
            "convergenceByArchetype": {},
            "rulesReport": rules_report,
        }));
    };

    let updated_at = stat_sqlite_with_wal(db_path).map(|(_, _, iso)| iso);
    let pool = open_ro(db_path).await?;

    let run_row = sqlx::query(
        "SELECT run_id, started_at, git_sha, host, games_per_tier, notes \
         FROM solo_runs ORDER BY started_at DESC LIMIT 1",
    )
    .fetch_optional(&pool)
    .await?;

    let (run_json, target_run_id) = if let Some(r) = run_row {
        let rid: String = r.try_get("run_id")?;
        let obj = json!({
            "runId": rid,
            "startedAt": r.try_get::<String, _>("started_at")?,
            "gitSha": r.try_get::<String, _>("git_sha")?,
            "host": r.try_get::<String, _>("host")?,
            "gamesPerTier": r.try_get::<i64, _>("games_per_tier")?,
            "notes": r.try_get::<String, _>("notes")?,
        });
        (Some(obj), Some(rid))
    } else {
        (None, None)
    };

    let eval_cols: HashSet<String> = sqlx::query("PRAGMA table_info(solo_evaluations)")
        .fetch_all(&pool)
        .await?
        .iter()
        .filter_map(|r| r.try_get::<String, _>("name").ok())
        .collect();
    let rotary_sel = if eval_cols.contains("pure_rotary_rate") {
        "pure_rotary_rate"
    } else {
        "0.0 AS pure_rotary_rate"
    };
    let stall_sel = if eval_cols.contains("stall_rotary_rate") {
        "stall_rotary_rate"
    } else {
        "NULL AS stall_rotary_rate"
    };

    let eval_sql = format!(
        "SELECT config_id, agent_tier, num_games, win_rate, avg_turns, avg_progress_norm, \
         zero_exit_rate, {rotary_sel}, {stall_sel}, unique_coord_ratio, \
         charm_cmd_pick_rate, charm_cmd_offer_rate, sanctuary_use_rate, \
         clutch_rate, walking_dead_frac, avg_q_gap, avg_max_no_progress, \
         min_power_pick_rate, defeat_reasons_json, power_offered_json, power_picked_json, mode_metrics_json \
         FROM solo_evaluations{}",
        if target_run_id.is_some() {
            " WHERE run_id = ?"
        } else {
            ""
        }
    );
    let mut eq = sqlx::query(&eval_sql);
    if let Some(ref rid) = target_run_id {
        eq = eq.bind(rid);
    }
    let eval_rows = eq.fetch_all(&pool).await?;
    let mut evals_by_cfg: HashMap<String, Vec<Value>> = HashMap::new();
    for r in &eval_rows {
        let cid: String = r.try_get("config_id")?;
        let def_r: Value = r
            .try_get::<String, _>("defeat_reasons_json")
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!({}));
        let p_off: Value = r
            .try_get::<String, _>("power_offered_json")
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!([]));
        let p_pick: Value = r
            .try_get::<String, _>("power_picked_json")
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!([]));
        let mm: Value = r
            .try_get::<String, _>("mode_metrics_json")
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!({}));
        evals_by_cfg.entry(cid).or_default().push(json!({
            "agentTier": r.try_get::<String, _>("agent_tier")?,
            "numGames": r.try_get::<i64, _>("num_games")?,
            "winRate": r.try_get::<f64, _>("win_rate")?,
            "avgTurns": r.try_get::<f64, _>("avg_turns")?,
            "avgProgressNorm": r.try_get::<f64, _>("avg_progress_norm")?,
            "zeroExitRate": r.try_get::<f64, _>("zero_exit_rate")?,
            "pureRotaryRate": r.try_get::<f64, _>("pure_rotary_rate").unwrap_or(0.0),
            "stallRotaryRate": r.try_get::<Option<f64>, _>("stall_rotary_rate").ok().flatten(),
            "uniqueCoordRatio": r.try_get::<f64, _>("unique_coord_ratio")?,
            "charmCmdPickRate": r.try_get::<f64, _>("charm_cmd_pick_rate")?,
            "charmCmdOfferRate": r.try_get::<f64, _>("charm_cmd_offer_rate")?,
            "sanctuaryUseRate": r.try_get::<f64, _>("sanctuary_use_rate")?,
            "clutchRate": r.try_get::<f64, _>("clutch_rate")?,
            "walkingDeadFrac": r.try_get::<f64, _>("walking_dead_frac")?,
            "avgQGap": r.try_get::<f64, _>("avg_q_gap")?,
            "avgMaxNoProgress": r.try_get::<f64, _>("avg_max_no_progress")?,
            "minPowerPickRate": r.try_get::<f64, _>("min_power_pick_rate")?,
            "defeatReasons": def_r,
            "powerOffered": p_off,
            "powerPicked": p_pick,
            "modeMetrics": mm,
        }));
    }

    let score_sql = format!(
        "SELECT c.config_id, c.archetype, c.label, c.is_control, c.config_json, \
         s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn, s.pass_phase0, s.notes \
         FROM solo_configs c JOIN solo_scores s ON s.config_id = c.config_id \
         {} ORDER BY s.total DESC, c.config_id ASC",
        if target_run_id.is_some() {
            "WHERE s.run_id = ?"
        } else {
            ""
        }
    );
    let mut sq = sqlx::query(&score_sql);
    if let Some(ref rid) = target_run_id {
        sq = sq.bind(rid);
    }
    let score_rows = sq.fetch_all(&pool).await?;
    let mut configs = Vec::with_capacity(score_rows.len());
    for r in &score_rows {
        let cid: String = r.try_get("config_id")?;
        let mut tiers = evals_by_cfg.remove(&cid).unwrap_or_default();
        tiers.sort_by_key(|t| {
            let k = t.get("agentTier").and_then(Value::as_str).unwrap_or("");
            TIER_ORDER
                .iter()
                .position(|&x| x == k)
                .unwrap_or(TIER_ORDER.len())
        });
        configs.push(json!({
            "configId": cid,
            "archetype": r.try_get::<String, _>("archetype")?,
            "label": r.try_get::<String, _>("label")?,
            "isControl": r.try_get::<i64, _>("is_control")? != 0,
            "commonAxes": [],
            "score": {
                "total": r.try_get::<f64, _>("total")?,
                "sk": r.try_get::<f64, _>("sk")?,
                "dr": r.try_get::<f64, _>("dr")?,
                "tn": r.try_get::<f64, _>("tn")?,
                "ae": r.try_get::<f64, _>("ae")?,
                "sf": r.try_get::<f64, _>("sf")?,
                "mn": r.try_get::<f64, _>("mn")?,
                "passPhase0": r.try_get::<i64, _>("pass_phase0")? != 0,
                "notes": r.try_get::<String, _>("notes")?,
            },
            "tiers": tiers,
        }));
    }

    let ab_sql = format!(
        "SELECT base_config_id, ablation_config_id, ablation_kind, win_rate_delta, \
         progress_delta, policy_jsd, num_seeds FROM solo_ablations{} ORDER BY policy_jsd DESC",
        if target_run_id.is_some() {
            " WHERE run_id = ?"
        } else {
            ""
        }
    );
    let mut aq = sqlx::query(&ab_sql);
    if let Some(ref rid) = target_run_id {
        aq = aq.bind(rid);
    }
    let ab_rows = aq.fetch_all(&pool).await.unwrap_or_default();
    let ablations: Vec<Value> = ab_rows
        .iter()
        .filter_map(|r| {
            Some(json!({
                "baseConfigId": r.try_get::<String, _>("base_config_id").ok()?,
                "ablationConfigId": r.try_get::<String, _>("ablation_config_id").ok()?,
                "ablationKind": r.try_get::<String, _>("ablation_kind").ok()?,
                "winRateDelta": r.try_get::<f64, _>("win_rate_delta").ok()?,
                "progressDelta": r.try_get::<f64, _>("progress_delta").ok()?,
                "policyJsd": r.try_get::<f64, _>("policy_jsd").ok()?,
                "numSeeds": r.try_get::<i64, _>("num_seeds").ok()?,
            }))
        })
        .collect();

    pool.close().await;

    Ok(json!({
        "ready": !configs.is_empty(),
        "dataset": ds_key,
        "availableDatasets": available,
        "datasetLabels": Value::Object(labels),
        "sourceFile": filename,
        "updatedAt": updated_at,
        "run": run_json,
        "configs": configs,
        "ablations": ablations,
        "audienceStudyLabel": study_label,
        "audienceByArchetype": by_arch,
        "audienceByVariant": by_var,
        "audienceCalibration": cal,
        "convergenceByArchetype": {},
        "rulesReport": rules_report,
    }))
}
