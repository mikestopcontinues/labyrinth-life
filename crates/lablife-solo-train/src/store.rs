use anyhow::Result;
use lablife_solo::config::SoloConfig;
use lablife_solo_ai::{SoloEvalSummary, SoloScoreBreakdown};
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use std::path::Path;
use std::time::Duration;

pub async fn open_solo_db(path: &Path) -> Result<SqlitePool> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let opts = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(30));
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await?;
    init_schema(&pool).await?;
    Ok(pool)
}

async fn init_schema(pool: &SqlitePool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS solo_runs (
            run_id TEXT PRIMARY KEY,
            started_at TEXT NOT NULL,
            git_sha TEXT NOT NULL,
            host TEXT NOT NULL,
            games_per_tier INTEGER NOT NULL,
            notes TEXT NOT NULL
        )",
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
        )",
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
        )",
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
        )",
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
        )",
    )
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn insert_run(
    pool: &SqlitePool,
    run_id: &str,
    started_at: &str,
    git_sha: &str,
    host: &str,
    games_per_tier: i64,
    notes: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT OR REPLACE INTO solo_runs (run_id, started_at, git_sha, host, games_per_tier, notes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )
    .bind(run_id)
    .bind(started_at)
    .bind(git_sha)
    .bind(host)
    .bind(games_per_tier)
    .bind(notes)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn upsert_config(pool: &SqlitePool, cfg: &SoloConfig) -> Result<()> {
    let cid = cfg.config_id();
    let json = serde_json::to_string(cfg)?;
    sqlx::query(
        "INSERT OR REPLACE INTO solo_configs (config_id, archetype, label, is_control, config_json)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )
    .bind(cid)
    .bind(cfg.archetype.key())
    .bind(&cfg.label)
    .bind(i64::from(cfg.is_control))
    .bind(json)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn insert_eval(pool: &SqlitePool, run_id: &str, s: &SoloEvalSummary) -> Result<()> {
    let eval_id = format!("{run_id}:{}:{}", s.config_id, s.agent_tier);
    sqlx::query(
        "INSERT OR REPLACE INTO solo_evaluations (
            eval_id, run_id, config_id, agent_tier, num_games, win_rate, avg_turns,
            avg_progress_norm, zero_exit_rate, pure_rotary_rate, stall_rotary_rate, unique_coord_ratio, charm_cmd_pick_rate,
            charm_cmd_offer_rate, sanctuary_use_rate, clutch_rate, walking_dead_frac,
            avg_q_gap, avg_max_no_progress, min_power_pick_rate,
            defeat_reasons_json, power_offered_json, power_picked_json, mode_metrics_json
        ) VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7,
            ?8, ?9, ?10, ?11, ?12, ?13,
            ?14, ?15, ?16, ?17,
            ?18, ?19, ?20,
            ?21, ?22, ?23, ?24
        )",
    )
    .bind(eval_id)
    .bind(run_id)
    .bind(&s.config_id)
    .bind(&s.agent_tier)
    .bind(i64::from(s.num_games))
    .bind(f64::from(s.win_rate))
    .bind(f64::from(s.avg_turns))
    .bind(f64::from(s.avg_progress_norm))
    .bind(f64::from(s.zero_exit_rate))
    .bind(f64::from(s.pure_rotary_rate))
    .bind(f64::from(s.stall_rotary_rate))
    .bind(f64::from(s.unique_coord_ratio))
    .bind(f64::from(s.charm_cmd_pick_rate))
    .bind(f64::from(s.charm_cmd_offer_rate))
    .bind(f64::from(s.sanctuary_use_rate))
    .bind(f64::from(s.clutch_rate))
    .bind(f64::from(s.walking_dead_frac))
    .bind(f64::from(s.avg_q_gap))
    .bind(f64::from(s.avg_max_no_progress))
    .bind(f64::from(s.min_power_pick_rate))
    .bind(serde_json::to_string(&s.defeat_reasons)?)
    .bind(serde_json::to_string(&s.power_offered)?)
    .bind(serde_json::to_string(&s.power_picked)?)
    .bind(serde_json::to_string(&s.mode_metrics)?)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn insert_score(
    pool: &SqlitePool,
    run_id: &str,
    config_id: &str,
    sc: &SoloScoreBreakdown,
) -> Result<()> {
    sqlx::query(
        "INSERT OR REPLACE INTO solo_scores (
            run_id, config_id, total, sk, dr, tn, ae, sf, mn, pass_phase0, notes
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )
    .bind(run_id)
    .bind(config_id)
    .bind(f64::from(sc.total))
    .bind(f64::from(sc.sk))
    .bind(f64::from(sc.dr))
    .bind(f64::from(sc.tn))
    .bind(f64::from(sc.ae))
    .bind(f64::from(sc.sf))
    .bind(f64::from(sc.mn))
    .bind(i64::from(sc.pass_phase0))
    .bind(&sc.notes)
    .execute(pool)
    .await?;
    Ok(())
}

/// Persists a paired CRN ablation comparison into `solo_ablations`.
#[allow(clippy::too_many_arguments)]
pub async fn insert_ablation(
    pool: &SqlitePool,
    run_id: &str,
    base_config_id: &str,
    ablation_config_id: &str,
    ablation_kind: &str,
    win_rate_delta: f32,
    progress_delta: f32,
    policy_jsd: f32,
    num_seeds: u32,
) -> Result<()> {
    sqlx::query(
        "INSERT OR REPLACE INTO solo_ablations (
            run_id, base_config_id, ablation_config_id, ablation_kind,
            win_rate_delta, progress_delta, policy_jsd, num_seeds
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )
    .bind(run_id)
    .bind(base_config_id)
    .bind(ablation_config_id)
    .bind(ablation_kind)
    .bind(f64::from(win_rate_delta))
    .bind(f64::from(progress_delta))
    .bind(f64::from(policy_jsd))
    .bind(i64::from(num_seeds))
    .execute(pool)
    .await?;
    Ok(())
}

/// Flushes WAL cleanly before close so `rsync` of `solo-sweep.sqlite` alone captures all rows.
pub async fn checkpoint_and_close(pool: SqlitePool) -> Result<()> {
    lablife_lab::wal_checkpoint_truncate(&pool).await;
    pool.close().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn open_solo_db_handles_spaces_and_checkpoints_wal() {
        struct TestTempDir(std::path::PathBuf);
        impl TestTempDir {
            fn new(prefix: &str) -> Self {
                static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let base = std::env::temp_dir();
                let pid = std::process::id();
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                loop {
                    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let name = format!("{prefix} {pid} {nanos} {seq}");
                    let path = base.join(name);
                    match std::fs::create_dir(&path) {
                        Ok(()) => return Self(path),
                        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                        Err(err) => panic!("mkdir {}: {err}", path.display()),
                    }
                }
            }
        }
        impl Drop for TestTempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let dir = TestTempDir::new("lablife solo store test");
        let db_path = dir.0.join("solo wave5.sqlite");
        let pool = open_solo_db(&db_path).await.expect("open db");
        insert_run(
            &pool,
            "run-1",
            "2026-01-01T00:00:00Z",
            "abc123",
            "host",
            8,
            "test",
        )
        .await
        .expect("insert_run");
        let cfg = SoloConfig::shadow_hunt_baseline();
        upsert_config(&pool, &cfg).await.expect("upsert_config");
        checkpoint_and_close(pool).await.expect("checkpoint");
        assert!(db_path.exists());
    }
}
