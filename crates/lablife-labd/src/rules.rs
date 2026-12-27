//! SQLite WAL sweep loader, rules scatter pool, lightweight meta header, on-demand config
//! details, and 1-edit tuner neighborhood endpoints backed by `lablife_lab` and `lablife_audience`.

use crate::cache::{
    CachedSqlitePool, LabdCache, RulesSnapshot, RulesSnapshotKey, SqliteSchemaCaps, SqliteWalStamp,
    SurrogateCacheKey, stat_sqlite_wal,
};
use crate::config::{LabdConfig, safe_resolve, stat_sqlite_with_wal};
use crate::error::{LabdError, LabdResult};
use crate::manifest::MP_SQLITE_FILENAME;
use crate::rules_keys::{
    compute_pareto_frontier_keys_typed, enumerate_active_one_edit_keys,
    select_ui_summary_records_typed,
};
use crate::rules_model::{
    AiSummaryWire, AudienceSummaryWire, BayesSummaryWire, JointConfigDetailRecord,
    JointSummaryRecord, RulesMetaHeader, TargetCurvePoint, parse_json_column_warn,
};
use crate::rules_synth::{enrich_summary_record_with_cqr, synthesize_unmaterialized_config_typed};
use axum::body::Bytes;
use lablife_audience::{BggCqrModelV3, RulesetAxes};
use lablife_lab::{OnDemandSurrogateEngine, SweepSqliteReader};
use serde_json::{Map, Value, json};
use sqlx::{Row, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

const MAX_UI_SUMMARY_RECORDS: usize = 5_000;
const MAX_CLIENT_SUMMARY_RECORDS: usize = 500;
const SUMMARY_SELECT_COLS: &str = "key, id, label, coherent, ok_all, joint_pareto_std, \
    joint_score, joint_score_5p, tags_json, axes_json, ai_json, audience_summary_json, bayes_json";

async fn read_sweep_meta_pool(pool: &SqlitePool) -> LabdResult<HashMap<String, String>> {
    let reader = SweepSqliteReader::from_pool(pool.clone());
    reader.read_meta().await.map_err(LabdError::Internal)
}

async fn read_publish_seq(pool: &SqlitePool) -> LabdResult<String> {
    let seq: Option<String> = sqlx::query_scalar("SELECT value FROM meta WHERE key = 'publishSeq'")
        .fetch_optional(pool)
        .await?;
    Ok(seq.unwrap_or_default())
}

async fn get_or_load_surrogate_cached(
    db_path: &Path,
    wal_stamp: SqliteWalStamp,
    publish_seq: &str,
    pool: &SqlitePool,
    cache: &LabdCache,
) -> anyhow::Result<Arc<OnDemandSurrogateEngine>> {
    let key = SurrogateCacheKey {
        db_path: db_path.to_path_buf(),
        wal_stamp,
        publish_seq: publish_seq.to_owned(),
    };
    if let Some(hit) = cache.get_surrogate(&key) {
        return Ok(hit);
    }
    let reader = SweepSqliteReader::from_pool(pool.clone());
    let feature_plan = reader.read_feature_plan().await?;
    let models = reader.read_surrogate_models().await?;
    let engine = tokio::task::spawn_blocking(move || {
        OnDemandSurrogateEngine::try_from_parts(feature_plan, models)
    })
    .await??;
    let arc = Arc::new(engine);
    cache.set_surrogate(key, Arc::clone(&arc));
    Ok(arc)
}

fn parse_summary_record(row: &sqlx::sqlite::SqliteRow) -> Option<JointSummaryRecord> {
    let key: String = row.try_get("key").ok()?;
    let id: String = row.try_get("id").ok()?;
    let label: String = row.try_get("label").ok()?;
    let coherent: i64 = row.try_get("coherent").ok()?;
    let ok_all: i64 = row.try_get("ok_all").ok()?;
    let joint_pareto_std: i64 = row.try_get("joint_pareto_std").ok()?;
    let joint_score: f64 = row.try_get("joint_score").ok()?;
    let joint_score_5p: f64 = row.try_get("joint_score_5p").ok()?;
    let tags_json: String = row.try_get("tags_json").ok()?;
    let axes_json: String = row.try_get("axes_json").ok()?;
    let ai_json: String = row.try_get("ai_json").ok()?;
    let aud_json: String = row.try_get("audience_summary_json").ok()?;
    let bayes_json: Option<String> = row.try_get("bayes_json").ok();

    let tags: Vec<String> =
        parse_json_column_warn(&key, "tags_json", &tags_json).unwrap_or_default();
    let axes: RulesetAxes = parse_json_column_warn(&key, "axes_json", &axes_json)?;
    let ai: AiSummaryWire = parse_json_column_warn(&key, "ai_json", &ai_json)?;
    let audience: AudienceSummaryWire =
        parse_json_column_warn(&key, "audience_summary_json", &aud_json)?;
    let bayes = bayes_json
        .filter(|s| !s.is_empty())
        .and_then(|s| parse_json_column_warn::<BayesSummaryWire>(&key, "bayes_json", &s));

    Some(JointSummaryRecord {
        key,
        id,
        label,
        tags,
        axes,
        coherent: coherent != 0,
        ok_all: ok_all != 0,
        ai,
        cell_count: 4,
        cells: Vec::new(),
        audience,
        joint_score,
        joint_score_5p,
        joint_pareto_std: joint_pareto_std != 0,
        bayes,
        extra: Map::new(),
    })
}

/// Reads only the SQLite `meta` table (`model`, `generatedAt`) via `PoolCache`.
pub async fn load_rules_meta_header_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
) -> LabdResult<RulesMetaHeader> {
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return Ok(RulesMetaHeader::default());
    };
    if stat_sqlite_with_wal(&db_path).is_none() {
        return Ok(RulesMetaHeader::default());
    }
    let cached = cache.pools.get_or_open(&db_path, 4).await?;
    let meta = read_sweep_meta_pool(&cached.pool).await?;
    Ok(RulesMetaHeader {
        model: meta.get("model").cloned(),
        generated_at: meta.get("generatedAt").cloned(),
    })
}

/// Reads only the SQLite `meta` table (`model`, `generatedAt`) without scanning `configs`.
pub async fn load_rules_meta_header(cfg: &LabdConfig) -> LabdResult<RulesMetaHeader> {
    load_rules_meta_header_cached(cfg, &LabdCache::new()).await
}

#[must_use]
pub fn should_trust_persisted_cqr<S: std::hash::BuildHasher>(
    meta: &HashMap<String, String, S>,
    cqr_model: Option<&BggCqrModelV3>,
) -> bool {
    let Some(m) = cqr_model else { return false };
    meta.get("cqrModelFingerprint")
        .is_some_and(|fp| fp == &m.fingerprint())
}

async fn query_target_curves(
    pool: &SqlitePool,
    caps: SqliteSchemaCaps,
    keys: &[String],
) -> LabdResult<HashMap<String, Vec<TargetCurvePoint>>> {
    let mut by_key: HashMap<String, Vec<TargetCurvePoint>> = HashMap::new();
    if keys.is_empty() || !caps.has_target_curves() {
        return Ok(by_key);
    }
    let p95_col = if caps.has_p95() { "p95" } else { "NULL AS p95" };
    let bgg_col = if caps.has_bgg_delta() {
        "bgg_delta"
    } else {
        "NULL AS bgg_delta"
    };
    let placeholders = vec!["?"; keys.len()].join(",");
    let sql = format!(
        "SELECT config_key, players, target, n, is_opt, pm, se, ci90_lo, ci90_hi, \
         turns, {p95_col}, sd_pct, skill, pacing, arc, fairness, loss_pct, p_ok, {bgg_col}, joint_p \
         FROM target_curves WHERE config_key IN ({placeholders}) ORDER BY config_key, players, target"
    );
    let mut q = sqlx::query(&sql);
    for k in keys {
        q = q.bind(k);
    }
    for r in q.fetch_all(pool).await? {
        let cfg_key: String = r.try_get("config_key")?;
        by_key.entry(cfg_key).or_default().push(TargetCurvePoint {
            players: r.try_get("players")?,
            target: r.try_get("target")?,
            n: r.try_get("n")?,
            is_opt: r.try_get::<i64, _>("is_opt")? != 0,
            pm: r.try_get("pm")?,
            se: r.try_get("se")?,
            ci90_lo: r.try_get("ci90_lo")?,
            ci90_hi: r.try_get("ci90_hi")?,
            turns: r.try_get("turns")?,
            p95: r.try_get::<Option<f64>, _>("p95").ok().flatten(),
            sd_pct: r.try_get("sd_pct")?,
            skill: r.try_get("skill")?,
            pacing: r.try_get("pacing")?,
            arc: r.try_get("arc")?,
            fairness: r.try_get("fairness")?,
            loss_pct: r.try_get("loss_pct")?,
            p_ok: r.try_get("p_ok")?,
            bgg_delta: r.try_get::<Option<f64>, _>("bgg_delta").ok().flatten(),
            joint_p: r.try_get("joint_p")?,
        });
    }
    Ok(by_key)
}

fn parse_detail_record(key: &str, raw: &str) -> Option<JointConfigDetailRecord> {
    let mut det: JointConfigDetailRecord = parse_json_column_warn(key, "detail_json", raw)?;
    key.clone_into(&mut det.key);
    Some(det)
}

fn empty_rules_snapshot() -> LabdResult<Arc<RulesSnapshot>> {
    let payload = json!({
        "ready": false, "epoch": "mp", "availableEpochs": [], "bayesianRun": null,
        "model": null, "sourceFile": null, "records": [], "topPeakKey": null,
        "initialDetails": {}, "activeSweepConfig": null, "generatedAt": null,
    });
    let overview_ruleset = json!({
        "ready": false, "epoch": "mp", "model": null, "generatedAt": null,
        "bayesianRun": null, "defaultKey": null, "candidates": [], "initialDetails": {},
    });
    Ok(Arc::new(RulesSnapshot {
        raw_json: Bytes::from(serde_json::to_vec(&payload)?),
        overview_ruleset,
    }))
}

/// Fetches or serves a cached `RulesSnapshot` keyed by `(db_path, wal_stamp, publish_seq, cqr_fp)`.
pub async fn load_rules_snapshot_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Arc<RulesSnapshot>> {
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return empty_rules_snapshot();
    };
    let Some((wal_stamp, _)) = stat_sqlite_wal(&db_path) else {
        return empty_rules_snapshot();
    };
    let cached_pool = cache.pools.get_or_open(&db_path, 4).await?;
    let publish_seq = read_publish_seq(&cached_pool.pool).await?;
    let snap_key = RulesSnapshotKey {
        db_path: db_path.clone(),
        wal_stamp,
        publish_seq: publish_seq.clone(),
        cqr_model_fp: cqr_model.map(BggCqrModelV3::fingerprint),
    };
    if let Some(hit) = cache.get_rules_snapshot(&snap_key) {
        return Ok(hit);
    }

    let pool = &cached_pool.pool;
    let meta = read_sweep_meta_pool(pool).await?;
    let trust_cqr = should_trust_persisted_cqr(&meta, cqr_model);

    let pareto_sql =
        format!("SELECT {SUMMARY_SELECT_COLS} FROM configs WHERE joint_pareto_std = 1");
    let measured_sql = format!(
        "SELECT {SUMMARY_SELECT_COLS} FROM configs WHERE source = 'measured' \
         ORDER BY joint_score_5p DESC LIMIT ?"
    );
    let pareto_rows = sqlx::query(&pareto_sql).fetch_all(pool).await?;
    let measured_rows = sqlx::query(&measured_sql)
        .bind(MAX_UI_SUMMARY_RECORDS as i64)
        .fetch_all(pool)
        .await?;

    let mut seen = HashSet::new();
    let mut records = Vec::new();
    for row in pareto_rows.iter().chain(measured_rows.iter()) {
        if records.len() >= MAX_UI_SUMMARY_RECORDS {
            break;
        }
        if let Some(mut rec) = parse_summary_record(row)
            && seen.insert(rec.key.clone())
        {
            enrich_summary_record_with_cqr(&mut rec, cqr_model, trust_cqr);
            records.push(rec);
        }
    }

    if records.len() < MAX_UI_SUMMARY_RECORDS {
        let rem = (MAX_UI_SUMMARY_RECORDS - records.len()) as i64;
        let surr_sql = format!(
            "SELECT {SUMMARY_SELECT_COLS} FROM configs WHERE source != 'measured' \
             ORDER BY joint_score_5p DESC LIMIT ?"
        );
        let surr_rows = sqlx::query(&surr_sql).bind(rem).fetch_all(pool).await?;
        for row in &surr_rows {
            if let Some(mut rec) = parse_summary_record(row)
                && seen.insert(rec.key.clone())
            {
                enrich_summary_record_with_cqr(&mut rec, cqr_model, trust_cqr);
                records.push(rec);
            }
        }
    }

    // Recompute exact global 2-5P x CQR Pareto frontier and pin per-board frontiers (zero clones)
    let frontier_keys = compute_pareto_frontier_keys_typed(&records);
    let mut pinned = frontier_keys.clone();
    for board in ["open", "pm18", "pm9"] {
        pinned.extend(compute_pareto_frontier_keys_typed(
            records.iter().filter(|r| r.axes.board == board),
        ));
    }
    for r in &mut records {
        r.joint_pareto_std = frontier_keys.contains(&r.key);
    }

    let bayesian_run = meta
        .get("bayesianRunJson")
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    let active_sweep = meta
        .get("activeSweepConfigJson")
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    let top_config_key = bayesian_run
        .as_ref()
        .and_then(|b| b.get("topConfigKey").and_then(Value::as_str))
        .map(ToOwned::to_owned);
    if let Some(ref tk) = top_config_key {
        pinned.insert(tk.clone());
    }
    if let Some(first) = records.first() {
        pinned.insert(first.key.clone());
    }

    let ui_records = select_ui_summary_records_typed(&records, &pinned, MAX_CLIENT_SUMMARY_RECORDS);
    let default_key = top_config_key.or_else(|| ui_records.first().map(|r| r.key.clone()));

    let mut initial_details = Map::new();
    if let Some(ref dk) = default_key {
        let dets = load_config_details_inner(
            &cached_pool,
            &db_path,
            wal_stamp,
            &publish_seq,
            cache,
            std::slice::from_ref(dk),
            cqr_model,
        )
        .await?;
        for (k, v) in dets {
            initial_details.insert(k, serde_json::to_value(v)?);
        }
    }

    let model_name = meta.get("model").cloned();
    let generated_at = meta.get("generatedAt").cloned();
    let initial_details_val = Value::Object(initial_details);
    let overview_candidates = &ui_records[..ui_records.len().min(240)];
    let overview_ruleset = json!({
        "ready": true,
        "epoch": "mp",
        "model": model_name,
        "generatedAt": generated_at,
        "bayesianRun": bayesian_run,
        "defaultKey": default_key,
        "candidates": overview_candidates,
        "initialDetails": initial_details_val,
    });
    let payload = json!({
        "ready": true,
        "epoch": "mp",
        "availableEpochs": ["mp"],
        "bayesianRun": bayesian_run,
        "model": model_name,
        "sourceFile": MP_SQLITE_FILENAME,
        "records": ui_records,
        "topPeakKey": default_key,
        "initialDetails": initial_details_val,
        "activeSweepConfig": active_sweep,
        "generatedAt": generated_at,
    });
    let raw_json = Bytes::from(serde_json::to_vec(&payload)?);
    let snap = Arc::new(RulesSnapshot {
        raw_json,
        overview_ruleset,
    });
    cache.set_rules_snapshot(snap_key, Arc::clone(&snap));
    Ok(snap)
}

/// Fetches `GET /api/rules` payload (shared scatter pool, Pareto flags, initial default detail).
pub async fn load_rules_payload(
    cfg: &LabdConfig,
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    let snap = load_rules_snapshot_cached(cfg, &LabdCache::new(), cqr_model).await?;
    Ok(serde_json::from_slice(&snap.raw_json)?)
}

async fn load_config_details_inner(
    cached_pool: &CachedSqlitePool,
    db_path: &Path,
    wal_stamp: SqliteWalStamp,
    publish_seq: &str,
    cache: &LabdCache,
    keys: &[String],
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<HashMap<String, JointConfigDetailRecord>> {
    let pool = &cached_pool.pool;
    let mut out = HashMap::new();
    let unique: Vec<String> = keys
        .iter()
        .filter(|k| !k.is_empty())
        .take(32)
        .cloned()
        .collect();
    if unique.is_empty() {
        return Ok(out);
    }

    let placeholders = vec!["?"; unique.len()].join(",");
    let sql = format!("SELECT key, detail_json FROM configs WHERE key IN ({placeholders})");
    let mut q = sqlx::query(&sql);
    for k in &unique {
        q = q.bind(k);
    }
    let rows = q.fetch_all(pool).await?;
    let found_keys: Vec<String> = rows
        .iter()
        .filter_map(|r| r.try_get::<String, _>("key").ok())
        .collect();
    let mut curves_map = query_target_curves(pool, cached_pool.caps, &found_keys).await?;

    for r in rows {
        let key: String = r.try_get("key")?;
        let raw: String = r.try_get("detail_json")?;
        if let Some(mut det) = parse_detail_record(&key, &raw) {
            if let Some(curves) = curves_map.remove(&key) {
                det.target_curves = Some(curves);
            }
            out.insert(key, det);
        }
    }

    let missing: Vec<&String> = unique.iter().filter(|k| !out.contains_key(*k)).collect();
    if !missing.is_empty() {
        match get_or_load_surrogate_cached(db_path, wal_stamp, publish_seq, pool, cache).await {
            Ok(engine) => {
                for k in missing {
                    if let Some((_, Some(det))) =
                        synthesize_unmaterialized_config_typed(k, &engine, cqr_model, true)
                    {
                        out.insert(k.clone(), det);
                    }
                }
            }
            Err(err) => {
                tracing::warn!(
                    path = %db_path.display(),
                    missing_count = missing.len(),
                    error = %err,
                    "on-demand surrogate load failed while resolving config details"
                );
            }
        }
    }
    Ok(out)
}

/// Fetches `POST /api/rules/details` backed by `PoolCache` and cached `OnDemandSurrogateEngine`.
pub async fn load_config_details_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    keys: &[String],
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return Ok(json!({}));
    };
    let Some((wal_stamp, _)) = stat_sqlite_wal(&db_path) else {
        return Ok(json!({}));
    };
    let cached_pool = cache.pools.get_or_open(&db_path, 4).await?;
    let publish_seq = read_publish_seq(&cached_pool.pool).await?;
    let map = load_config_details_inner(
        &cached_pool,
        &db_path,
        wal_stamp,
        &publish_seq,
        cache,
        keys,
        cqr_model,
    )
    .await?;
    Ok(serde_json::to_value(map)?)
}

/// Fetches `POST /api/rules/details`.
pub async fn load_config_details(
    cfg: &LabdConfig,
    keys: &[String],
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    load_config_details_cached(cfg, &LabdCache::new(), keys, cqr_model).await
}

/// Fetches `POST /api/rules/tuner` (focus keys + 1-edit active-sweep neighbors, fetching
/// `detail_json` ONLY for the `<= 4` focus keys and synthesizing missing neighbors with a cached
/// `OnDemandSurrogateEngine`).
pub async fn load_tuner_neighborhood_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    focus_keys: &[String],
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return Ok(json!({ "records": [], "details": {}, "synthesizedKeys": [] }));
    };
    let Some((wal_stamp, _)) = stat_sqlite_wal(&db_path) else {
        return Ok(json!({ "records": [], "details": {}, "synthesizedKeys": [] }));
    };
    let clean_focus: Vec<String> = focus_keys
        .iter()
        .filter(|k| !k.is_empty())
        .take(4)
        .cloned()
        .collect();
    if clean_focus.is_empty() {
        return Ok(json!({ "records": [], "details": {}, "synthesizedKeys": [] }));
    }

    let cached_pool = cache.pools.get_or_open(&db_path, 4).await?;
    let pool = &cached_pool.pool;
    let meta_rows = sqlx::query(
        "SELECT key, value FROM meta WHERE key IN ('publishSeq', 'activeSweepConfigJson', 'cqrModelFingerprint')",
    )
    .fetch_all(pool)
    .await?;
    let mut meta: HashMap<String, String> = HashMap::with_capacity(meta_rows.len());
    for r in meta_rows {
        meta.insert(r.try_get(0)?, r.try_get(1)?);
    }
    let publish_seq = meta.get("publishSeq").cloned().unwrap_or_default();
    let active_sweep = meta
        .get("activeSweepConfigJson")
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    let trust_cqr = should_trust_persisted_cqr(&meta, cqr_model);

    let mut wanted_set = HashSet::new();
    let mut wanted = Vec::new();
    for fk in &clean_focus {
        if wanted_set.insert(fk.clone()) {
            wanted.push(fk.clone());
        }
        for nk in enumerate_active_one_edit_keys(fk, active_sweep.as_ref()) {
            if wanted.len() < 160 && wanted_set.insert(nk.clone()) {
                wanted.push(nk);
            }
        }
    }
    let focus_set: HashSet<&str> = clean_focus.iter().map(String::as_str).collect();

    // Fetch summary columns ONLY for all wanted keys (never over-fetch `detail_json` for neighbors).
    let placeholders = vec!["?"; wanted.len()].join(",");
    let sql = format!("SELECT {SUMMARY_SELECT_COLS} FROM configs WHERE key IN ({placeholders})");
    let mut q = sqlx::query(&sql);
    for k in &wanted {
        q = q.bind(k);
    }
    let rows = q.fetch_all(pool).await?;

    let mut records = Vec::with_capacity(wanted.len());
    let mut details: HashMap<String, JointConfigDetailRecord> = HashMap::new();
    let mut found = HashSet::with_capacity(rows.len());
    let mut found_focus = Vec::new();

    for row in &rows {
        if let Some(mut rec) = parse_summary_record(row) {
            let key = rec.key.clone();
            found.insert(key.clone());
            if focus_set.contains(key.as_str()) {
                found_focus.push(key);
            }
            enrich_summary_record_with_cqr(&mut rec, cqr_model, trust_cqr);
            records.push(rec);
        }
    }

    // Fetch `detail_json` and `target_curves` ONLY for materialized focus keys (`<= 4`).
    if !found_focus.is_empty() {
        let f_placeholders = vec!["?"; found_focus.len()].join(",");
        let det_sql =
            format!("SELECT key, detail_json FROM configs WHERE key IN ({f_placeholders})");
        let mut dq = sqlx::query(&det_sql);
        for k in &found_focus {
            dq = dq.bind(k);
        }
        let det_rows = dq.fetch_all(pool).await?;
        let mut curves_map = query_target_curves(pool, cached_pool.caps, &found_focus).await?;
        for r in det_rows {
            let key: String = r.try_get("key")?;
            let det_raw: String = r.try_get("detail_json")?;
            if let Some(mut det) = parse_detail_record(&key, &det_raw) {
                if let Some(curves) = curves_map.remove(&key) {
                    det.target_curves = Some(curves);
                }
                details.insert(key, det);
            }
        }
    }

    let missing: Vec<&String> = wanted.iter().filter(|k| !found.contains(*k)).collect();
    let mut synthesized_keys = Vec::new();
    if !missing.is_empty() {
        match get_or_load_surrogate_cached(&db_path, wal_stamp, &publish_seq, pool, cache).await {
            Ok(engine) => {
                for k in missing {
                    let is_focus = focus_set.contains(k.as_str());
                    if let Some((rec, det_opt)) =
                        synthesize_unmaterialized_config_typed(k, &engine, cqr_model, is_focus)
                    {
                        synthesized_keys.push(k.clone());
                        records.push(rec);
                        if let Some(det) = det_opt {
                            details.insert(k.clone(), det);
                        }
                    }
                }
            }
            Err(err) => {
                tracing::warn!(
                    path = %db_path.display(),
                    missing_count = missing.len(),
                    error = %err,
                    "on-demand surrogate load failed while synthesizing tuner neighbors"
                );
            }
        }
    }

    Ok(json!({
        "records": records,
        "details": details,
        "synthesizedKeys": synthesized_keys,
    }))
}

/// Fetches `POST /api/rules/tuner`.
pub async fn load_tuner_neighborhood(
    cfg: &LabdConfig,
    focus_keys: &[String],
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    load_tuner_neighborhood_cached(cfg, &LabdCache::new(), focus_keys, cqr_model).await
}
