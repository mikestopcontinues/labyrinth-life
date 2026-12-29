use super::{
    SoloAblationRow, SoloConfigRow, SoloEvalRow, SoloScoreRow, SoloSqliteReader, SoloSummaryRow,
    validate_solo_ablation_finite, validate_solo_eval_finite, validate_solo_score_finite,
};
use crate::error::{StoreError, StoreResult};
use crate::io::{RunMetadata, wal_checkpoint_truncate};
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use std::path::Path;
use std::time::Duration;

/// Write handle for Solo (1P) SQLite WAL databases with `STRICT` tables, float validation,
/// and universal `RunMetadata` provenance recording.
pub struct SoloSqliteWriter {
    pool: SqlitePool,
}

impl SoloSqliteWriter {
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
            .busy_timeout(Duration::from_secs(30));
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await?;
        init_solo_schema(&pool).await?;
        Ok(Self { pool })
    }

    #[must_use]
    pub const fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Atomically persists both the canonical `solo_runs` row and full `RunMetadata` provenance
    /// into `runs` (keyed by `run_id`) inside one transaction.
    pub async fn insert_run(
        &self,
        run_id: &str,
        run_meta: &RunMetadata,
        games_per_tier: i64,
        notes: &str,
    ) -> StoreResult<()> {
        let mut tx = self.pool.begin().await?;

        sqlx::query(
            "INSERT OR REPLACE INTO solo_runs (run_id, started_at, git_sha, host, games_per_tier, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .bind(run_id)
        .bind(&run_meta.started_at)
        .bind(&run_meta.git_sha)
        .bind(&run_meta.host)
        .bind(games_per_tier)
        .bind(notes)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO runs(
                run_id, command, git_sha, git_dirty, started_at, host, config_hash,
                parent_model_sha256, rng_seed
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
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
        .bind(run_id)
        .bind(&run_meta.command)
        .bind(&run_meta.git_sha)
        .bind(i32::from(run_meta.git_dirty))
        .bind(&run_meta.started_at)
        .bind(&run_meta.host)
        .bind(&run_meta.config_hash)
        .bind(run_meta.parent_model_sha256.as_deref())
        .bind(run_meta.rng_seed.as_deref())
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(())
    }

    pub async fn upsert_config(&self, row: &SoloConfigRow) -> StoreResult<()> {
        sqlx::query(
            "INSERT OR REPLACE INTO solo_configs (config_id, archetype, label, is_control, config_json)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(&row.config_id)
        .bind(&row.archetype)
        .bind(&row.label)
        .bind(i64::from(row.is_control))
        .bind(&row.config_json)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn insert_eval(&self, row: &SoloEvalRow) -> StoreResult<()> {
        validate_solo_eval_finite(row)?;
        let eval_id = format!("{}:{}:{}", row.run_id, row.config_id, row.agent_tier);
        sqlx::query(
            "INSERT OR REPLACE INTO solo_evaluations (
                eval_id, run_id, config_id, agent_tier, num_games, win_rate, avg_turns,
                avg_progress_norm, zero_exit_rate, pure_rotary_rate, stall_rotary_rate,
                unique_coord_ratio, charm_cmd_pick_rate, charm_cmd_offer_rate,
                sanctuary_use_rate, clutch_rate, walking_dead_frac,
                avg_q_gap, avg_max_no_progress, min_power_pick_rate,
                defeat_reasons_json, power_offered_json, power_picked_json, mode_metrics_json
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11,
                ?12, ?13, ?14,
                ?15, ?16, ?17,
                ?18, ?19, ?20,
                ?21, ?22, ?23, ?24
            )",
        )
        .bind(eval_id)
        .bind(&row.run_id)
        .bind(&row.config_id)
        .bind(&row.agent_tier)
        .bind(row.num_games)
        .bind(row.win_rate)
        .bind(row.avg_turns)
        .bind(row.avg_progress_norm)
        .bind(row.zero_exit_rate)
        .bind(row.pure_rotary_rate)
        .bind(row.stall_rotary_rate)
        .bind(row.unique_coord_ratio)
        .bind(row.charm_cmd_pick_rate)
        .bind(row.charm_cmd_offer_rate)
        .bind(row.sanctuary_use_rate)
        .bind(row.clutch_rate)
        .bind(row.walking_dead_frac)
        .bind(row.avg_q_gap)
        .bind(row.avg_max_no_progress)
        .bind(row.min_power_pick_rate)
        .bind(&row.defeat_reasons_json)
        .bind(&row.power_offered_json)
        .bind(&row.power_picked_json)
        .bind(&row.mode_metrics_json)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn insert_score(&self, row: &SoloScoreRow) -> StoreResult<()> {
        validate_solo_score_finite(row)?;
        sqlx::query(
            "INSERT OR REPLACE INTO solo_scores (
                run_id, config_id, total, sk, dr, tn, ae, sf, mn, pass_phase0, notes
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .bind(&row.run_id)
        .bind(&row.config_id)
        .bind(row.total)
        .bind(row.sk)
        .bind(row.dr)
        .bind(row.tn)
        .bind(row.ae)
        .bind(row.sf)
        .bind(row.mn)
        .bind(i64::from(row.pass_phase0))
        .bind(&row.notes)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn insert_ablation(&self, row: &SoloAblationRow) -> StoreResult<()> {
        validate_solo_ablation_finite(row)?;
        sqlx::query(
            "INSERT OR REPLACE INTO solo_ablations (
                run_id, base_config_id, ablation_config_id, ablation_kind,
                win_rate_delta, progress_delta, policy_jsd, num_seeds
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(&row.run_id)
        .bind(&row.base_config_id)
        .bind(&row.ablation_config_id)
        .bind(&row.ablation_kind)
        .bind(row.win_rate_delta)
        .bind(row.progress_delta)
        .bind(row.policy_jsd)
        .bind(row.num_seeds)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn read_summary_rows(&self, limit: usize) -> StoreResult<Vec<SoloSummaryRow>> {
        let mut conn = self.pool.acquire().await?;
        SoloSqliteReader::read_summary_rows(&mut conn, limit).await
    }

    /// Flushes WAL cleanly before close so single-file copies of `solo-*.sqlite` capture all rows.
    pub async fn close(self, truncate_wal: bool) {
        if truncate_wal {
            wal_checkpoint_truncate(&self.pool).await;
        }
        self.pool.close().await;
    }
}

async fn init_solo_schema(pool: &SqlitePool) -> StoreResult<()> {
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
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS solo_runs (
            run_id TEXT PRIMARY KEY,
            started_at TEXT NOT NULL,
            git_sha TEXT NOT NULL,
            host TEXT NOT NULL,
            games_per_tier INTEGER NOT NULL,
            notes TEXT NOT NULL
        ) STRICT",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS solo_configs (
            config_id TEXT PRIMARY KEY,
            archetype TEXT NOT NULL,
            label TEXT NOT NULL,
            is_control INTEGER NOT NULL,
            config_json TEXT NOT NULL
        ) STRICT",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS solo_evaluations (
            eval_id TEXT PRIMARY KEY,
            run_id TEXT NOT NULL,
            config_id TEXT NOT NULL,
            agent_tier TEXT NOT NULL,
            num_games INTEGER NOT NULL,
            win_rate REAL NOT NULL,
            avg_turns REAL NOT NULL,
            avg_progress_norm REAL NOT NULL,
            zero_exit_rate REAL NOT NULL,
            pure_rotary_rate REAL NOT NULL,
            stall_rotary_rate REAL NOT NULL,
            unique_coord_ratio REAL NOT NULL,
            charm_cmd_pick_rate REAL NOT NULL,
            charm_cmd_offer_rate REAL NOT NULL,
            sanctuary_use_rate REAL NOT NULL,
            clutch_rate REAL NOT NULL,
            walking_dead_frac REAL NOT NULL,
            avg_q_gap REAL NOT NULL,
            avg_max_no_progress REAL NOT NULL,
            min_power_pick_rate REAL NOT NULL,
            defeat_reasons_json TEXT NOT NULL,
            power_offered_json TEXT NOT NULL,
            power_picked_json TEXT NOT NULL,
            mode_metrics_json TEXT NOT NULL
        ) STRICT",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS solo_scores (
            run_id TEXT NOT NULL,
            config_id TEXT NOT NULL,
            total REAL NOT NULL,
            sk REAL NOT NULL,
            dr REAL NOT NULL,
            tn REAL NOT NULL,
            ae REAL NOT NULL,
            sf REAL NOT NULL,
            mn REAL NOT NULL,
            pass_phase0 INTEGER NOT NULL,
            notes TEXT NOT NULL,
            PRIMARY KEY (run_id, config_id)
        ) STRICT",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS solo_ablations (
            run_id TEXT NOT NULL,
            base_config_id TEXT NOT NULL,
            ablation_config_id TEXT NOT NULL,
            ablation_kind TEXT NOT NULL,
            win_rate_delta REAL NOT NULL,
            progress_delta REAL NOT NULL,
            policy_jsd REAL NOT NULL,
            num_seeds INTEGER NOT NULL,
            PRIMARY KEY (run_id, base_config_id, ablation_config_id)
        ) STRICT",
    )
    .execute(pool)
    .await?;

    Ok(())
}
