//! Snapshot-transactional SQLite query helpers (`meta`, `target_curves`, `featurePlanJson`,
//! `surrogate_models`, and materialized config details) executing against an open
//! `SqliteConnection` (`BEGIN DEFERRED`).

use crate::cache::{
    CachedSqlitePool, LabdCache, SqliteSchemaCaps, SqliteWalStamp, SurrogateCacheKey,
};
use crate::error::LabdResult;
use crate::rules_model::{JointConfigDetailRecord, TargetCurvePoint};
use anyhow::{Context, Result};
use lablife_lab::OnDemandSurrogateEngine;
use lablife_lab::store::LoadedSurrogateModel;
use lablife_lab::surrogate::{FeaturePlanSpec, RidgeFit, unpack_beta_f32, unpack_cov_upper_f32};
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

pub(crate) async fn open_rules_publish_seq(
    cache: &LabdCache,
    db_path: &Path,
) -> LabdResult<Option<(CachedSqlitePool, SqliteWalStamp, String)>> {
    Ok(cache
        .pools
        .open_consistent(db_path, 4, |cp| async move {
            let seq: Option<String> =
                sqlx::query_scalar("SELECT value FROM meta WHERE key = 'publishSeq'")
                    .fetch_optional(&cp.pool)
                    .await?;
            Ok(seq.unwrap_or_default())
        })
        .await?
        .map(|(cp, ws, _, seq)| (cp, ws, seq)))
}

pub(crate) async fn read_sweep_meta_exec(
    conn: &mut SqliteConnection,
) -> LabdResult<HashMap<String, String>> {
    let rows = sqlx::query("SELECT key, value FROM meta")
        .fetch_all(conn)
        .await?;
    let mut out = HashMap::with_capacity(rows.len());
    for row in rows {
        let k: String = row.try_get(0)?;
        let v: String = row.try_get(1)?;
        out.insert(k, v);
    }
    Ok(out)
}

pub(crate) async fn query_target_curves_exec(
    conn: &mut SqliteConnection,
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
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT config_key, players, target, n, is_opt, pm, se, ci90_lo, ci90_hi, turns, ",
    );
    qb.push(p95_col);
    qb.push(", sd_pct, skill, pacing, arc, fairness, loss_pct, p_ok, ");
    qb.push(bgg_col);
    qb.push(", joint_p FROM target_curves WHERE config_key IN (");
    {
        let mut sep = qb.separated(", ");
        for k in keys {
            sep.push_bind(k);
        }
    }
    qb.push(") ORDER BY config_key, players, target");
    for r in qb.build().fetch_all(conn).await? {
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

pub(crate) async fn load_materialized_details_tx(
    conn: &mut SqliteConnection,
    caps: SqliteSchemaCaps,
    unique: &[String],
) -> LabdResult<HashMap<String, JointConfigDetailRecord>> {
    let mut out = HashMap::new();
    if unique.is_empty() {
        return Ok(out);
    }
    let mut qb: QueryBuilder<Sqlite> =
        QueryBuilder::new("SELECT key, detail_json FROM configs WHERE key IN (");
    {
        let mut sep = qb.separated(", ");
        for k in unique {
            sep.push_bind(k);
        }
    }
    qb.push(")");
    let rows = qb.build().fetch_all(&mut *conn).await?;
    let found_keys: Vec<String> = rows
        .iter()
        .filter_map(|r| r.try_get::<String, _>("key").ok())
        .collect();
    let mut curves_map = query_target_curves_exec(conn, caps, &found_keys).await?;

    for r in rows {
        let key: String = r.try_get("key")?;
        let raw: String = r.try_get("detail_json")?;
        if let Some(mut det) = JointConfigDetailRecord::parse_from_json(&key, &raw) {
            if let Some(curves) = curves_map.remove(&key) {
                det.target_curves = Some(curves);
            }
            out.insert(key, det);
        }
    }
    Ok(out)
}

async fn read_surrogate_parts_exec(
    conn: &mut SqliteConnection,
) -> Result<(FeaturePlanSpec, Vec<LoadedSurrogateModel>)> {
    let fp_row = sqlx::query("SELECT value FROM meta WHERE key = 'featurePlanJson'")
        .fetch_optional(&mut *conn)
        .await?
        .context("SQLite meta missing `featurePlanJson`")?;
    let raw: String = fp_row.try_get(0)?;
    let feature_plan: FeaturePlanSpec =
        serde_json::from_str(&raw).context("parse featurePlanJson from SQLite meta")?;

    let rows = sqlx::query(
        "SELECT players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32 \
         FROM surrogate_models",
    )
    .fetch_all(&mut *conn)
    .await?;

    let mut models = Vec::with_capacity(rows.len());
    for row in rows {
        let players: i32 = row.try_get(0)?;
        let metric: String = row.try_get(1)?;
        let dim = usize::try_from(row.try_get::<i32, _>(2)?)
            .context("negative surrogate dim in SQLite")?;
        let n_obs = usize::try_from(row.try_get::<i32, _>(3)?)
            .context("negative surrogate n_obs in SQLite")?;
        let tau2: f64 = row.try_get(4)?;
        let grand_mean: f64 = row.try_get(5)?;
        let beta_blob: Vec<u8> = row.try_get(6)?;
        let cov_blob: Option<Vec<u8>> = row.try_get(7)?;

        let beta = unpack_beta_f32(&beta_blob, dim)?;
        let cov_beta = match cov_blob {
            Some(ref bytes) => unpack_cov_upper_f32(bytes, dim)?,
            None => vec![0.0; dim * dim],
        };
        models.push(LoadedSurrogateModel {
            players,
            metric,
            fit: RidgeFit {
                beta,
                cov_beta,
                tau2,
                dim,
                n_obs,
            },
            grand_mean,
        });
    }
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
