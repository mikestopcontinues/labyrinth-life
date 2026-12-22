//! `sqlx` SQLite WAL publisher for `v9-sweep.sqlite`, schema-identical to
//! `LLLab`'s `v9SqliteLoader.ts` (`meta`, `configs` with split summary/detail JSON,
//! and binary `Float32` BLOB `surrogate_models`).

use anyhow::{Context, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct SqliteConfigRow {
    pub key: String,
    pub id: String,
    pub label: String,
    pub board: String,
    pub turn_order: String,
    pub hazards: String,
    pub void_rule: String,
    pub hazard_move: String,
    pub luck: String,
    pub sanctuary_slot: String,
    pub sanctuary_mode: String,
    pub know_how_override: String,
    pub command: String,
    pub deck_exhaustion: String,
    pub target_seg: String,
    pub source: &'static str,
    pub coherent: i32,
    pub ok_all: i32,
    pub joint_pareto_std: i32,
    pub avg_n: i32,
    pub eb246: f64,
    pub eb5: f64,
    pub raw_ai: f64,
    pub coalition: f64,
    pub joint_score: f64,
    pub joint_score_5p: f64,
    pub loss_pct: f64,
    pub ded: f64,
    pub teach_min: f64,
    pub acq_score: f64,
    pub tags_json: String,
    pub axes_json: String,
    pub ai_json: String,
    pub audience_summary_json: String,
    pub bayes_json: String,
    pub detail_json: String,
}

#[derive(Debug, Clone)]
pub struct SqliteSurrogateRow {
    pub players: i32,
    pub metric: String,
    pub dim: i32,
    pub n_obs: i32,
    pub tau2: f64,
    pub grand_mean: f64,
    pub beta_f32: Vec<u8>,
    pub cov_upper_f32: Option<Vec<u8>>,
}

pub struct SweepSqliteWriter {
    pool: SqlitePool,
    publish_seq: i64,
}

impl SweepSqliteWriter {
    pub async fn open(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create parent dir for {}", db_path.display()))?;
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
            .await
            .with_context(|| format!("open SQLite WAL db at {}", db_path.display()))?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS meta (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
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
                turn_order            TEXT NOT NULL,
                hazards               TEXT NOT NULL,
                void_rule             TEXT NOT NULL,
                hazard_move           TEXT NOT NULL,
                luck                  TEXT NOT NULL,
                sanctuary_slot        TEXT NOT NULL,
                sanctuary_mode        TEXT NOT NULL,
                know_how_override     TEXT NOT NULL,
                command               TEXT NOT NULL,
                deck_exhaustion       TEXT NOT NULL,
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

        let existing_seq: Option<String> =
            sqlx::query("SELECT value FROM meta WHERE key = 'publishSeq'")
                .fetch_optional(&pool)
                .await?
                .and_then(|row| row.try_get::<String, _>(0).ok());
        let publish_seq = existing_seq
            .as_deref()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);

        Ok(Self { pool, publish_seq })
    }

    pub async fn publish_snapshot(
        &mut self,
        meta: &[(&str, String)],
        configs: &[SqliteConfigRow],
        surrogates: &[SqliteSurrogateRow],
        run_passive_checkpoint: bool,
    ) -> Result<i64> {
        self.publish_seq += 1;
        let seq = self.publish_seq;

        let mut tx = self.pool.begin().await?;

        let upsert_cfg_sql = "INSERT INTO configs(
            key, id, label, board, turn_order, hazards, void_rule, hazard_move, luck,
            sanctuary_slot, sanctuary_mode, know_how_override, command, deck_exhaustion, target_seg,
            source, coherent, ok_all, joint_pareto_std, avg_n,
            eb246, eb5, raw_ai, coalition, joint_score, joint_score_5p,
            loss_pct, ded, teach_min, acq_score, batch_seq,
            tags_json, axes_json, ai_json, audience_summary_json, bayes_json, detail_json
        ) VALUES (
            ?, ?, ?, ?, ?, ?, ?, ?, ?,
            ?, ?, ?, ?, ?, ?,
            ?, ?, ?, ?, ?,
            ?, ?, ?, ?, ?, ?,
            ?, ?, ?, ?, ?,
            ?, ?, ?, ?, ?, ?
        )
        ON CONFLICT(key) DO UPDATE SET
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
            detail_json = excluded.detail_json";

        for c in configs {
            sqlx::query(upsert_cfg_sql)
                .bind(&c.key)
                .bind(&c.id)
                .bind(&c.label)
                .bind(&c.board)
                .bind(&c.turn_order)
                .bind(&c.hazards)
                .bind(&c.void_rule)
                .bind(&c.hazard_move)
                .bind(&c.luck)
                .bind(&c.sanctuary_slot)
                .bind(&c.sanctuary_mode)
                .bind(&c.know_how_override)
                .bind(&c.command)
                .bind(&c.deck_exhaustion)
                .bind(&c.target_seg)
                .bind(c.source)
                .bind(c.coherent)
                .bind(c.ok_all)
                .bind(c.joint_pareto_std)
                .bind(c.avg_n)
                .bind(c.eb246)
                .bind(c.eb5)
                .bind(c.raw_ai)
                .bind(c.coalition)
                .bind(c.joint_score)
                .bind(c.joint_score_5p)
                .bind(c.loss_pct)
                .bind(c.ded)
                .bind(c.teach_min)
                .bind(c.acq_score)
                .bind(seq)
                .bind(&c.tags_json)
                .bind(&c.axes_json)
                .bind(&c.ai_json)
                .bind(&c.audience_summary_json)
                .bind(&c.bayes_json)
                .bind(&c.detail_json)
                .execute(&mut *tx)
                .await?;
        }

        sqlx::query("DELETE FROM configs WHERE batch_seq < ?")
            .bind(seq)
            .execute(&mut *tx)
            .await?;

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

        let upsert_meta_sql = "INSERT INTO meta(key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value";
        for (k, v) in meta {
            sqlx::query(upsert_meta_sql)
                .bind(*k)
                .bind(v)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query(upsert_meta_sql)
            .bind("publishSeq")
            .bind(seq.to_string())
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;

        if run_passive_checkpoint {
            let _ = sqlx::query("PRAGMA wal_checkpoint(PASSIVE)")
                .execute(&self.pool)
                .await;
        }
        Ok(seq)
    }

    pub async fn close(self, truncate_wal: bool) {
        if truncate_wal {
            let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
                .execute(&self.pool)
                .await;
        }
        self.pool.close().await;
    }
}
