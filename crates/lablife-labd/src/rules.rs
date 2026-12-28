//! SQLite WAL sweep loader, rules scatter pool, lightweight meta header, on-demand config
//! details, and 1-edit tuner neighborhood endpoints backed by `lablife_lab` and `lablife_audience`.

use crate::cache::{
    LabdCache, RulesSnapshot, RulesSnapshotKey, SqliteWalStamp, resolve_candidate, stat_sqlite_wal,
};
use crate::config::{LabdConfig, safe_resolve};
use crate::error::{LabdError, LabdResult};
use crate::manifest::MP_SQLITE_FILENAME;
use crate::rules_build::{
    ParsedRulesPool, count_unique_keys_capped, finalize_rules_snapshot, parse_and_rank_rules_rows,
};
use crate::rules_db::{
    SurrogateSource, fetch_surrogate_source_tx, load_materialized_details_tx,
    open_rules_publish_seq, read_sweep_meta_exec, resolve_surrogate_source,
};
use crate::rules_keys::build_fair_tuner_wanted_keys;
use crate::rules_model::{JointConfigDetailRecord, JointSummaryRecord, RulesMetaHeader};
use crate::rules_synth::{enrich_summary_record_with_cqr, synthesize_unmaterialized_config_typed};
use lablife_audience::BggCqrModelV3;
use serde_json::{Value, json};
use sqlx::Row;
use sqlx::sqlite::SqliteRow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const MAX_UI_SUMMARY_RECORDS: usize = 5_000;
const MAX_CLIENT_SUMMARY_RECORDS: usize = 500;
const MAX_TUNER_NEIGHBOR_KEYS: usize = 160;
const SUMMARY_SELECT_COLS: &str = "key, id, label, coherent, ok_all, joint_pareto_std, \
    joint_score, joint_score_5p, tags_json, axes_json, ai_json, audience_summary_json, bayes_json";

/// Reads only the SQLite `meta` table (`model`, `generatedAt`) via `PoolCache`.
pub async fn load_rules_meta_header_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
) -> LabdResult<RulesMetaHeader> {
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return Ok(RulesMetaHeader::default());
    };
    let Some((_, _, _, meta)) = cache
        .pools
        .open_consistent(&db_path, 4, |cp| async move {
            let mut tx = cp.pool.begin().await?;
            let meta = read_sweep_meta_exec(&mut tx).await?;
            tx.commit().await?;
            Ok(meta)
        })
        .await?
    else {
        return Ok(RulesMetaHeader::default());
    };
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

enum RulesTxStage {
    Raw {
        pareto_rows: Vec<SqliteRow>,
        measured_rows: Vec<SqliteRow>,
        surr_rows: Vec<SqliteRow>,
    },
    Parsed(ParsedRulesPool),
}

struct RulesTxPayload {
    pre_wal: Option<SqliteWalStamp>,
    meta: HashMap<String, String>,
    publish_seq: String,
    trust_cqr: bool,
    stage: RulesTxStage,
    top_config_key: Option<String>,
    default_key: Option<String>,
    initial_details: HashMap<String, JointConfigDetailRecord>,
    missing_default_surrogate: Option<SurrogateSource>,
}

/// Fetches or serves a cached `RulesSnapshot` keyed by `(db_path, wal_stamp, publish_seq, cqr_fp)`.
/// Cold rebuilds coalesce under `LabdCache::lock_rules_rebuild` and run all 5,000-row JSON
/// parsing, CQR v3 enrichment, Pareto frontier computation, and JSON serialization on
/// `tokio::task::spawn_blocking` so concurrent HTTP endpoints never stall.
pub async fn load_rules_snapshot_arc_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    cqr_model: Option<Arc<BggCqrModelV3>>,
) -> LabdResult<Arc<RulesSnapshot>> {
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return RulesSnapshot::empty();
    };
    let cqr_cands = cfg.audience_candidate_paths("bgg-cqr-runtime-model.json");
    let cqr_fp = cqr_model.as_deref().map(BggCqrModelV3::fingerprint);

    let Some((_, wal_stamp, publish_seq)) = open_rules_publish_seq(cache, &db_path).await? else {
        return RulesSnapshot::empty();
    };
    let cqr_stamp = resolve_candidate(&cqr_cands).map(|(_, p, st, _)| (p, st));
    let fast_key = RulesSnapshotKey {
        db_path: db_path.clone(),
        wal_stamp,
        publish_seq,
        cqr_model_fp: cqr_fp.clone(),
        cqr_model_stamp: cqr_stamp.clone(),
    };
    if let Some(hit) = cache.get_rules_snapshot(&fast_key) {
        return Ok(hit);
    }

    let _rebuild_guard = cache.lock_rules_rebuild().await;
    let Some((_, fresh_wal, fresh_seq)) = open_rules_publish_seq(cache, &db_path).await? else {
        return RulesSnapshot::empty();
    };
    let fresh_cqr_stamp = resolve_candidate(&cqr_cands).map(|(_, p, st, _)| (p, st));
    let fresh_key = RulesSnapshotKey {
        db_path: db_path.clone(),
        wal_stamp: fresh_wal,
        publish_seq: fresh_seq,
        cqr_model_fp: cqr_fp.clone(),
        cqr_model_stamp: fresh_cqr_stamp.clone(),
    };
    if let Some(hit) = cache.get_rules_snapshot(&fresh_key) {
        return Ok(hit);
    }

    let db_path_ref = &db_path;
    let Some((_, post_wal_stamp, _, mut tx_data)) = cache
        .pools
        .open_consistent(db_path_ref, 4, |cp| {
            let cqr_attempt = cqr_model.clone();
            async move {
                let pre_wal = stat_sqlite_wal(db_path_ref).map(|(w, _)| w);
                let mut tx = cp.pool.begin().await?;

                let meta = read_sweep_meta_exec(&mut tx).await?;
                let tx_publish_seq = meta.get("publishSeq").cloned().unwrap_or_default();
                let trust_cqr = should_trust_persisted_cqr(&meta, cqr_attempt.as_deref());

                let pareto_sql =
                    format!("SELECT {SUMMARY_SELECT_COLS} FROM configs WHERE joint_pareto_std = 1");
                let measured_sql = format!(
                    "SELECT {SUMMARY_SELECT_COLS} FROM configs WHERE source = 'measured' \
                     ORDER BY joint_score_5p DESC LIMIT ?"
                );
                let pareto_rows = sqlx::query(&pareto_sql).fetch_all(&mut *tx).await?;
                let measured_rows = sqlx::query(&measured_sql)
                    .bind(MAX_UI_SUMMARY_RECORDS as i64)
                    .fetch_all(&mut *tx)
                    .await?;

                let unique_count =
                    count_unique_keys_capped(&pareto_rows, &measured_rows, MAX_UI_SUMMARY_RECORDS);
                let surr_rows = if unique_count < MAX_UI_SUMMARY_RECORDS {
                    let rem = (MAX_UI_SUMMARY_RECORDS - unique_count) as i64;
                    let surr_sql = format!(
                        "SELECT {SUMMARY_SELECT_COLS} FROM configs WHERE source != 'measured' \
                         ORDER BY joint_score_5p DESC LIMIT ?"
                    );
                    sqlx::query(&surr_sql).bind(rem).fetch_all(&mut *tx).await?
                } else {
                    Vec::new()
                };

                let top_config_key = meta
                    .get("bayesianRunJson")
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
                    .and_then(|b| {
                        b.get("topConfigKey")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                    });

                let (stage, default_key) = if let Some(ref tk) = top_config_key {
                    (
                        RulesTxStage::Raw {
                            pareto_rows,
                            measured_rows,
                            surr_rows,
                        },
                        Some(tk.clone()),
                    )
                } else {
                    // `topConfigKey` absent: parse on `spawn_blocking` (no Tokio worker block)
                    // while keeping `tx` pinned to its single `BEGIN DEFERRED` snapshot so
                    // `initial_details` below never tears against concurrent WAL commits.
                    let cqr_for_parse = cqr_attempt.clone();
                    let pool = tokio::task::spawn_blocking(move || {
                        parse_and_rank_rules_rows(
                            &pareto_rows,
                            &measured_rows,
                            &surr_rows,
                            cqr_for_parse.as_deref(),
                            trust_cqr,
                            None,
                            MAX_UI_SUMMARY_RECORDS,
                            MAX_CLIENT_SUMMARY_RECORDS,
                        )
                    })
                    .await
                    .map_err(|e| {
                        LabdError::Internal(anyhow::anyhow!("rules row parse task failed: {e}"))
                    })?;
                    let dk = pool.default_key.clone();
                    (RulesTxStage::Parsed(pool), dk)
                };

                let mut initial_details = HashMap::new();
                let mut missing_default_surrogate = None;
                if let Some(ref dk) = default_key {
                    initial_details =
                        load_materialized_details_tx(&mut tx, cp.caps, std::slice::from_ref(dk))
                            .await?;
                    if !initial_details.contains_key(dk) {
                        missing_default_surrogate = Some(
                            fetch_surrogate_source_tx(
                                &mut tx,
                                db_path_ref,
                                pre_wal,
                                &tx_publish_seq,
                                cache,
                            )
                            .await,
                        );
                    }
                }

                tx.commit().await?;
                Ok(RulesTxPayload {
                    pre_wal,
                    meta,
                    publish_seq: tx_publish_seq,
                    trust_cqr,
                    stage,
                    top_config_key,
                    default_key,
                    initial_details,
                    missing_default_surrogate,
                })
            }
        })
        .await?
    else {
        return RulesSnapshot::empty();
    };

    let stable_wal = (tx_data.pre_wal == Some(post_wal_stamp)).then_some(post_wal_stamp);
    if let (Some(dk), Some(surr_src)) = (&tx_data.default_key, tx_data.missing_default_surrogate) {
        match resolve_surrogate_source(surr_src, &db_path, stable_wal, &tx_data.publish_seq, cache)
            .await
        {
            Ok(engine) => {
                if let Some((_, Some(det))) =
                    synthesize_unmaterialized_config_typed(dk, &engine, cqr_model.as_deref(), true)
                {
                    tx_data.initial_details.insert(dk.clone(), det);
                }
            }
            Err(err) => {
                tracing::warn!(
                    path = %db_path.display(),
                    key = %dk,
                    error = %err,
                    "on-demand surrogate load failed while resolving default config detail"
                );
            }
        }
    }

    let snap_key = RulesSnapshotKey {
        db_path: db_path.clone(),
        wal_stamp: post_wal_stamp,
        publish_seq: tx_data.publish_seq,
        cqr_model_fp: cqr_fp,
        cqr_model_stamp: fresh_cqr_stamp,
    };
    let cacheable = stable_wal.is_some();
    let snap_key_for_build = snap_key.clone();
    let RulesTxPayload {
        meta,
        trust_cqr,
        stage,
        top_config_key,
        initial_details,
        ..
    } = tx_data;
    let snap = tokio::task::spawn_blocking(move || -> LabdResult<Arc<RulesSnapshot>> {
        let pool = match stage {
            RulesTxStage::Raw {
                pareto_rows,
                measured_rows,
                surr_rows,
            } => parse_and_rank_rules_rows(
                &pareto_rows,
                &measured_rows,
                &surr_rows,
                cqr_model.as_deref(),
                trust_cqr,
                top_config_key.as_deref(),
                MAX_UI_SUMMARY_RECORDS,
                MAX_CLIENT_SUMMARY_RECORDS,
            ),
            RulesTxStage::Parsed(pool) => pool,
        };
        finalize_rules_snapshot(
            &pool,
            &meta,
            initial_details,
            top_config_key,
            &snap_key_for_build,
            MAX_CLIENT_SUMMARY_RECORDS,
            cacheable,
        )
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("rules snapshot build task failed: {e}")))??;

    if cacheable {
        cache.set_rules_snapshot(snap_key, Arc::clone(&snap));
    }
    Ok(snap)
}

/// Fetches or serves a cached `RulesSnapshot` keyed by `(db_path, wal_stamp, publish_seq, cqr_fp)`.
pub async fn load_rules_snapshot_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Arc<RulesSnapshot>> {
    load_rules_snapshot_arc_cached(cfg, cache, cqr_model.cloned().map(Arc::new)).await
}

/// Fetches `GET /api/rules` payload (shared scatter pool, Pareto flags, initial default detail).
pub async fn load_rules_payload(
    cfg: &LabdConfig,
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    let snap = load_rules_snapshot_cached(cfg, &LabdCache::new(), cqr_model).await?;
    Ok(serde_json::from_slice(&snap.raw_json)?)
}

/// Fetches `POST /api/rules/details` backed by `PoolCache`, `BEGIN DEFERRED` snapshot reads,
/// and cached `OnDemandSurrogateEngine`.
pub async fn load_config_details_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    keys: &[String],
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return Ok(json!({}));
    };
    let unique: Vec<String> = keys
        .iter()
        .filter(|k| !k.is_empty())
        .take(32)
        .cloned()
        .collect();
    if unique.is_empty() {
        return Ok(json!({}));
    }

    let db_path_ref = &db_path;
    let unique_ref = &unique;
    let Some((_, post_wal, _, (pre_wal, publish_seq, mut out, missing, surr_opt))) = cache
        .pools
        .open_consistent(db_path_ref, 4, |cp| async move {
            let pre_wal = stat_sqlite_wal(db_path_ref).map(|(w, _)| w);
            let mut tx = cp.pool.begin().await?;
            let publish_seq: String =
                sqlx::query_scalar::<_, String>("SELECT value FROM meta WHERE key = 'publishSeq'")
                    .fetch_optional(&mut *tx)
                    .await?
                    .unwrap_or_default();
            let out = load_materialized_details_tx(&mut tx, cp.caps, unique_ref).await?;
            let missing: Vec<String> = unique_ref
                .iter()
                .filter(|k| !out.contains_key(*k))
                .cloned()
                .collect();
            let surr_opt = if missing.is_empty() {
                None
            } else {
                Some(
                    fetch_surrogate_source_tx(&mut tx, db_path_ref, pre_wal, &publish_seq, cache)
                        .await,
                )
            };
            tx.commit().await?;
            Ok((pre_wal, publish_seq, out, missing, surr_opt))
        })
        .await?
    else {
        return Ok(json!({}));
    };

    if let Some(surr_src) = surr_opt {
        let stable_wal = (pre_wal == Some(post_wal)).then_some(post_wal);
        match resolve_surrogate_source(surr_src, &db_path, stable_wal, &publish_seq, cache).await {
            Ok(engine) => {
                for k in &missing {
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
    Ok(serde_json::to_value(out)?)
}

/// Fetches `POST /api/rules/details`.
pub async fn load_config_details(
    cfg: &LabdConfig,
    keys: &[String],
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    load_config_details_cached(cfg, &LabdCache::new(), keys, cqr_model).await
}

struct TunerTxPayload {
    pre_wal: Option<SqliteWalStamp>,
    publish_seq: String,
    records: Vec<JointSummaryRecord>,
    details: HashMap<String, JointConfigDetailRecord>,
    missing: Vec<String>,
    surrogate: Option<SurrogateSource>,
}

/// Fetches `POST /api/rules/tuner` (focus keys + fairly round-robined 1-edit active-sweep
/// neighbors inside one `BEGIN DEFERRED` SQLite snapshot transaction, fetching `detail_json`
/// ONLY for `<= 4` focus keys and synthesizing missing neighbors with a cached surrogate).
pub async fn load_tuner_neighborhood_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    focus_keys: &[String],
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return Ok(json!({ "records": [], "details": {}, "synthesizedKeys": [] }));
    };
    if !db_path.is_file() {
        return Ok(json!({ "records": [], "details": {}, "synthesizedKeys": [] }));
    }
    let clean_focus: Vec<String> = focus_keys
        .iter()
        .filter(|k| !k.is_empty())
        .take(4)
        .cloned()
        .collect();
    if clean_focus.is_empty() {
        return Ok(json!({ "records": [], "details": {}, "synthesizedKeys": [] }));
    }

    let db_path_ref = &db_path;
    let focus_ref = &clean_focus;
    let Some((_, post_wal, _, mut tx_out)) = cache
        .pools
        .open_consistent(db_path_ref, 4, |cp| async move {
            let pre_wal = stat_sqlite_wal(db_path_ref).map(|(w, _)| w);
            let mut tx = cp.pool.begin().await?;

            let meta_rows = sqlx::query(
                "SELECT key, value FROM meta WHERE key IN ('publishSeq', 'activeSweepConfigJson', 'cqrModelFingerprint')",
            )
            .fetch_all(&mut *tx)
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

            let wanted = build_fair_tuner_wanted_keys(
                focus_ref,
                active_sweep.as_ref(),
                MAX_TUNER_NEIGHBOR_KEYS,
            );
            let focus_set: HashSet<&str> = focus_ref.iter().map(String::as_str).collect();

            let placeholders = vec!["?"; wanted.len()].join(",");
            let sql =
                format!("SELECT {SUMMARY_SELECT_COLS} FROM configs WHERE key IN ({placeholders})");
            let mut q = sqlx::query(&sql);
            for k in &wanted {
                q = q.bind(k);
            }
            let rows = q.fetch_all(&mut *tx).await?;

            let mut records = Vec::with_capacity(wanted.len());
            let mut found = HashSet::with_capacity(rows.len());
            let mut found_focus = Vec::new();
            for row in &rows {
                if let Some(mut rec) = JointSummaryRecord::parse_from_row(row) {
                    let key = rec.key.clone();
                    found.insert(key.clone());
                    if focus_set.contains(key.as_str()) {
                        found_focus.push(key);
                    }
                    enrich_summary_record_with_cqr(&mut rec, cqr_model, trust_cqr);
                    records.push(rec);
                }
            }

            let details = load_materialized_details_tx(&mut tx, cp.caps, &found_focus).await?;

            let missing: Vec<String> = wanted.into_iter().filter(|k| !found.contains(k)).collect();
            let surrogate = if missing.is_empty() {
                None
            } else {
                Some(
                    fetch_surrogate_source_tx(&mut tx, db_path_ref, pre_wal, &publish_seq, cache)
                        .await,
                )
            };

            tx.commit().await?;
            Ok(TunerTxPayload {
                pre_wal,
                publish_seq,
                records,
                details,
                missing,
                surrogate,
            })
        })
        .await?
    else {
        return Ok(json!({ "records": [], "details": {}, "synthesizedKeys": [] }));
    };

    let focus_set: HashSet<&str> = clean_focus.iter().map(String::as_str).collect();
    let mut synthesized_keys = Vec::new();
    if let Some(surr_src) = tx_out.surrogate {
        let stable_wal = (tx_out.pre_wal == Some(post_wal)).then_some(post_wal);
        match resolve_surrogate_source(surr_src, &db_path, stable_wal, &tx_out.publish_seq, cache)
            .await
        {
            Ok(engine) => {
                for k in &tx_out.missing {
                    let is_focus = focus_set.contains(k.as_str());
                    if let Some((rec, det_opt)) =
                        synthesize_unmaterialized_config_typed(k, &engine, cqr_model, is_focus)
                    {
                        synthesized_keys.push(k.clone());
                        tx_out.records.push(rec);
                        if let Some(det) = det_opt {
                            tx_out.details.insert(k.clone(), det);
                        }
                    }
                }
            }
            Err(err) => {
                tracing::warn!(
                    path = %db_path.display(),
                    missing_count = tx_out.missing.len(),
                    error = %err,
                    "on-demand surrogate load failed while synthesizing tuner neighbors"
                );
            }
        }
    }

    Ok(json!({
        "records": tx_out.records,
        "details": tx_out.details,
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
