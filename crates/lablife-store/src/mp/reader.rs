use super::{
    IN_CLAUSE_CHUNK_SIZE, MP_SWEEP_SCHEMA_META_KEY, MP_SWEEP_SCHEMA_VERSION, MpAxisScoreRow,
    MpTargetCurveRecord, SqliteConfigSummaryRow, StoredSurrogateModel, decode_beta_f32,
    decode_cov_upper_f32,
};
use crate::error::{StoreError, StoreResult};
use crate::io::{RunMetadata, open_sqlite_read_only};
use serde::de::DeserializeOwned;
use sqlx::pool::PoolConnection;
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection, SqlitePool};
use std::collections::HashMap;
use std::path::Path;

macro_rules! summary_select_cols {
    () => {
        "key, id, label, coherent, ok_all, joint_pareto_std, \
         joint_score, joint_score_5p, tags_json, axes_json, ai_json, audience_summary_json, bayes_json"
    };
}

fn decode_summary_row(row: &sqlx::sqlite::SqliteRow) -> StoreResult<SqliteConfigSummaryRow> {
    Ok(SqliteConfigSummaryRow {
        key: row.try_get("key")?,
        id: row.try_get("id")?,
        label: row.try_get("label")?,
        coherent: row.try_get::<i64, _>("coherent")? != 0,
        ok_all: row.try_get::<i64, _>("ok_all")? != 0,
        joint_pareto_std: row.try_get::<i64, _>("joint_pareto_std")? != 0,
        joint_score: row.try_get("joint_score")?,
        joint_score_5p: row.try_get("joint_score_5p")?,
        tags_json: row.try_get("tags_json")?,
        axes_json: row.try_get("axes_json")?,
        ai_json: row.try_get("ai_json")?,
        audience_summary_json: row.try_get("audience_summary_json")?,
        bayes_json: row.try_get::<Option<String>, _>("bayes_json")?,
    })
}

/// Read-only WAL reader and snapshot-transactional (`&mut SqliteConnection`) query helpers for
/// multiplayer sweep SQLite databases (`mp-sweep.sqlite`, etc.).
pub struct SweepSqliteReader {
    pool: SqlitePool,
}

impl SweepSqliteReader {
    pub async fn open_read_only(db_path: &Path) -> StoreResult<Self> {
        let pool = open_sqlite_read_only(db_path, 4).await?;
        let mut conn = pool.acquire().await?;
        if let Err(err) = Self::verify_schema_version(&mut conn).await {
            drop(conn);
            pool.close().await;
            return Err(StoreError::InvalidData(format!(
                "incompatible MP sweep DB at {}: {err}",
                db_path.display()
            )));
        }
        drop(conn);
        Ok(Self { pool })
    }

    /// Fail-closed check ensuring an MP sweep DB matches `MP_SWEEP_SCHEMA_VERSION` (`4` / `v13`)
    /// and carries the v4 14-axis `configs` columns (rejects legacy `v12` 23-axis DBs loudly).
    pub async fn verify_schema_version(conn: &mut SqliteConnection) -> StoreResult<()> {
        let has_meta: Option<String> =
            sqlx::query("SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'meta'")
                .fetch_optional(&mut *conn)
                .await?
                .and_then(|r| r.try_get::<String, _>(0).ok());
        if has_meta.is_none() {
            return Err(StoreError::InvalidData(format!(
                "missing `meta` table (expected {MP_SWEEP_SCHEMA_META_KEY}={MP_SWEEP_SCHEMA_VERSION}; archive legacy v12 DBs before opening v13)"
            )));
        }
        let found: Option<String> =
            sqlx::query_scalar::<_, String>("SELECT value FROM meta WHERE key = ?")
                .bind(MP_SWEEP_SCHEMA_META_KEY)
                .fetch_optional(&mut *conn)
                .await?;
        let expected = MP_SWEEP_SCHEMA_VERSION.to_string();
        if found.as_deref() != Some(expected.as_str()) {
            return Err(StoreError::InvalidData(format!(
                "meta.{MP_SWEEP_SCHEMA_META_KEY} mismatch: expected '{expected}', found {found:?} (archive legacy v12 DBs before opening v13)"
            )));
        }
        let has_configs: Option<String> =
            sqlx::query("SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'configs'")
                .fetch_optional(&mut *conn)
                .await?
                .and_then(|r| r.try_get::<String, _>(0).ok());
        if has_configs.is_some() {
            let cols: Vec<String> = sqlx::query("PRAGMA table_info(configs)")
                .fetch_all(&mut *conn)
                .await?
                .into_iter()
                .filter_map(|r| r.try_get::<String, _>("name").ok())
                .collect();
            for axis in lablife_core::AxisId::ALL {
                let col = axis.sweep_key();
                if !cols.iter().any(|c| c == col) {
                    return Err(StoreError::InvalidData(format!(
                        "`configs` table missing v13 axis column '{col}'"
                    )));
                }
            }
        }
        Ok(())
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

    pub async fn acquire(&self) -> StoreResult<PoolConnection<Sqlite>> {
        self.pool.acquire().await.map_err(StoreError::Sqlx)
    }

    pub async fn close(self) {
        self.pool.close().await;
    }

    /// Reads `meta.publishSeq` from an open connection/transaction.
    pub async fn read_publish_seq(conn: &mut SqliteConnection) -> StoreResult<Option<String>> {
        sqlx::query_scalar::<_, String>("SELECT value FROM meta WHERE key = 'publishSeq'")
            .fetch_optional(conn)
            .await
            .map_err(StoreError::Sqlx)
    }

    /// Reads the entire `meta` key-value table from an open connection/transaction.
    pub async fn read_meta(conn: &mut SqliteConnection) -> StoreResult<HashMap<String, String>> {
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

    /// Reads a targeted subset of `meta` keys using chunked `IN (...)` queries.
    pub async fn read_meta_keys(
        conn: &mut SqliteConnection,
        keys: &[&str],
    ) -> StoreResult<HashMap<String, String>> {
        let mut out = HashMap::with_capacity(keys.len());
        if keys.is_empty() {
            return Ok(out);
        }
        for chunk in keys.chunks(IN_CLAUSE_CHUNK_SIZE) {
            let mut qb: QueryBuilder<Sqlite> =
                QueryBuilder::new("SELECT key, value FROM meta WHERE key IN (");
            {
                let mut sep = qb.separated(", ");
                for &k in chunk {
                    sep.push_bind(k);
                }
            }
            qb.push(")");
            for row in qb.build().fetch_all(&mut *conn).await? {
                out.insert(row.try_get(0)?, row.try_get(1)?);
            }
        }
        Ok(out)
    }

    /// Reads raw `meta.featurePlanJson`, failing loud if missing.
    pub async fn read_feature_plan_json(conn: &mut SqliteConnection) -> StoreResult<String> {
        let row = sqlx::query("SELECT value FROM meta WHERE key = 'featurePlanJson'")
            .fetch_optional(conn)
            .await?
            .ok_or_else(|| {
                StoreError::MissingData("SQLite meta missing `featurePlanJson`".to_owned())
            })?;
        Ok(row.try_get(0)?)
    }

    /// Reads and deserializes `meta.featurePlanJson` into any caller-supplied schema type `T`.
    pub async fn read_feature_plan<T: DeserializeOwned>(
        conn: &mut SqliteConnection,
    ) -> StoreResult<T> {
        let raw = Self::read_feature_plan_json(conn).await?;
        serde_json::from_str(&raw).map_err(StoreError::Json)
    }

    /// Reads, validates, and unpacks all `surrogate_models` packed `f32` BLOBs.
    pub async fn read_surrogate_models(
        conn: &mut SqliteConnection,
    ) -> StoreResult<Vec<StoredSurrogateModel>> {
        let rows = sqlx::query(
            "SELECT players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32
             FROM surrogate_models",
        )
        .fetch_all(conn)
        .await?;

        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let players: i32 = row.try_get(0)?;
            let metric: String = row.try_get(1)?;
            let raw_dim: i32 = row.try_get(2)?;
            let dim = usize::try_from(raw_dim).map_err(|_| {
                StoreError::InvalidData(format!("negative surrogate dim {raw_dim} in SQLite"))
            })?;
            let raw_n_obs: i32 = row.try_get(3)?;
            let n_obs = usize::try_from(raw_n_obs).map_err(|_| {
                StoreError::InvalidData(format!("negative surrogate n_obs {raw_n_obs} in SQLite"))
            })?;
            let tau2: f64 = row.try_get(4)?;
            let grand_mean: f64 = row.try_get(5)?;
            if !tau2.is_finite() || !grand_mean.is_finite() {
                return Err(StoreError::InvalidData(format!(
                    "non-finite surrogate scalar (tau2={tau2}, grand_mean={grand_mean}) for p={players} metric={metric}"
                )));
            }
            let beta_blob: Vec<u8> = row.try_get(6)?;
            let cov_blob: Option<Vec<u8>> = row.try_get(7)?;

            let beta = decode_beta_f32(&beta_blob, dim)?;
            let cov_beta = match cov_blob {
                Some(ref bytes) => decode_cov_upper_f32(bytes, dim)?,
                None => vec![0.0; dim * dim],
            };
            out.push(StoredSurrogateModel {
                players,
                metric,
                dim,
                n_obs,
                tau2,
                grand_mean,
                beta,
                cov_beta,
            });
        }
        Ok(out)
    }

    /// Reads recorded universal `RunMetadata` provenance entries from `runs` (if present).
    pub async fn read_runs(conn: &mut SqliteConnection) -> StoreResult<Vec<RunMetadata>> {
        let has_runs: Option<String> =
            sqlx::query("SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'runs'")
                .fetch_optional(&mut *conn)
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
        .fetch_all(&mut *conn)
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

    /// Reads all Pareto-flagged summary rows (`WHERE joint_pareto_std = 1`).
    pub async fn read_pareto_summary_configs(
        conn: &mut SqliteConnection,
    ) -> StoreResult<Vec<SqliteConfigSummaryRow>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            summary_select_cols!(),
            " FROM configs WHERE joint_pareto_std = 1"
        ))
        .fetch_all(conn)
        .await?;
        rows.iter().map(decode_summary_row).collect()
    }

    /// Reads top `limit` measured summary rows ordered by `joint_score_5p DESC`.
    pub async fn read_measured_summary_configs(
        conn: &mut SqliteConnection,
        limit: usize,
    ) -> StoreResult<Vec<SqliteConfigSummaryRow>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(concat!(
            "SELECT ",
            summary_select_cols!(),
            " FROM configs WHERE source = 'measured' ORDER BY joint_score_5p DESC LIMIT ?"
        ))
        .bind(limit as i64)
        .fetch_all(conn)
        .await?;
        rows.iter().map(decode_summary_row).collect()
    }

    /// Reads top `limit` non-measured (surrogate) summary rows ordered by `joint_score_5p DESC`.
    pub async fn read_non_measured_summary_configs(
        conn: &mut SqliteConnection,
        limit: usize,
    ) -> StoreResult<Vec<SqliteConfigSummaryRow>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(concat!(
            "SELECT ",
            summary_select_cols!(),
            " FROM configs WHERE source != 'measured' ORDER BY joint_score_5p DESC LIMIT ?"
        ))
        .bind(limit as i64)
        .fetch_all(conn)
        .await?;
        rows.iter().map(decode_summary_row).collect()
    }

    /// Reads summary rows for `keys` using chunked `IN (...)` batches (chunks of 256).
    pub async fn read_summary_configs_by_keys(
        conn: &mut SqliteConnection,
        keys: &[String],
    ) -> StoreResult<Vec<SqliteConfigSummaryRow>> {
        let mut out = Vec::with_capacity(keys.len());
        if keys.is_empty() {
            return Ok(out);
        }
        for chunk in keys.chunks(IN_CLAUSE_CHUNK_SIZE) {
            let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(concat!(
                "SELECT ",
                summary_select_cols!(),
                " FROM configs WHERE key IN ("
            ));
            {
                let mut sep = qb.separated(", ");
                for k in chunk {
                    sep.push_bind(k);
                }
            }
            qb.push(")");
            for row in qb.build().fetch_all(&mut *conn).await? {
                out.push(decode_summary_row(&row)?);
            }
        }
        Ok(out)
    }

    /// Reads `(key, detail_json)` pairs for `keys` using chunked `IN (...)` batches (chunks of 256).
    pub async fn read_config_details_by_keys(
        conn: &mut SqliteConnection,
        keys: &[String],
    ) -> StoreResult<Vec<(String, String)>> {
        let mut out = Vec::with_capacity(keys.len());
        if keys.is_empty() {
            return Ok(out);
        }
        for chunk in keys.chunks(IN_CLAUSE_CHUNK_SIZE) {
            let mut qb: QueryBuilder<Sqlite> =
                QueryBuilder::new("SELECT key, detail_json FROM configs WHERE key IN (");
            {
                let mut sep = qb.separated(", ");
                for k in chunk {
                    sep.push_bind(k);
                }
            }
            qb.push(")");
            for row in qb.build().fetch_all(&mut *conn).await? {
                out.push((row.try_get("key")?, row.try_get("detail_json")?));
            }
        }
        Ok(out)
    }

    /// Reads `target_curves` grouped by `config_key` (sorted deterministically by `(players, target)`)
    /// using chunked `IN (...)` batches (chunks of 256). Returns an empty map cleanly when the
    /// database has no `target_curves` table.
    pub async fn read_target_curves_by_keys(
        conn: &mut SqliteConnection,
        keys: &[String],
    ) -> StoreResult<HashMap<String, Vec<MpTargetCurveRecord>>> {
        let mut by_key: HashMap<String, Vec<MpTargetCurveRecord>> = HashMap::new();
        if keys.is_empty() {
            return Ok(by_key);
        }
        let has_table: Option<String> = sqlx::query(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'target_curves'",
        )
        .fetch_optional(&mut *conn)
        .await?
        .and_then(|r| r.try_get::<String, _>(0).ok());
        if has_table.is_none() {
            return Ok(by_key);
        }

        for chunk in keys.chunks(IN_CLAUSE_CHUNK_SIZE) {
            let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
                "SELECT config_key, players, target, n, is_opt, pm, se, ci90_lo, ci90_hi, \
                 turns, p95, sd_pct, skill, pacing, arc, fairness, loss_pct, p_ok, bgg_delta, joint_p \
                 FROM target_curves WHERE config_key IN (",
            );
            {
                let mut sep = qb.separated(", ");
                for k in chunk {
                    sep.push_bind(k);
                }
            }
            qb.push(") ORDER BY config_key, players, target");
            for r in qb.build().fetch_all(&mut *conn).await? {
                let cfg_key: String = r.try_get("config_key")?;
                by_key
                    .entry(cfg_key)
                    .or_default()
                    .push(MpTargetCurveRecord {
                        players: r.try_get("players")?,
                        target: r.try_get("target")?,
                        n: r.try_get("n")?,
                        is_opt: r.try_get::<i64, _>("is_opt")? != 0,
                        pm: r.try_get("pm")?,
                        se: r.try_get("se")?,
                        ci90_lo: r.try_get("ci90_lo")?,
                        ci90_hi: r.try_get("ci90_hi")?,
                        turns: r.try_get("turns")?,
                        p95: r.try_get::<Option<f64>, _>("p95")?,
                        sd_pct: r.try_get("sd_pct")?,
                        skill: r.try_get("skill")?,
                        pacing: r.try_get("pacing")?,
                        arc: r.try_get("arc")?,
                        fairness: r.try_get("fairness")?,
                        loss_pct: r.try_get("loss_pct")?,
                        p_ok: r.try_get("p_ok")?,
                        bgg_delta: r.try_get::<Option<f64>, _>("bgg_delta")?,
                        joint_p: r.try_get("joint_p")?,
                    });
            }
        }
        for rows in by_key.values_mut() {
            rows.sort_by_key(|p| (p.players, p.target));
        }
        Ok(by_key)
    }

    /// Reads compact axis columns + `avg_n` and `joint_score_5p` for all non-surrogate measured
    /// coherent `configs` rows (`avg_n >= 1`, zero JSON column deserialization).
    pub async fn read_measured_axis_scores(
        conn: &mut SqliteConnection,
    ) -> StoreResult<Vec<MpAxisScoreRow>> {
        let rows = sqlx::query(
            "SELECT board, hazard_move, fresh_hex, goal_swap, \
                    sanctuary_slot, sanctuary_mode, luck, philosophy_mode, \
                    command, stealth_mode, charm_mode, chapters_mode, \
                    side_hustle_mode, greed_reinvention, \
                    avg_n, joint_score_5p \
             FROM configs \
             WHERE source = 'measured' AND coherent = 1 AND avg_n >= 1",
        )
        .fetch_all(conn)
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let joint_score_5p: f64 = row.try_get("joint_score_5p")?;
            if !joint_score_5p.is_finite() {
                continue;
            }
            out.push(MpAxisScoreRow {
                board: row.try_get("board")?,
                hazard_move: row.try_get("hazard_move")?,
                fresh_hex: row.try_get("fresh_hex")?,
                goal_swap: row.try_get("goal_swap")?,
                sanctuary_slot: row.try_get("sanctuary_slot")?,
                sanctuary_mode: row.try_get("sanctuary_mode")?,
                luck: row.try_get("luck")?,
                philosophy_mode: row.try_get("philosophy_mode")?,
                command: row.try_get("command")?,
                stealth_mode: row.try_get("stealth_mode")?,
                charm_mode: row.try_get("charm_mode")?,
                chapters_mode: row.try_get("chapters_mode")?,
                side_hustle_mode: row.try_get("side_hustle_mode")?,
                greed_reinvention: row.try_get("greed_reinvention")?,
                avg_n: row.try_get("avg_n")?,
                joint_score_5p,
            });
        }
        Ok(out)
    }
}
