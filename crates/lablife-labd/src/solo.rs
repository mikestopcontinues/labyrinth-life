//! Solo (1P) SQLite dataset loader (`solo-*.sqlite`), cross-wave convergence builder,
//! rules report loader, and fingerprint helper.

use crate::config::{
    LabdConfig, mtime_to_ms_iso, read_json_with_stat, safe_resolve, stat_sqlite_with_wal,
};
use crate::error::LabdResult;
use crate::solo_overlay::{
    extract_common_solo_chips, load_solo_audience_overlay, solo_calibration_candidate_paths,
};
use serde_json::{Map, Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::collections::{BTreeMap, HashMap, HashSet};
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

const SOLO_CONVERGENCE_WAVES: &[(&str, &str)] = &[
    ("phase1", "P1"),
    ("phase15", "P1.5"),
    ("wave2", "W2"),
    ("wave25", "W2.5"),
    ("phase2", "v5 AZ"),
    ("wave3", "W3"),
    ("wave35", "W3.5"),
    ("v6", "v6 AZ"),
    ("wave4", "W4"),
    ("wave45", "W4.5"),
    ("wave5", "W5"),
    ("wave55", "W5.5"),
    ("v7", "v7 AZ"),
];

const TIER_ORDER: &[&str] = &[
    "rnd", "grd", "clb32", "exp128", "pol", "az", "orc128", "orc384", "az_orc",
];

fn is_oracle_tier(tier: &str) -> bool {
    matches!(tier, "az_orc" | "orc128" | "orc384")
}

fn pick_primary_tier(tiers: &[(String, f64, Value)]) -> Option<&(String, f64, Value)> {
    let imperfect: Vec<&(String, f64, Value)> =
        tiers.iter().filter(|(t, _, _)| !is_oracle_tier(t)).collect();
    for preferred in ["az", "pol", "exp128", "clb32"] {
        if let Some(hit) = imperfect.iter().find(|(t, _, _)| t == preferred) {
            return Some(*hit);
        }
    }
    imperfect.last().copied().or_else(|| tiers.last())
}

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
    for (tag, path) in solo_calibration_candidate_paths(cfg) {
        if let Ok(meta) = std::fs::metadata(&path)
            && meta.is_file()
        {
            let (ms, _) = mtime_to_ms_iso(&meta);
            parts.push(format!("{tag}:{}:{ms}", meta.len()));
            break;
        }
    }
    if let Some(p) = safe_resolve(&cfg.data_dir, SOLO_RULES_REPORT_FILENAME)
        && let Ok(meta) = std::fs::metadata(&p)
        && meta.is_file()
    {
        let (ms, _) = mtime_to_ms_iso(&meta);
        parts.push(format!("rules:{}:{ms}", meta.len()));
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

struct BestArchRow {
    config_id: String,
    label: String,
    total: f64,
    sk: f64,
    dr: f64,
    tn: f64,
    ae: f64,
    sf: f64,
    mn: f64,
}

async fn load_single_wave_convergence(
    wave_key: &str,
    wave_label: &str,
    db_path: &Path,
    wave_best_bgg: &HashMap<String, HashMap<String, f64>>,
) -> LabdResult<HashMap<String, Value>> {
    let pool = open_ro(db_path).await?;
    let run_row = sqlx::query(
        "SELECT run_id, games_per_tier FROM solo_runs ORDER BY started_at DESC LIMIT 1",
    )
    .fetch_optional(&pool)
    .await?;

    let (run_id, games_per_tier) = match run_row {
        Some(r) => (
            r.try_get::<String, _>("run_id").ok(),
            r.try_get::<i64, _>("games_per_tier").unwrap_or(0),
        ),
        None => (None, 0),
    };

    let score_sql = format!(
        "SELECT c.config_id, c.archetype, c.label, c.is_control, \
         s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn \
         FROM solo_configs c JOIN solo_scores s ON s.config_id = c.config_id \
         {} ORDER BY s.total DESC, c.config_id ASC",
        if run_id.is_some() {
            "WHERE s.run_id = ?"
        } else {
            ""
        }
    );
    let mut sq = sqlx::query(&score_sql);
    if let Some(ref rid) = run_id {
        sq = sq.bind(rid);
    }
    let score_rows = sq.fetch_all(&pool).await?;

    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut best_by_arch: HashMap<String, BestArchRow> = HashMap::new();
    for r in &score_rows {
        let Ok(arch) = r.try_get::<String, _>("archetype") else {
            continue;
        };
        *counts.entry(arch.clone()).or_insert(0) += 1;
        if r.try_get::<i64, _>("is_control").unwrap_or(0) != 0 {
            continue;
        }
        let Ok(total) = r.try_get::<f64, _>("total") else {
            continue;
        };
        let replace = best_by_arch
            .get(&arch)
            .is_none_or(|prev| total > prev.total);
        if replace {
            best_by_arch.insert(
                arch,
                BestArchRow {
                    config_id: r.try_get("config_id")?,
                    label: r.try_get("label")?,
                    total,
                    sk: r.try_get("sk")?,
                    dr: r.try_get("dr")?,
                    tn: r.try_get("tn")?,
                    ae: r.try_get("ae")?,
                    sf: r.try_get("sf")?,
                    mn: r.try_get("mn")?,
                },
            );
        }
    }

    let mut out = HashMap::new();
    for (arch, best) in best_by_arch {
        let eval_sql = if run_id.is_some() {
            "SELECT agent_tier, win_rate, mode_metrics_json FROM solo_evaluations WHERE run_id = ? AND config_id = ?"
        } else {
            "SELECT agent_tier, win_rate, mode_metrics_json FROM solo_evaluations WHERE config_id = ?"
        };
        let mut eq = sqlx::query(eval_sql);
        if let Some(ref rid) = run_id {
            eq = eq.bind(rid);
        }
        eq = eq.bind(&best.config_id);
        let eval_rows = eq.fetch_all(&pool).await.unwrap_or_default();

        let mut tiers: Vec<(String, f64, Value)> = Vec::new();
        let mut has_neural = false;
        for er in &eval_rows {
            let Ok(tier) = er.try_get::<String, _>("agent_tier") else {
                continue;
            };
            let Ok(win_rate) = er.try_get::<f64, _>("win_rate") else {
                continue;
            };
            if tier == "az" || tier == "pol" {
                has_neural = true;
            }
            let mm: Value = er
                .try_get::<String, _>("mode_metrics_json")
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| json!({}));
            tiers.push((tier, win_rate, mm));
        }
        tiers.sort_by_key(|(t, _, _)| {
            TIER_ORDER
                .iter()
                .position(|&x| x == t)
                .unwrap_or(TIER_ORDER.len())
        });
        let primary = pick_primary_tier(&tiers);
        let primary_win = primary.map(|(_, wr, _)| *wr);
        let vlap = primary.and_then(|(_, _, mm)| {
            mm.get("victory_lap_frac").and_then(Value::as_f64)
        });
        let best_bgg = wave_best_bgg
            .get(&arch)
            .and_then(|m| m.get(wave_key))
            .copied();

        out.insert(
            arch.clone(),
            json!({
                "waveKey": wave_key,
                "waveLabel": wave_label,
                "evalFamily": if has_neural { "neural" } else { "cpu" },
                "gamesPerTier": games_per_tier,
                "configCount": counts.get(&arch).copied().unwrap_or(0),
                "bestConfigLabel": best.label,
                "bestTotal": best.total,
                "bestBgg": best_bgg,
                "sk": best.sk,
                "dr": best.dr,
                "tn": best.tn,
                "ae": best.ae,
                "sf": best.sf,
                "mn": best.mn,
                "primaryWinRate": primary_win,
                "victoryLapFrac": vlap,
            }),
        );
    }

    pool.close().await;
    Ok(out)
}

async fn load_convergence_by_archetype(
    found: &[(&'static str, &'static str, &'static str, PathBuf)],
    wave_best_bgg: &HashMap<String, HashMap<String, f64>>,
) -> Value {
    let by_key: HashMap<&str, &Path> = found.iter().map(|(k, _, _, p)| (*k, p.as_path())).collect();
    let mut grouped: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for &(wave_key, wave_label) in SOLO_CONVERGENCE_WAVES {
        let Some(&db_path) = by_key.get(wave_key) else {
            continue;
        };
        match load_single_wave_convergence(wave_key, wave_label, db_path, wave_best_bgg).await {
            Ok(wave_map) => {
                for (arch, pt) in wave_map {
                    grouped.entry(arch).or_default().push(pt);
                }
            }
            Err(err) => {
                tracing::warn!(
                    wave = wave_key,
                    path = %db_path.display(),
                    error = %err,
                    "failed loading solo wave convergence summary"
                );
            }
        }
    }
    let out: Map<String, Value> = grouped
        .into_iter()
        .map(|(k, v)| (k, Value::Array(v)))
        .collect();
    Value::Object(out)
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
    let overlay = load_solo_audience_overlay(cfg);
    let convergence = load_convergence_by_archetype(&found, &overlay.wave_best_bgg).await;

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
            "audienceStudyLabel": overlay.study_label,
            "audienceByArchetype": overlay.by_archetype,
            "audienceByVariant": overlay.by_variant,
            "audienceCalibration": overlay.calibration,
            "convergenceByArchetype": convergence,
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
        let cfg_json: String = r.try_get("config_json").unwrap_or_default();
        let common_axes = extract_common_solo_chips(&cfg_json);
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
            "commonAxes": common_axes,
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
        "audienceStudyLabel": overlay.study_label,
        "audienceByArchetype": overlay.by_archetype,
        "audienceByVariant": overlay.by_variant,
        "audienceCalibration": overlay.calibration,
        "convergenceByArchetype": convergence,
        "rulesReport": rules_report,
    }))
}
