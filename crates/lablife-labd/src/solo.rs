//! Solo (1P) SQLite dataset loader (`solo-*.sqlite`), batched cross-wave convergence builder,
//! rules report loader, and stat-validated caching.

use crate::cache::{LabdCache, read_json_value_blocking, stat_sqlite_wal};
use crate::config::{
    LabdConfig, mtime_to_ms_iso, read_json_with_stat, safe_resolve, stat_sqlite_with_wal,
};
use crate::error::LabdResult;
use crate::solo_overlay::{
    extract_common_solo_chips, load_solo_audience_overlay_cached, solo_calibration_candidate_paths,
};
use axum::body::Bytes;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::Row;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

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

pub use crate::solo_overlay_types::{SoloDatasetDbSnap, WaveArchRaw};

fn parse_json_col(r: &sqlx::sqlite::SqliteRow, col: &str, fallback: Value) -> Value {
    r.try_get::<String, _>(col)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(fallback)
}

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

pub async fn load_solo_rules_report_arc_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
) -> Option<Arc<Value>> {
    let p = safe_resolve(&cfg.data_dir, SOLO_RULES_REPORT_FILENAME)?;
    cache
        .json_files
        .get_or_load_path(&p, read_json_value_blocking)
        .await
        .map(|(v, _)| v)
}

pub async fn load_solo_rules_report_cached(cfg: &LabdConfig, cache: &LabdCache) -> Option<Value> {
    load_solo_rules_report_arc_cached(cfg, cache)
        .await
        .map(|v| (*v).clone())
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

async fn load_single_wave_convergence_raw(
    db_path: &Path,
    cache: &LabdCache,
) -> LabdResult<Arc<HashMap<String, WaveArchRaw>>> {
    let Some((wal_stamp, _)) = stat_sqlite_wal(db_path) else {
        return Ok(Arc::new(HashMap::new()));
    };
    if let Some(hit) = cache.get_solo_wave(db_path, wal_stamp) {
        return Ok(hit);
    }

    let Some((cached_pool, wal_stamp, _, ())) = cache
        .pools
        .open_consistent(db_path, 2, |_| async { Ok(()) })
        .await?
    else {
        return Ok(Arc::new(HashMap::new()));
    };
    if let Some(hit) = cache.get_solo_wave(db_path, wal_stamp) {
        return Ok(hit);
    }
    let pool = &cached_pool.pool;
    let run_row = sqlx::query(
        "SELECT run_id, games_per_tier FROM solo_runs ORDER BY started_at DESC LIMIT 1",
    )
    .fetch_optional(pool)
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
    let score_rows = sq.fetch_all(pool).await?;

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

    // Batched single query replacing the N+1 per-archetype `solo_evaluations` queries.
    let best_ids: Vec<&str> = best_by_arch
        .values()
        .map(|b| b.config_id.as_str())
        .collect();
    let mut evals_by_cfg: HashMap<String, Vec<(String, f64, Value)>> = HashMap::new();
    if !best_ids.is_empty() {
        let placeholders = vec!["?"; best_ids.len()].join(",");
        let eval_sql = if run_id.is_some() {
            format!(
                "SELECT config_id, agent_tier, win_rate, mode_metrics_json \
                 FROM solo_evaluations WHERE run_id = ? AND config_id IN ({placeholders})"
            )
        } else {
            format!(
                "SELECT config_id, agent_tier, win_rate, mode_metrics_json \
                 FROM solo_evaluations WHERE config_id IN ({placeholders})"
            )
        };
        let mut eq = sqlx::query(&eval_sql);
        if let Some(ref rid) = run_id {
            eq = eq.bind(rid);
        }
        for cid in &best_ids {
            eq = eq.bind(*cid);
        }
        let eval_rows = eq.fetch_all(pool).await.unwrap_or_default();
        for er in &eval_rows {
            let Ok(cid) = er.try_get::<String, _>("config_id") else {
                continue;
            };
            let Ok(tier) = er.try_get::<String, _>("agent_tier") else {
                continue;
            };
            let Ok(win_rate) = er.try_get::<f64, _>("win_rate") else {
                continue;
            };
            let mm = parse_json_col(er, "mode_metrics_json", json!({}));
            evals_by_cfg.entry(cid).or_default().push((tier, win_rate, mm));
        }
    }

    let mut out = HashMap::with_capacity(best_by_arch.len());
    for (arch, best) in best_by_arch {
        let mut tiers = evals_by_cfg.remove(&best.config_id).unwrap_or_default();
        let has_neural = tiers.iter().any(|(t, _, _)| t == "az" || t == "pol");
        tiers.sort_by_key(|(t, _, _)| TIER_ORDER.iter().position(|&x| x == t).unwrap_or(TIER_ORDER.len()));
        let primary = pick_primary_tier(&tiers);
        out.insert(
            arch.clone(),
            WaveArchRaw {
                eval_family: if has_neural { "neural" } else { "cpu" },
                games_per_tier,
                config_count: counts.get(&arch).copied().unwrap_or(0),
                best_config_label: best.label,
                best_total: best.total,
                sk: best.sk, dr: best.dr, tn: best.tn, ae: best.ae, sf: best.sf, mn: best.mn,
                primary_win_rate: primary.map(|(_, wr, _)| *wr),
                victory_lap_frac: primary.and_then(|(_, _, mm)| mm.get("victory_lap_frac").and_then(Value::as_f64)),
            },
        );
    }

    let arc = Arc::new(out);
    cache.set_solo_wave(db_path.to_path_buf(), wal_stamp, Arc::clone(&arc));
    Ok(arc)
}

async fn load_convergence_by_archetype(
    found: &[(&'static str, &'static str, &'static str, PathBuf)],
    wave_best_bgg: &HashMap<String, HashMap<String, f64>>,
    cache: &LabdCache,
) -> Value {
    let by_key: HashMap<&str, &Path> = found.iter().map(|(k, _, _, p)| (*k, p.as_path())).collect();
    let mut grouped: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for &(wave_key, wave_label) in SOLO_CONVERGENCE_WAVES {
        let Some(&db_path) = by_key.get(wave_key) else {
            continue;
        };
        match load_single_wave_convergence_raw(db_path, cache).await {
            Ok(wave_map) => {
                for (arch, pt) in wave_map.iter() {
                    let best_bgg = wave_best_bgg
                        .get(arch)
                        .and_then(|m| m.get(wave_key))
                        .copied();
                    grouped.entry(arch.clone()).or_default().push(json!({
                        "waveKey": wave_key,
                        "waveLabel": wave_label,
                        "evalFamily": pt.eval_family,
                        "gamesPerTier": pt.games_per_tier,
                        "configCount": pt.config_count,
                        "bestConfigLabel": pt.best_config_label,
                        "bestTotal": pt.best_total,
                        "bestBgg": best_bgg,
                        "sk": pt.sk,
                        "dr": pt.dr,
                        "tn": pt.tn,
                        "ae": pt.ae,
                        "sf": pt.sf,
                        "mn": pt.mn,
                        "primaryWinRate": pt.primary_win_rate,
                        "victoryLapFrac": pt.victory_lap_frac,
                    }));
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

async fn load_solo_dataset_db_snap(
    db_path: &Path,
    cache: &LabdCache,
) -> LabdResult<Arc<SoloDatasetDbSnap>> {
    let empty = || {
        Arc::new(SoloDatasetDbSnap {
            updated_at: None,
            run: None,
            configs: Vec::new(),
            ablations: Vec::new(),
        })
    };
    let Some((wal_stamp, _)) = stat_sqlite_wal(db_path) else {
        return Ok(empty());
    };
    if let Some(hit) = cache.get_solo_dataset(db_path, wal_stamp) {
        return Ok(hit);
    }

    let Some((cached_pool, wal_stamp, mtime_iso, ())) = cache
        .pools
        .open_consistent(db_path, 2, |_| async { Ok(()) })
        .await?
    else {
        return Ok(empty());
    };
    if let Some(hit) = cache.get_solo_dataset(db_path, wal_stamp) {
        return Ok(hit);
    }
    let pool = &cached_pool.pool;

    let run_row = sqlx::query(
        "SELECT run_id, started_at, git_sha, host, games_per_tier, notes \
         FROM solo_runs ORDER BY started_at DESC LIMIT 1",
    )
    .fetch_optional(pool)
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

    let rotary_sel = if cached_pool.caps.has_pure_rotary_rate() {
        "pure_rotary_rate"
    } else {
        "0.0 AS pure_rotary_rate"
    };
    let stall_sel = if cached_pool.caps.has_stall_rotary_rate() {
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
        if target_run_id.is_some() { " WHERE run_id = ?" } else { "" }
    );
    let mut eq = sqlx::query(&eval_sql);
    if let Some(ref rid) = target_run_id {
        eq = eq.bind(rid);
    }
    let eval_rows = eq.fetch_all(pool).await?;
    let mut evals_by_cfg: HashMap<String, Vec<Value>> = HashMap::new();
    for r in &eval_rows {
        let cid: String = r.try_get("config_id")?;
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
            "defeatReasons": parse_json_col(r, "defeat_reasons_json", json!({})),
            "powerOffered": parse_json_col(r, "power_offered_json", json!([])),
            "powerPicked": parse_json_col(r, "power_picked_json", json!([])),
            "modeMetrics": parse_json_col(r, "mode_metrics_json", json!({})),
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
    let score_rows = sq.fetch_all(pool).await?;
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
    let ab_rows = aq.fetch_all(pool).await.unwrap_or_default();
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

    let snap = Arc::new(SoloDatasetDbSnap {
        updated_at: Some(mtime_iso),
        run: run_json,
        configs,
        ablations,
    });
    cache.set_solo_dataset(db_path.to_path_buf(), wal_stamp, Arc::clone(&snap));
    Ok(snap)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SoloDatasetWire<'a> {
    ready: bool,
    dataset: &'a str,
    available_datasets: &'a [&'static str],
    dataset_labels: Map<String, Value>,
    source_file: &'static str,
    updated_at: Option<&'a str>,
    run: Option<&'a Value>,
    configs: &'a [Value],
    ablations: &'a [Value],
    audience_study_label: Option<&'a str>,
    audience_by_archetype: &'a Value,
    audience_by_variant: &'a Value,
    audience_calibration: &'a Value,
    convergence_by_archetype: Value,
    rules_report: Option<&'a Value>,
}

/// `GET /api/solo?dataset=<key>` returning zero-clone serialized JSON `Bytes` backed by `LabdCache`.
pub async fn load_solo_dataset_bytes_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    requested: Option<&str>,
) -> LabdResult<Bytes> {
    let found = resolve_solo_dbs(cfg);
    let available: Vec<&'static str> = found.iter().map(|(k, _, _, _)| *k).collect();
    let labels: Map<String, Value> = found
        .iter()
        .map(|&(k, _, l, _)| (k.to_owned(), Value::from(l)))
        .collect();
    let rules_report = load_solo_rules_report_arc_cached(cfg, cache).await;
    let overlay = load_solo_audience_overlay_cached(cfg, cache).await;
    let convergence = load_convergence_by_archetype(&found, &overlay.wave_best_bgg, cache).await;

    let chosen = requested
        .and_then(|req| found.iter().find(|(k, _, _, _)| *k == req))
        .or_else(|| found.first());
    let (ds_key, filename, db_snap) = match chosen {
        Some(&(k, f, _, ref p)) => (k, f, Some(load_solo_dataset_db_snap(p, cache).await?)),
        None => (requested.unwrap_or("phase2"), "solo-phase2.sqlite", None),
    };
    let configs = db_snap.as_ref().map_or(&[][..], |s| s.configs.as_slice());
    let ablations = db_snap.as_ref().map_or(&[][..], |s| s.ablations.as_slice());
    let wire = SoloDatasetWire {
        ready: !configs.is_empty(),
        dataset: ds_key,
        available_datasets: &available,
        dataset_labels: labels,
        source_file: filename,
        updated_at: db_snap.as_ref().and_then(|s| s.updated_at.as_deref()),
        run: db_snap.as_ref().and_then(|s| s.run.as_ref()),
        configs,
        ablations,
        audience_study_label: overlay.study_label.as_deref(),
        audience_by_archetype: &overlay.by_archetype,
        audience_by_variant: &overlay.by_variant,
        audience_calibration: &overlay.calibration,
        convergence_by_archetype: convergence,
        rules_report: rules_report.as_deref(),
    };
    Ok(Bytes::from(serde_json::to_vec(&wire)?))
}

/// `GET /api/solo?dataset=<key>` backed by `PoolCache`, `StatFileCache`, and per-wave caching.
pub async fn load_solo_dataset_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    requested: Option<&str>,
) -> LabdResult<Value> {
    let bytes = load_solo_dataset_bytes_cached(cfg, cache, requested).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// `GET /api/solo?dataset=<key>` (standalone uncached helper for unit tests).
pub async fn load_solo_dataset(cfg: &LabdConfig, requested: Option<&str>) -> LabdResult<Value> {
    load_solo_dataset_cached(cfg, &LabdCache::new(), requested).await
}
