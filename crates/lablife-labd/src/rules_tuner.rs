//! On-demand config details (`POST /api/rules/details`) and 1-edit tuner neighborhood
//! (`POST /api/rules/tuner`) backed by `PoolCache`, `BEGIN DEFERRED` SQLite snapshots,
//! `tokio::task::spawn_blocking`, and Rayon-parallel surrogate synthesis.

use crate::cache::{LabdCache, SqliteWalStamp, stat_sqlite_wal};
use crate::config::{LabdConfig, safe_resolve};
use crate::error::{LabdError, LabdResult};
use crate::manifest::MP_SQLITE_FILENAME;
use crate::rules::{should_trust_persisted_cqr, summary_select_cols};
use crate::rules_db::{
    SurrogateSource, fetch_surrogate_source_tx, load_materialized_details_tx,
    resolve_surrogate_source,
};
use crate::rules_keys::build_fair_tuner_wanted_keys;
use crate::rules_model::{JointConfigDetailRecord, JointSummaryRecord};
use crate::rules_synth::{
    enrich_summary_record_with_cqr, synthesize_missing_details_batch,
    synthesize_missing_tuner_batch,
};
use axum::body::Bytes;
use lablife_audience::BggCqrModelV3;
use rayon::prelude::*;
use serde::Serialize;
use serde_json::Value;
use sqlx::{QueryBuilder, Row, Sqlite};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const MAX_TUNER_NEIGHBOR_KEYS: usize = 160;
const EMPTY_TUNER_BYTES: &[u8] = br#"{"records":[],"details":{},"synthesizedKeys":[]}"#;

/// Fetches `POST /api/rules/details` returning pre-serialized JSON `Bytes`, offloading
/// multi-key Rayon surrogate synthesis and JSON serialization to `tokio::task::spawn_blocking`.
pub async fn load_config_details_bytes_arc_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    keys: &[String],
    cqr_model: Option<Arc<BggCqrModelV3>>,
) -> LabdResult<Bytes> {
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return Ok(Bytes::from_static(b"{}"));
    };
    let unique: Vec<String> = keys
        .iter()
        .filter(|k| !k.is_empty())
        .take(32)
        .cloned()
        .collect();
    if unique.is_empty() {
        return Ok(Bytes::from_static(b"{}"));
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
        return Ok(Bytes::from_static(b"{}"));
    };

    let engine_opt = match surr_opt {
        Some(surr_src) => {
            let stable_wal = (pre_wal == Some(post_wal)).then_some(post_wal);
            match resolve_surrogate_source(surr_src, &db_path, stable_wal, &publish_seq, cache)
                .await
            {
                Ok(engine) => Some(engine),
                Err(err) => {
                    tracing::warn!(
                        path = %db_path.display(),
                        missing_count = missing.len(),
                        error = %err,
                        "on-demand surrogate load failed while resolving config details"
                    );
                    None
                }
            }
        }
        None => None,
    };

    tokio::task::spawn_blocking(move || -> LabdResult<Bytes> {
        if let Some(engine) = engine_opt {
            for (k, det) in
                synthesize_missing_details_batch(&missing, &engine, cqr_model.as_deref())
            {
                out.insert(k, det);
            }
        }
        Ok(Bytes::from(serde_json::to_vec(&out)?))
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("details synthesis task failed: {e}")))?
}

/// Fetches `POST /api/rules/details` backed by `PoolCache`, `BEGIN DEFERRED` snapshot reads,
/// and cached `OnDemandSurrogateEngine`.
pub async fn load_config_details_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    keys: &[String],
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    let bytes =
        load_config_details_bytes_arc_cached(cfg, cache, keys, cqr_model.cloned().map(Arc::new))
            .await?;
    Ok(serde_json::from_slice(&bytes)?)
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
    trust_cqr: bool,
    records: Vec<JointSummaryRecord>,
    details: HashMap<String, JointConfigDetailRecord>,
    missing: Vec<String>,
    surrogate: Option<SurrogateSource>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TunerResponseWire {
    records: Vec<JointSummaryRecord>,
    details: HashMap<String, JointConfigDetailRecord>,
    synthesized_keys: Vec<String>,
}

/// Fetches `POST /api/rules/tuner` returning pre-serialized JSON `Bytes`, offloading CQR
/// enrichment, Rayon-parallel neighbor synthesis, and JSON serialization to `spawn_blocking`.
pub async fn load_tuner_neighborhood_bytes_arc_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    focus_keys: &[String],
    cqr_model: Option<Arc<BggCqrModelV3>>,
) -> LabdResult<Bytes> {
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return Ok(Bytes::from_static(EMPTY_TUNER_BYTES));
    };
    if !db_path.is_file() {
        return Ok(Bytes::from_static(EMPTY_TUNER_BYTES));
    }
    let clean_focus: Vec<String> = focus_keys
        .iter()
        .filter(|k| !k.is_empty())
        .take(4)
        .cloned()
        .collect();
    if clean_focus.is_empty() {
        return Ok(Bytes::from_static(EMPTY_TUNER_BYTES));
    }

    let db_path_ref = &db_path;
    let focus_ref = &clean_focus;
    let cqr_fp_ref = cqr_model.as_deref();
    let Some((_, post_wal, _, tx_out)) = cache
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
            let trust_cqr = should_trust_persisted_cqr(&meta, cqr_fp_ref);

            let wanted = build_fair_tuner_wanted_keys(
                focus_ref,
                active_sweep.as_ref(),
                MAX_TUNER_NEIGHBOR_KEYS,
            );
            let focus_set: HashSet<&str> = focus_ref.iter().map(String::as_str).collect();

            let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(concat!(
                "SELECT ",
                summary_select_cols!(),
                " FROM configs WHERE key IN ("
            ));
            {
                let mut sep = qb.separated(", ");
                for k in &wanted {
                    sep.push_bind(k);
                }
            }
            qb.push(")");
            let rows = qb.build().fetch_all(&mut *tx).await?;

            let mut records = Vec::with_capacity(wanted.len());
            let mut found = HashSet::with_capacity(rows.len());
            let mut found_focus = Vec::new();
            for row in &rows {
                if let Some(rec) = JointSummaryRecord::parse_from_row(row) {
                    let key = rec.key.clone();
                    found.insert(key.clone());
                    if focus_set.contains(key.as_str()) {
                        found_focus.push(key);
                    }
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
                trust_cqr,
                records,
                details,
                missing,
                surrogate,
            })
        })
        .await?
    else {
        return Ok(Bytes::from_static(EMPTY_TUNER_BYTES));
    };

    let engine_opt = match tx_out.surrogate {
        Some(surr_src) => {
            let stable_wal = (tx_out.pre_wal == Some(post_wal)).then_some(post_wal);
            match resolve_surrogate_source(
                surr_src,
                &db_path,
                stable_wal,
                &tx_out.publish_seq,
                cache,
            )
            .await
            {
                Ok(engine) => Some(engine),
                Err(err) => {
                    tracing::warn!(
                        path = %db_path.display(),
                        missing_count = tx_out.missing.len(),
                        error = %err,
                        "on-demand surrogate load failed while synthesizing tuner neighbors"
                    );
                    None
                }
            }
        }
        None => None,
    };

    let focus_set: HashSet<String> = clean_focus.into_iter().collect();
    let TunerTxPayload {
        trust_cqr,
        mut records,
        mut details,
        missing,
        ..
    } = tx_out;

    tokio::task::spawn_blocking(move || -> LabdResult<Bytes> {
        if let Some(model) = cqr_model.as_deref() {
            if !trust_cqr && records.len() > 1 {
                records.par_iter_mut().for_each(|rec| {
                    enrich_summary_record_with_cqr(rec, Some(model), false);
                });
            } else {
                for rec in &mut records {
                    enrich_summary_record_with_cqr(rec, Some(model), trust_cqr);
                }
            }
        }

        let mut synthesized_keys = Vec::new();
        if let Some(engine) = engine_opt {
            let batch =
                synthesize_missing_tuner_batch(&missing, &focus_set, &engine, cqr_model.as_deref());
            synthesized_keys.reserve(batch.len());
            for (k, rec, det_opt) in batch {
                synthesized_keys.push(k.clone());
                records.push(rec);
                if let Some(det) = det_opt {
                    details.insert(k, det);
                }
            }
        }

        let wire = TunerResponseWire {
            records,
            details,
            synthesized_keys,
        };
        Ok(Bytes::from(serde_json::to_vec(&wire)?))
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("tuner synthesis task failed: {e}")))?
}

/// Fetches `POST /api/rules/tuner` (focus keys + fairly round-robined 1-edit active-sweep
/// neighbors inside one `BEGIN DEFERRED` SQLite snapshot transaction).
pub async fn load_tuner_neighborhood_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    focus_keys: &[String],
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    let bytes = load_tuner_neighborhood_bytes_arc_cached(
        cfg,
        cache,
        focus_keys,
        cqr_model.cloned().map(Arc::new),
    )
    .await?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// Fetches `POST /api/rules/tuner`.
pub async fn load_tuner_neighborhood(
    cfg: &LabdConfig,
    focus_keys: &[String],
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    load_tuner_neighborhood_cached(cfg, &LabdCache::new(), focus_keys, cqr_model).await
}
