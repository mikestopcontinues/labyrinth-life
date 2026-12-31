//! Regression test ensuring terminal high-priority `evaluate_custom_role` jobs never starve
//! newer low-priority terminal `generate_role_ideas` jobs past `LIMIT 40`.

use lablife_labd::config::LabdConfig;
use lablife_labd::jobs::RoleJobManager;
use sqlx::sqlite::SqlitePoolOptions;
use std::error::Error;
use std::path::PathBuf;
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn Error>>;

#[tokio::test]
async fn list_snapshot_orders_terminal_jobs_newest_first_without_priority_starvation() -> TestResult
{
    let dir = tempdir()?;
    let data = dir.path();
    let cfg = LabdConfig {
        data_dir: data.to_path_buf(),
        audience_dir: data.join("audience"),
        solo_dir: data.to_path_buf(),
        repo_root: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
        static_dir: None,
        solo_cosmo_host: None,
    };

    // Initialize schema via RoleJobManager::open, then insert 45 older priority-10 eval jobs
    // and 1 newer priority-0 generate_role_ideas failed job.
    let mgr = RoleJobManager::open(cfg.clone()).await?;
    let db_url = format!("sqlite://{}", data.join("lllab-jobs.sqlite").display());
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&db_url)
        .await?;

    for i in 0..45u32 {
        let ts = format!("2026-12-30T10:{i:02}:00Z");
        sqlx::query(
            "INSERT INTO jobs (id, kind, status, priority, payload_json, created_at, updated_at, finished_at)
             VALUES (?, 'evaluate_custom_role', 'succeeded', 10, '{}', ?, ?, ?)",
        )
        .bind(format!("eval-{i:02}"))
        .bind(&ts)
        .bind(&ts)
        .bind(&ts)
        .execute(&pool)
        .await?;
    }

    sqlx::query(
        "INSERT INTO jobs (id, kind, status, priority, payload_json, error, created_at, updated_at, finished_at)
         VALUES ('gen-latest-fail', 'generate_role_ideas', 'failed', 0, '{}', 'Anthropic 529 overloaded',
                 '2026-12-30T12:00:00Z', '2026-12-30T12:00:05Z', '2026-12-30T12:00:05Z')",
    )
    .execute(&pool)
    .await?;

    // Active jobs MUST still sort ahead of terminal jobs by priority DESC.
    sqlx::query(
        "INSERT INTO jobs (id, kind, status, priority, payload_json, created_at, updated_at)
         VALUES ('gen-queued', 'generate_role_ideas', 'queued', 0, '{}', '2026-12-30T11:59:00Z', '2026-12-30T11:59:00Z'),
                ('eval-queued', 'evaluate_custom_role', 'queued', 10, '{}', '2026-12-30T11:58:00Z', '2026-12-30T11:58:00Z')",
    )
    .execute(&pool)
    .await?;

    let snap = mgr.list_snapshot(40).await?;
    let jobs = snap["jobs"].as_array().ok_or("missing jobs array")?;
    assert_eq!(jobs.len(), 40);
    assert_eq!(jobs[0]["id"], "eval-queued");
    assert_eq!(jobs[1]["id"], "gen-queued");
    assert_eq!(
        jobs[2]["id"], "gen-latest-fail",
        "newer terminal generate_role_ideas job must precede older priority-10 evals"
    );
    assert_eq!(jobs[2]["error"], "Anthropic 529 overloaded");

    pool.close().await;
    Ok(())
}
