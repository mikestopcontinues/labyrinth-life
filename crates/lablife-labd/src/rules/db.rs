//! Snapshot-transactional SQLite query helpers (`meta`, `target_curves`, `featurePlanJson`,
//! `surrogate_models`, and materialized config details) delegating all SQL to
//! `lablife_store::mp::SweepSqliteReader` against an open `SqliteConnection` (`BEGIN DEFERRED`).

use super::model::{JointConfigDetailRecord, TargetCurvePoint};
use crate::cache::{CachedSqlitePool, LabdCache, SqliteWalStamp, SurrogateCacheKey};
use crate::error::LabdResult;
use anyhow::Result;
use lablife_lab::surrogate::{FeaturePlanSpec, RidgeFit};
use lablife_lab::{LoadedSurrogateModel, OnDemandSurrogateEngine};
use lablife_store::mp::SweepSqliteReader;
use sqlx::SqliteConnection;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

pub(crate) async fn open_rules_publish_seq(
    cache: &LabdCache,
    db_path: &Path,
) -> LabdResult<Option<(CachedSqlitePool, SqliteWalStamp, String)>> {
    let db_path_ref = db_path;
    let res = cache
        .pools
        .open_consistent(db_path, 4, |cp| async move {
            let mut conn = cp.pool.acquire().await?;
            if let Err(err) = SweepSqliteReader::verify_schema_version(&mut conn).await {
                tracing::warn!(
                    path = %db_path_ref.display(),
                    error = %err,
                    "MP sweep DB schema incompatible with v13; serving empty snapshot"
                );
                return Ok(None);
            }
            let seq = SweepSqliteReader::read_publish_seq(&mut conn).await?;
            Ok(Some(seq.unwrap_or_default()))
        })
        .await?;
    Ok(res.and_then(|(cp, ws, _, seq_opt)| seq_opt.map(|seq| (cp, ws, seq))))
}

pub(crate) async fn read_sweep_meta_exec(
    conn: &mut SqliteConnection,
) -> LabdResult<HashMap<String, String>> {
    Ok(SweepSqliteReader::read_meta(conn).await?)
}

pub(crate) async fn load_materialized_details_tx(
    conn: &mut SqliteConnection,
    unique: &[String],
) -> LabdResult<HashMap<String, JointConfigDetailRecord>> {
    let mut out = HashMap::new();
    if unique.is_empty() {
        return Ok(out);
    }
    let rows = SweepSqliteReader::read_config_details_by_keys(conn, unique).await?;
    let found_keys: Vec<String> = rows.iter().map(|(k, _)| k.clone()).collect();
    let mut curves_map = SweepSqliteReader::read_target_curves_by_keys(conn, &found_keys).await?;

    for (key, raw) in rows {
        if let Some(mut det) = JointConfigDetailRecord::parse_from_json(&key, &raw) {
            if let Some(curves) = curves_map.remove(&key) {
                det.target_curves = Some(curves.into_iter().map(TargetCurvePoint::from).collect());
            }
            out.insert(key, det);
        }
    }
    Ok(out)
}

async fn read_surrogate_parts_exec(
    conn: &mut SqliteConnection,
) -> Result<(FeaturePlanSpec, Vec<LoadedSurrogateModel>)> {
    let feature_plan: FeaturePlanSpec = SweepSqliteReader::read_feature_plan(conn).await?;
    let stored = SweepSqliteReader::read_surrogate_models(conn).await?;
    let models = stored
        .into_iter()
        .map(|m| LoadedSurrogateModel {
            players: m.players,
            metric: m.metric,
            fit: RidgeFit {
                beta: m.beta,
                cov_beta: m.cov_beta,
                tau2: m.tau2,
                dim: m.dim,
                n_obs: m.n_obs,
            },
            grand_mean: m.grand_mean,
        })
        .collect();
    Ok((feature_plan, models))
}

pub(crate) enum SurrogateSource {
    Cached(Arc<OnDemandSurrogateEngine>),
    Loaded(Box<(FeaturePlanSpec, Vec<LoadedSurrogateModel>)>),
    Unavailable(String),
}

pub(crate) async fn fetch_surrogate_source_tx(
    conn: &mut SqliteConnection,
    db_path: &Path,
    pre_wal: Option<SqliteWalStamp>,
    publish_seq: &str,
    cache: &LabdCache,
) -> SurrogateSource {
    if let Some(ws) = pre_wal {
        let key = SurrogateCacheKey {
            db_path: db_path.to_path_buf(),
            wal_stamp: ws,
            publish_seq: publish_seq.to_owned(),
        };
        if let Some(hit) = cache.get_surrogate(&key) {
            return SurrogateSource::Cached(hit);
        }
    }
    match read_surrogate_parts_exec(conn).await {
        Ok(parts) => SurrogateSource::Loaded(Box::new(parts)),
        Err(err) => SurrogateSource::Unavailable(err.to_string()),
    }
}

pub(crate) async fn resolve_surrogate_source(
    source: SurrogateSource,
    db_path: &Path,
    cache_wal_stamp: Option<SqliteWalStamp>,
    publish_seq: &str,
    cache: &LabdCache,
) -> Result<Arc<OnDemandSurrogateEngine>> {
    match source {
        SurrogateSource::Cached(engine) => Ok(engine),
        SurrogateSource::Loaded(boxed) => {
            let (feature_plan, models) = *boxed;
            let engine = tokio::task::spawn_blocking(move || {
                OnDemandSurrogateEngine::try_from_parts(feature_plan, models)
            })
            .await??;
            let arc = Arc::new(engine);
            if let Some(ws) = cache_wal_stamp {
                let key = SurrogateCacheKey {
                    db_path: db_path.to_path_buf(),
                    wal_stamp: ws,
                    publish_seq: publish_seq.to_owned(),
                };
                cache.set_surrogate(key, Arc::clone(&arc));
            }
            Ok(arc)
        }
        SurrogateSource::Unavailable(msg) => Err(anyhow::anyhow!(msg)),
    }
}
