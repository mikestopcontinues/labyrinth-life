//! SQLite WAL sweep loader, rules scatter pool, and lightweight meta header backed by
//! `lablife_lab` and `lablife_audience` (re-exporting details & tuner handlers from `rules_tuner`).

mod build;
pub mod confidence;
mod db;
pub mod keys;
pub mod model;
pub mod option_perf;
pub mod overrides;
pub mod synth;
mod tuner;

use crate::cache::{
    LabdCache, RulesSnapshot, RulesSnapshotKey, SqliteWalStamp, resolve_candidate, stat_sqlite_wal,
};
use crate::config::{LabdConfig, safe_resolve};
use crate::error::{LabdError, LabdResult};
use crate::rules::keys::select_top_active_keys_per_board;
use build::{
    ParsedRulesPool, count_unique_keys_capped, finalize_rules_snapshot, parse_and_rank_rules_rows,
};
use confidence::enrich_detail_curves;
use db::{
    SurrogateSource, fetch_surrogate_source_tx, load_materialized_details_tx,
    open_rules_publish_seq, read_sweep_meta_exec, resolve_surrogate_source,
};
use lablife_audience::BggCqrModelV3;
use lablife_store::mp::{SqliteConfigSummaryRow, SweepSqliteReader};
use model::{JointConfigDetailRecord, RulesMetaHeader};
pub use option_perf::{compute_mp_option_performance, load_mp_option_performance_cached};
pub use overrides::{
    AppliedTargetOverridesWire, TargetOverrideSummaryWire, TargetOverridesRequest,
    apply_target_overrides_pure, evaluate_target_overrides_cached,
};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use synth::synthesize_unmaterialized_config_typed;
pub use tuner::{
    load_config_details, load_config_details_bytes_arc_cached, load_config_details_cached,
    load_tuner_neighborhood, load_tuner_neighborhood_bytes_arc_cached,
    load_tuner_neighborhood_cached,
};

use crate::manifest::MP_SQLITE_FILENAME;

const MAX_UI_SUMMARY_RECORDS: usize = 12_000;
const MAX_CLIENT_SUMMARY_RECORDS: usize = 500;
const MAX_ACTIVE_PER_BOARD_BACKFILL: usize = 250;

/// Reads only the SQLite `meta` table (`model`, `generatedAt`) via `PoolCache`.
pub async fn load_rules_meta_header_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
) -> LabdResult<RulesMetaHeader> {
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return Ok(RulesMetaHeader::default());
    };
    let Some((_, _, _, Some(meta))) = cache
        .pools
        .open_consistent(&db_path, 4, |cp| async move {
            let mut tx = cp.pool.begin().await?;
            if let Err(err) = SweepSqliteReader::verify_schema_version(&mut tx).await {
                tracing::warn!(
                    error = %err,
                    "MP sweep DB schema incompatible with v13; omitting header"
                );
                return Ok(None);
            }
            let meta = read_sweep_meta_exec(&mut tx).await?;
            tx.commit().await?;
            Ok(Some(meta))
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
        pareto_rows: Vec<SqliteConfigSummaryRow>,
        active_rows: Vec<SqliteConfigSummaryRow>,
        measured_rows: Vec<SqliteConfigSummaryRow>,
        surr_rows: Vec<SqliteConfigSummaryRow>,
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
/// Cold rebuilds coalesce under `LabdCache::lock_rules_rebuild` and run all up-to-12,000-row JSON
/// parsing (plus targeted active-sweep backfill for 50k+ row DBs), CQR v3 enrichment, dual
/// Pareto frontier computation, default-detail synthesis, and JSON serialization on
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
    let Some((_, post_wal_stamp, _, tx_data)) = cache
        .pools
        .open_consistent(db_path_ref, 4, |cp| {
            let cqr_attempt = cqr_model.clone();
            async move {
                let pre_wal = stat_sqlite_wal(db_path_ref).map(|(w, _)| w);
                let mut tx = cp.pool.begin().await?;

                let meta = read_sweep_meta_exec(&mut tx).await?;
                let tx_publish_seq = meta.get("publishSeq").cloned().unwrap_or_default();
                let trust_cqr = should_trust_persisted_cqr(&meta, cqr_attempt.as_deref());

                let active_sweep_for_tx = meta
                    .get("activeSweepConfigJson")
                    .and_then(|s| serde_json::from_str::<Value>(s).ok());
                let pareto_rows = SweepSqliteReader::read_pareto_summary_configs(&mut tx).await?;
                let active_rows = if active_sweep_for_tx.is_some() {
                    let axis_rows = SweepSqliteReader::read_measured_axis_scores(&mut tx).await?;
                    let top_active_keys = select_top_active_keys_per_board(
                        &axis_rows,
                        active_sweep_for_tx.as_ref(),
                        MAX_ACTIVE_PER_BOARD_BACKFILL,
                    );
                    SweepSqliteReader::read_summary_configs_by_keys(&mut tx, &top_active_keys)
                        .await?
                } else {
                    Vec::new()
                };
                let measured_rows = SweepSqliteReader::read_measured_summary_configs(
                    &mut tx,
                    MAX_UI_SUMMARY_RECORDS,
                )
                .await?;

                let unique_count =
                    count_unique_keys_capped(&pareto_rows, &measured_rows, MAX_UI_SUMMARY_RECORDS);
                let surr_rows = if unique_count < MAX_UI_SUMMARY_RECORDS {
                    let rem = MAX_UI_SUMMARY_RECORDS - unique_count;
                    SweepSqliteReader::read_non_measured_summary_configs(&mut tx, rem).await?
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
                            active_rows,
                            measured_rows,
                            surr_rows,
                        },
                        Some(tk.clone()),
                    )
                } else {
                    let cqr_for_parse = cqr_attempt.clone();
                    let active_sweep_for_parse = active_sweep_for_tx;
                    let pool = tokio::task::spawn_blocking(move || {
                        parse_and_rank_rules_rows(
                            &pareto_rows,
                            &active_rows,
                            &measured_rows,
                            &surr_rows,
                            cqr_for_parse.as_deref(),
                            trust_cqr,
                            None,
                            active_sweep_for_parse.as_ref(),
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
                        load_materialized_details_tx(&mut tx, std::slice::from_ref(dk)).await?;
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
    let default_synth_engine = match (&tx_data.default_key, tx_data.missing_default_surrogate) {
        (Some(dk), Some(surr_src)) => {
            match resolve_surrogate_source(
                surr_src,
                &db_path,
                stable_wal,
                &tx_data.publish_seq,
                cache,
            )
            .await
            {
                Ok(engine) => Some((dk.clone(), engine)),
                Err(err) => {
                    tracing::warn!(
                        path = %db_path.display(),
                        key = %dk,
                        error = %err,
                        "on-demand surrogate load failed while resolving default config detail"
                    );
                    None
                }
            }
        }
        _ => None,
    };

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
        mut initial_details,
        ..
    } = tx_data;
    let snap = tokio::task::spawn_blocking(move || -> LabdResult<Arc<RulesSnapshot>> {
        if let Some((dk, engine)) = default_synth_engine
            && let Some((_, Some(det))) =
                synthesize_unmaterialized_config_typed(&dk, &engine, cqr_model.as_deref(), true)
        {
            initial_details.insert(dk, det);
        }
        for (k, det) in &mut initial_details {
            enrich_detail_curves(k, det);
        }
        let active_sweep_for_parse = meta
            .get("activeSweepConfigJson")
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        let pool = match stage {
            RulesTxStage::Raw {
                pareto_rows,
                active_rows,
                measured_rows,
                surr_rows,
            } => parse_and_rank_rules_rows(
                &pareto_rows,
                &active_rows,
                &measured_rows,
                &surr_rows,
                cqr_model.as_deref(),
                trust_cqr,
                top_config_key.as_deref(),
                active_sweep_for_parse.as_ref(),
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
