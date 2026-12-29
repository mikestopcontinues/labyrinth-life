use crate::provenance::RunMetadata;
use crate::surrogate::{FeaturePlanSpec, RidgeFit, unpack_beta_f32, unpack_cov_upper_f32};
use anyhow::{Context, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

/// Opens a read-only SQLite WAL pool with `query_only = ON` and a 5-second busy timeout.
pub async fn open_sqlite_read_only(db_path: &Path, max_connections: u32) -> Result<SqlitePool> {
    let opts = SqliteConnectOptions::new()
        .filename(db_path)
        .read_only(true)
        .busy_timeout(Duration::from_millis(5000))
        .pragma("query_only", "ON");

    SqlitePoolOptions::new()
        .max_connections(max_connections.max(1))
        .connect_with(opts)
        .await
        .with_context(|| format!("open read-only SQLite db at {}", db_path.display()))
}

/// Decoded surrogate model row ready for zero-overhead on-demand evaluation.
#[derive(Debug, Clone)]
pub struct LoadedSurrogateModel {
    pub players: i32,
    pub metric: String,
    pub fit: RidgeFit,
    pub grand_mean: f64,
}

/// Read-only WAL reader for sweep SQLite databases (`mp-sweep.sqlite`, etc.).
pub struct SweepSqliteReader {
    pool: SqlitePool,
}

impl SweepSqliteReader {
    pub async fn open_read_only(db_path: &Path) -> Result<Self> {
        let pool = open_sqlite_read_only(db_path, 4).await?;
        Ok(Self { pool })
    }

    /// Wraps an already-opened read-only `SqlitePool` (e.g. from a daemon `PoolCache`).
    #[must_use]
    pub const fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    #[must_use]
    pub const fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub async fn read_meta(&self) -> Result<HashMap<String, String>> {
        let rows = sqlx::query("SELECT key, value FROM meta")
            .fetch_all(&self.pool)
            .await?;
        let mut out = HashMap::with_capacity(rows.len());
        for row in rows {
            let k: String = row.try_get(0)?;
            let v: String = row.try_get(1)?;
            out.insert(k, v);
        }
        Ok(out)
    }

    pub async fn read_feature_plan(&self) -> Result<FeaturePlanSpec> {
        let row = sqlx::query("SELECT value FROM meta WHERE key = 'featurePlanJson'")
            .fetch_optional(&self.pool)
            .await?
            .context("SQLite meta missing `featurePlanJson`")?;
        let raw: String = row.try_get(0)?;
        let fp: FeaturePlanSpec =
            serde_json::from_str(&raw).context("parse featurePlanJson from SQLite meta")?;
        Ok(fp)
    }

    pub async fn read_surrogate_models(&self) -> Result<Vec<LoadedSurrogateModel>> {
        let rows = sqlx::query(
            "SELECT players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32
             FROM surrogate_models",
        )
        .fetch_all(&self.pool)
        .await?;

        let mut out = Vec::with_capacity(rows.len());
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
            out.push(LoadedSurrogateModel {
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
        Ok(out)
    }

    pub async fn read_runs(&self) -> Result<Vec<RunMetadata>> {
        let has_runs: Option<String> =
            sqlx::query("SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'runs'")
                .fetch_optional(&self.pool)
                .await?
                .and_then(|r| r.try_get::<String, _>(0).ok());
        if has_runs.is_none() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            "SELECT run_id, command, git_sha, git_dirty, started_at, host, config_hash,
                    parent_model_sha256, rng_seed
             FROM runs ORDER BY started_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;

        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            out.push(RunMetadata {
                run_id: row.try_get(0)?,
                command: row.try_get(1)?,
                git_sha: row.try_get(2)?,
                git_dirty: row.try_get::<i32, _>(3)? != 0,
                started_at: row.try_get(4)?,
                host: row.try_get(5)?,
                config_hash: row.try_get(6)?,
                parent_model_sha256: row.try_get(7)?,
                rng_seed: row.try_get(8)?,
            });
        }
        Ok(out)
    }

    pub async fn close(self) {
        self.pool.close().await;
    }
}
