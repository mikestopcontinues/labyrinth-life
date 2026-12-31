use super::{
    IN_CLAUSE_CHUNK_SIZE, MP_SWEEP_SCHEMA_META_KEY, MP_SWEEP_SCHEMA_VERSION, PublishSummary,
    SqliteConfigRow, SqliteSurrogateRow, SqliteTargetCurveRow, SweepSqliteReader, hash_config_row,
    hash_curve_row, validate_snapshot_finite,
};
use crate::error::{StoreError, StoreResult};
use crate::io::{RunMetadata, wal_checkpoint_truncate};
use lablife_core::FNV1A_64_OFFSET;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{QueryBuilder, Row, Sqlite, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

pub struct SweepSqliteWriter {
    pool: SqlitePool,
    publish_seq: i64,
    first_publish_done: bool,
    published_config_hashes: HashMap<String, u64>,
    published_curve_hashes: HashMap<String, u64>,
}

impl SweepSqliteWriter {
    pub async fn open(db_path: &Path) -> StoreResult<Self> {
        if let Some(parent) = db_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|err| StoreError::io("create parent dir", parent, err))?;
        }
        let opts = SqliteConnectOptions::new()
            .filename(db_path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_millis(5000))
            .pragma("journal_size_limit", "67108864")
            .pragma("temp_store", "MEMORY");

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await?;

        // Fail closed before creating or mutating any tables when opening a non-empty legacy DB
        // (e.g., an unarchived `v12` 23-axis `mp-sweep.sqlite`).
        let existing_tables: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        )
        .fetch_one(&pool)
        .await?;
        if existing_tables > 0 {
            let mut conn = pool.acquire().await?;
            if let Err(err) = SweepSqliteReader::verify_schema_version(&mut conn).await {
                drop(conn);
                pool.close().await;
                return Err(StoreError::InvalidData(format!(
                    "incompatible MP sweep DB at {}: {err}",
                    db_path.display()
                )));
            }
        }

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS meta (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            ) STRICT",
        )
        .execute(&pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS runs (
                run_id              TEXT PRIMARY KEY,
                command             TEXT NOT NULL,
                git_sha             TEXT NOT NULL,
                git_dirty           INTEGER NOT NULL,
                started_at          TEXT NOT NULL,
                host                TEXT NOT NULL,
                config_hash         TEXT NOT NULL,
                parent_model_sha256 TEXT,
                rng_seed            TEXT
            ) STRICT",
        )
        .execute(&pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS configs (
                key                   TEXT PRIMARY KEY,
                id                    TEXT NOT NULL,
                label                 TEXT NOT NULL,
                board                 TEXT NOT NULL,
                hazard_move           TEXT NOT NULL,
                fresh_hex             TEXT NOT NULL,
                goal_swap             TEXT NOT NULL,
                sanctuary_slot        TEXT NOT NULL,
                sanctuary_mode        TEXT NOT NULL,
                luck                  TEXT NOT NULL,
                philosophy_mode       TEXT NOT NULL,
                command               TEXT NOT NULL,
                stealth_mode          TEXT NOT NULL,
                charm_mode            TEXT NOT NULL,
                chapters_mode         TEXT NOT NULL,
                side_hustle_mode      TEXT NOT NULL,
                greed_reinvention     TEXT NOT NULL,
                target_seg            TEXT NOT NULL,
                source                TEXT NOT NULL,
                coherent              INTEGER NOT NULL,
                ok_all                INTEGER NOT NULL,
                joint_pareto_std      INTEGER NOT NULL,
                avg_n                 INTEGER NOT NULL,
                eb246                 REAL NOT NULL,
                eb5                   REAL NOT NULL,
                raw_ai                REAL NOT NULL,
                coalition             REAL NOT NULL,
                joint_score           REAL NOT NULL,
                joint_score_5p        REAL NOT NULL,
                loss_pct              REAL NOT NULL,
                ded                   REAL NOT NULL,
                teach_min             REAL NOT NULL,
                acq_score             REAL NOT NULL,
                batch_seq             INTEGER NOT NULL,
                tags_json             TEXT NOT NULL,
                axes_json             TEXT NOT NULL,
                ai_json               TEXT NOT NULL,
                audience_summary_json TEXT NOT NULL,
                bayes_json            TEXT NOT NULL,
                detail_json           TEXT NOT NULL
            ) STRICT",
        )
        .execute(&pool)
        .await?;

        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_configs_board_joint5
             ON configs(board, coherent, ok_all, joint_score_5p DESC)",
        )
        .execute(&pool)
        .await?;
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_configs_source_joint5
             ON configs(source, joint_score_5p DESC)",
        )
        .execute(&pool)
        .await?;
        sqlx::query("CREATE INDEX IF NOT EXISTS idx_configs_batch_seq ON configs(batch_seq)")
            .execute(&pool)
            .await?;
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_configs_pareto
             ON configs(joint_pareto_std) WHERE joint_pareto_std = 1",
        )
        .execute(&pool)
        .await?;
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_configs_non_measured_joint5
             ON configs(joint_score_5p DESC) WHERE source != 'measured'",
        )
        .execute(&pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS surrogate_models (
                players       INTEGER NOT NULL,
                metric        TEXT NOT NULL,
                dim           INTEGER NOT NULL,
                n_obs         INTEGER NOT NULL,
                tau2          REAL NOT NULL,
                grand_mean    REAL NOT NULL,
                beta_f32      BLOB NOT NULL,
                cov_upper_f32 BLOB,
                PRIMARY KEY (players, metric)
            ) STRICT",
        )
        .execute(&pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS target_curves (
                config_key TEXT NOT NULL,
                players    INTEGER NOT NULL,
                target     INTEGER NOT NULL,
                n          INTEGER NOT NULL,
                is_opt     INTEGER NOT NULL,
                pm         REAL NOT NULL,
                se         REAL NOT NULL,
                ci90_lo    REAL NOT NULL,
                ci90_hi    REAL NOT NULL,
                turns      REAL NOT NULL,
                p95        REAL NOT NULL,
                sd_pct     REAL NOT NULL,
                skill      REAL NOT NULL,
                pacing     REAL NOT NULL,
                arc        REAL NOT NULL,
                fairness   REAL NOT NULL,
                loss_pct   REAL NOT NULL,
                p_ok       REAL NOT NULL,
                bgg_delta  REAL NOT NULL,
                joint_p    REAL NOT NULL,
                PRIMARY KEY (config_key, players, target)
            ) WITHOUT ROWID, STRICT",
        )
        .execute(&pool)
        .await?;

        sqlx::query(
            "INSERT INTO meta(key, value) VALUES (?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(MP_SWEEP_SCHEMA_META_KEY)
        .bind(MP_SWEEP_SCHEMA_VERSION.to_string())
        .execute(&pool)
        .await?;

        let existing_seq: Option<String> =
            sqlx::query("SELECT value FROM meta WHERE key = 'publishSeq'")
                .fetch_optional(&pool)
                .await?
                .and_then(|row| row.try_get::<String, _>(0).ok());
        let publish_seq = existing_seq
            .as_deref()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);

        Ok(Self {
            pool,
            publish_seq,
            first_publish_done: false,
            published_config_hashes: HashMap::new(),
            published_curve_hashes: HashMap::new(),
        })
    }

    #[must_use]
    pub const fn publish_seq(&self) -> i64 {
        self.publish_seq
    }

    #[must_use]
    pub const fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Records a universal `RunMetadata` provenance entry in `runs` and updates `meta.lastRunId`.
    pub async fn record_run_metadata(&self, run: &RunMetadata) -> StoreResult<()> {
        sqlx::query(
            "INSERT INTO runs(
                run_id, command, git_sha, git_dirty, started_at, host, config_hash,
                parent_model_sha256, rng_seed
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(run_id) DO UPDATE SET
                command = excluded.command,
                git_sha = excluded.git_sha,
                git_dirty = excluded.git_dirty,
                started_at = excluded.started_at,
                host = excluded.host,
                config_hash = excluded.config_hash,
                parent_model_sha256 = excluded.parent_model_sha256,
                rng_seed = excluded.rng_seed",
        )
        .bind(&run.run_id)
        .bind(&run.command)
        .bind(&run.git_sha)
        .bind(i32::from(run.git_dirty))
        .bind(&run.started_at)
        .bind(&run.host)
        .bind(&run.config_hash)
        .bind(run.parent_model_sha256.as_deref())
        .bind(run.rng_seed.as_deref())
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "INSERT INTO meta(key, value) VALUES ('lastRunId', ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(&run.run_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn publish_snapshot(
        &mut self,
        meta: &[(&str, String)],
        configs: &[SqliteConfigRow],
        surrogates: &[SqliteSurrogateRow],
        target_curves: &[SqliteTargetCurveRow],
        run_passive_checkpoint: bool,
    ) -> StoreResult<PublishSummary> {
        validate_snapshot_finite(configs, surrogates, target_curves)?;
        let expected_schema = MP_SWEEP_SCHEMA_VERSION.to_string();
        for (k, v) in meta {
            if *k == MP_SWEEP_SCHEMA_META_KEY && *v != expected_schema {
                return Err(StoreError::Validation(format!(
                    "refusing to overwrite meta.{MP_SWEEP_SCHEMA_META_KEY} with '{v}' (expected '{expected_schema}')"
                )));
            }
        }
        self.publish_seq += 1;
        let seq = self.publish_seq;

        let mut next_config_hashes: HashMap<String, u64> = HashMap::with_capacity(configs.len());
        let mut dirty_configs: Vec<&SqliteConfigRow> = Vec::new();
        for c in configs {
            let h = hash_config_row(c);
            let unchanged = self.first_publish_done
                && self.published_config_hashes.get(&c.key).copied() == Some(h);
            next_config_hashes.insert(c.key.clone(), h);
            if !unchanged {
                dirty_configs.push(c);
            }
        }
        let removed_config_keys: Vec<String> = if self.first_publish_done {
            self.published_config_hashes
                .keys()
                .filter(|k| !next_config_hashes.contains_key(*k))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        // Group and sort each config's target curves deterministically by `(players, target)`
        // before dirty-hashing so input row ordering never causes spurious delete/re-insert churn.
        let mut curves_by_key: HashMap<&str, Vec<&SqliteTargetCurveRow>> = HashMap::new();
        for tc in target_curves {
            curves_by_key
                .entry(tc.config_key.as_str())
                .or_default()
                .push(tc);
        }
        let mut next_curve_hashes: HashMap<String, u64> =
            HashMap::with_capacity(curves_by_key.len());
        for (config_key, mut rows) in curves_by_key {
            rows.sort_by_key(|tc| (tc.players, tc.target));
            let mut h = FNV1A_64_OFFSET;
            for tc in rows {
                h = hash_curve_row(h, tc);
            }
            next_curve_hashes.insert(config_key.to_owned(), h);
        }

        let mut dirty_curve_keys: HashSet<String> = HashSet::new();
        for (k, &h) in &next_curve_hashes {
            let unchanged =
                self.first_publish_done && self.published_curve_hashes.get(k).copied() == Some(h);
            if !unchanged {
                dirty_curve_keys.insert(k.clone());
            }
        }
        let removed_curve_keys: Vec<String> = if self.first_publish_done {
            self.published_curve_hashes
                .keys()
                .filter(|k| !next_curve_hashes.contains_key(*k))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        let mut tx = self.pool.begin().await?;

        for chunk in dirty_configs.chunks(200) {
            let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
                "INSERT INTO configs(
                    key, id, label, board, hazard_move, fresh_hex, goal_swap,
                    sanctuary_slot, sanctuary_mode, luck, philosophy_mode,
                    command, stealth_mode, charm_mode, chapters_mode,
                    side_hustle_mode, greed_reinvention, target_seg,
                    source, coherent, ok_all, joint_pareto_std, avg_n,
                    eb246, eb5, raw_ai, coalition, joint_score, joint_score_5p,
                    loss_pct, ded, teach_min, acq_score, batch_seq,
                    tags_json, axes_json, ai_json, audience_summary_json, bayes_json, detail_json
                ) ",
            );
            qb.push_values(chunk, |mut b, c| {
                b.push_bind(&c.key)
                    .push_bind(&c.id)
                    .push_bind(&c.label)
                    .push_bind(&c.board)
                    .push_bind(&c.hazard_move)
                    .push_bind(&c.fresh_hex)
                    .push_bind(&c.goal_swap)
                    .push_bind(&c.sanctuary_slot)
                    .push_bind(&c.sanctuary_mode)
                    .push_bind(&c.luck)
                    .push_bind(&c.philosophy_mode)
                    .push_bind(&c.command)
                    .push_bind(&c.stealth_mode)
                    .push_bind(&c.charm_mode)
                    .push_bind(&c.chapters_mode)
                    .push_bind(&c.side_hustle_mode)
                    .push_bind(&c.greed_reinvention)
                    .push_bind(&c.target_seg)
                    .push_bind(c.source)
                    .push_bind(c.coherent)
                    .push_bind(c.ok_all)
                    .push_bind(c.joint_pareto_std)
                    .push_bind(c.avg_n)
                    .push_bind(c.eb246)
                    .push_bind(c.eb5)
                    .push_bind(c.raw_ai)
                    .push_bind(c.coalition)
                    .push_bind(c.joint_score)
                    .push_bind(c.joint_score_5p)
                    .push_bind(c.loss_pct)
                    .push_bind(c.ded)
                    .push_bind(c.teach_min)
                    .push_bind(c.acq_score)
                    .push_bind(seq)
                    .push_bind(&c.tags_json)
                    .push_bind(&c.axes_json)
                    .push_bind(&c.ai_json)
                    .push_bind(&c.audience_summary_json)
                    .push_bind(&c.bayes_json)
                    .push_bind(&c.detail_json);
            });
            qb.push(
                " ON CONFLICT(key) DO UPDATE SET
                    id = excluded.id,
                    label = excluded.label,
                    source = excluded.source,
                    coherent = excluded.coherent,
                    ok_all = excluded.ok_all,
                    joint_pareto_std = excluded.joint_pareto_std,
                    avg_n = excluded.avg_n,
                    eb246 = excluded.eb246,
                    eb5 = excluded.eb5,
                    raw_ai = excluded.raw_ai,
                    coalition = excluded.coalition,
                    joint_score = excluded.joint_score,
                    joint_score_5p = excluded.joint_score_5p,
                    loss_pct = excluded.loss_pct,
                    ded = excluded.ded,
                    teach_min = excluded.teach_min,
                    acq_score = excluded.acq_score,
                    batch_seq = excluded.batch_seq,
                    tags_json = excluded.tags_json,
                    axes_json = excluded.axes_json,
                    ai_json = excluded.ai_json,
                    audience_summary_json = excluded.audience_summary_json,
                    bayes_json = excluded.bayes_json,
                    detail_json = excluded.detail_json",
            );
            qb.build().execute(&mut *tx).await?;
        }

        if self.first_publish_done {
            for chunk in removed_config_keys.chunks(IN_CLAUSE_CHUNK_SIZE) {
                let mut qb: QueryBuilder<Sqlite> =
                    QueryBuilder::new("DELETE FROM configs WHERE key IN (");
                let mut sep = qb.separated(", ");
                for k in chunk {
                    sep.push_bind(k);
                }
                sep.push_unseparated(")");
                qb.build().execute(&mut *tx).await?;
            }
        } else {
            sqlx::query("DELETE FROM configs WHERE batch_seq < ?")
                .bind(seq)
                .execute(&mut *tx)
                .await?;
        }

        sqlx::query("DELETE FROM surrogate_models")
            .execute(&mut *tx)
            .await?;

        for s in surrogates {
            sqlx::query(
                "INSERT INTO surrogate_models(players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(s.players)
            .bind(&s.metric)
            .bind(s.dim)
            .bind(s.n_obs)
            .bind(s.tau2)
            .bind(s.grand_mean)
            .bind(&s.beta_f32)
            .bind(s.cov_upper_f32.as_deref())
            .execute(&mut *tx)
            .await?;
        }

        if self.first_publish_done {
            let mut keys_to_purge: Vec<&str> =
                Vec::with_capacity(removed_curve_keys.len() + dirty_curve_keys.len());
            for k in &removed_curve_keys {
                keys_to_purge.push(k.as_str());
            }
            for k in &dirty_curve_keys {
                keys_to_purge.push(k.as_str());
            }
            for chunk in keys_to_purge.chunks(IN_CLAUSE_CHUNK_SIZE) {
                let mut qb: QueryBuilder<Sqlite> =
                    QueryBuilder::new("DELETE FROM target_curves WHERE config_key IN (");
                let mut sep = qb.separated(", ");
                for &k in chunk {
                    sep.push_bind(k);
                }
                sep.push_unseparated(")");
                qb.build().execute(&mut *tx).await?;
            }
        } else {
            sqlx::query("DELETE FROM target_curves")
                .execute(&mut *tx)
                .await?;
        }

        let dirty_curves: Vec<&SqliteTargetCurveRow> = if self.first_publish_done {
            target_curves
                .iter()
                .filter(|tc| dirty_curve_keys.contains(&tc.config_key))
                .collect()
        } else {
            target_curves.iter().collect()
        };

        for chunk in dirty_curves.chunks(400) {
            let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
                "INSERT INTO target_curves(
                    config_key, players, target, n, is_opt, pm, se, ci90_lo, ci90_hi,
                    turns, p95, sd_pct, skill, pacing, arc, fairness, loss_pct, p_ok, bgg_delta, joint_p
                ) ",
            );
            qb.push_values(chunk, |mut b, tc| {
                b.push_bind(&tc.config_key)
                    .push_bind(tc.players)
                    .push_bind(tc.target)
                    .push_bind(tc.n)
                    .push_bind(tc.is_opt)
                    .push_bind(tc.pm)
                    .push_bind(tc.se)
                    .push_bind(tc.ci90_lo)
                    .push_bind(tc.ci90_hi)
                    .push_bind(tc.turns)
                    .push_bind(tc.p95)
                    .push_bind(tc.sd_pct)
                    .push_bind(tc.skill)
                    .push_bind(tc.pacing)
                    .push_bind(tc.arc)
                    .push_bind(tc.fairness)
                    .push_bind(tc.loss_pct)
                    .push_bind(tc.p_ok)
                    .push_bind(tc.bgg_delta)
                    .push_bind(tc.joint_p);
            });
            qb.build().execute(&mut *tx).await?;
        }

        let upsert_meta_sql = "INSERT INTO meta(key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value";
        for (k, v) in meta {
            sqlx::query(upsert_meta_sql)
                .bind(*k)
                .bind(v)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query(upsert_meta_sql)
            .bind(MP_SWEEP_SCHEMA_META_KEY)
            .bind(expected_schema)
            .execute(&mut *tx)
            .await?;
        sqlx::query(upsert_meta_sql)
            .bind("publishSeq")
            .bind(seq.to_string())
            .execute(&mut *tx)
            .await?;

        let dirty_config_count = dirty_configs.len();
        let dirty_curve_count = dirty_curves.len();
        tx.commit().await?;

        self.published_config_hashes = next_config_hashes;
        self.published_curve_hashes = next_curve_hashes;
        self.first_publish_done = true;

        if run_passive_checkpoint {
            let _ = sqlx::query("PRAGMA wal_checkpoint(PASSIVE)")
                .execute(&self.pool)
                .await;
        }
        Ok(PublishSummary {
            seq,
            dirty_configs: dirty_config_count,
            dirty_curves: dirty_curve_count,
        })
    }

    pub async fn close(self, truncate_wal: bool) {
        if truncate_wal {
            wal_checkpoint_truncate(&self.pool).await;
        }
        self.pool.close().await;
    }
}
