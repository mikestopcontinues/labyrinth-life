//! Integrated SQLite WAL role-job queue (`lllab-jobs.sqlite`) + serialized in-process async
//! worker invoking `lablife-jury` with RAII lease/temp-file cleanup and subprocess cancellation.

mod exec;

use crate::config::LabdConfig;
use crate::error::{LabdError, LabdResult};
pub use exec::{DEFAULT_ROLE_JOB_TIMEOUT_SECS, JobStatus, is_valid_card_id};
use exec::{
    JuryExecOutcome, extract_last_json_line, job_row_to_json, prepare_jury_args,
    resolve_role_job_timeout, run_jury_subprocess,
};
use jiff::Timestamp;
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tokio::sync::{Mutex as AsyncMutex, oneshot};

pub const JOBS_SQLITE_FILENAME: &str = "lllab-jobs.sqlite";

static JOB_SEQ: AtomicU64 = AtomicU64::new(0);

struct ActiveJobHandle {
    job_id: String,
    cancel_tx: Option<oneshot::Sender<()>>,
}

/// RAII lease registering a running job's cancel channel in `active_job` and clearing it on drop.
struct ActiveJobLease<'a> {
    active_job: &'a StdMutex<Option<ActiveJobHandle>>,
    job_id: String,
}

impl<'a> ActiveJobLease<'a> {
    fn acquire(
        active_job: &'a StdMutex<Option<ActiveJobHandle>>,
        job_id: String,
    ) -> (Self, oneshot::Receiver<()>) {
        let (cancel_tx, cancel_rx) = oneshot::channel();
        {
            let mut active = active_job
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *active = Some(ActiveJobHandle {
                job_id: job_id.clone(),
                cancel_tx: Some(cancel_tx),
            });
        }
        (Self { active_job, job_id }, cancel_rx)
    }
}

impl Drop for ActiveJobLease<'_> {
    fn drop(&mut self) {
        let mut active = self
            .active_job
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active.as_ref().is_some_and(|h| h.job_id == self.job_id) {
            *active = None;
        }
    }
}

pub struct RoleJobManager {
    pool: SqlitePool,
    cfg: LabdConfig,
    started_at: String,
    job_timeout: Duration,
    exec_lock: AsyncMutex<()>,
    active_job: StdMutex<Option<ActiveJobHandle>>,
    shutting_down: AtomicBool,
}

impl RoleJobManager {
    pub async fn open(cfg: LabdConfig) -> LabdResult<Arc<Self>> {
        Self::open_with_timeout(cfg, resolve_role_job_timeout()).await
    }

    pub async fn open_with_timeout(
        cfg: LabdConfig,
        job_timeout: Duration,
    ) -> LabdResult<Arc<Self>> {
        std::fs::create_dir_all(&cfg.data_dir).map_err(|source| LabdError::Io {
            path: cfg.data_dir.display().to_string(),
            source,
        })?;
        let db_path = cfg.data_dir.join(JOBS_SQLITE_FILENAME);
        let opts = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_millis(5000));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS jobs (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                status TEXT NOT NULL,
                priority INTEGER NOT NULL DEFAULT 0,
                dedupe_key TEXT,
                payload_json TEXT NOT NULL,
                progress_json TEXT,
                result_json TEXT,
                error TEXT,
                worker_pid INTEGER,
                created_at TEXT NOT NULL,
                started_at TEXT,
                updated_at TEXT NOT NULL,
                finished_at TEXT
            )",
        )
        .execute(&pool)
        .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS worker_heartbeat (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                pid INTEGER NOT NULL,
                started_at TEXT NOT NULL,
                heartbeat_at TEXT NOT NULL,
                current_job_id TEXT
            )",
        )
        .execute(&pool)
        .await?;

        // Any queued/running jobs left in SQLite from a previous daemon instance are orphaned.
        let now = Timestamp::now().to_string();
        sqlx::query(
            "UPDATE jobs SET status = ?, error = 'interrupted by daemon restart',
             updated_at = ?, finished_at = ?
             WHERE status IN (?, ?)",
        )
        .bind(JobStatus::Failed.as_str())
        .bind(&now)
        .bind(&now)
        .bind(JobStatus::Queued.as_str())
        .bind(JobStatus::Running.as_str())
        .execute(&pool)
        .await?;

        let mgr = Arc::new(Self {
            pool,
            cfg,
            started_at: now,
            job_timeout,
            exec_lock: AsyncMutex::new(()),
            active_job: StdMutex::new(None),
            shutting_down: AtomicBool::new(false),
        });
        mgr.touch_heartbeat(None).await?;
        Ok(mgr)
    }

    async fn touch_heartbeat(&self, current_job_id: Option<&str>) -> LabdResult<()> {
        let now = Timestamp::now().to_string();
        sqlx::query(
            "INSERT INTO worker_heartbeat (id, pid, started_at, heartbeat_at, current_job_id)
             VALUES (1, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               pid = excluded.pid,
               started_at = excluded.started_at,
               heartbeat_at = excluded.heartbeat_at,
               current_job_id = excluded.current_job_id",
        )
        .bind(i64::from(std::process::id()))
        .bind(&self.started_at)
        .bind(&now)
        .bind(current_job_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// `GET /api/roles/jobs` (strictly read-only; never clobbers running job heartbeat).
    pub async fn list_snapshot(&self, limit: i64) -> LabdResult<Value> {
        let rows = sqlx::query(
            "SELECT * FROM jobs ORDER BY
             CASE status WHEN 'running' THEN 0 WHEN 'queued' THEN 1 ELSE 2 END,
             CASE WHEN status IN ('running', 'queued') THEN priority ELSE 0 END DESC,
             created_at DESC LIMIT ?",
        )
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await?;
        let jobs: Vec<Value> = rows.iter().filter_map(job_row_to_json).collect();

        let hb = sqlx::query(
            "SELECT pid, started_at, heartbeat_at, current_job_id FROM worker_heartbeat WHERE id = 1",
        )
        .fetch_optional(&self.pool)
        .await?;
        let worker = if let Some(r) = hb {
            json!({
                "alive": true,
                "pid": r.try_get::<i64, _>("pid").ok(),
                "startedAt": r.try_get::<String, _>("started_at").ok(),
                "heartbeatAt": r.try_get::<String, _>("heartbeat_at").ok(),
                "currentJobId": r.try_get::<Option<String>, _>("current_job_id").ok().flatten(),
            })
        } else {
            json!({
                "alive": true,
                "pid": std::process::id(),
                "startedAt": self.started_at,
                "heartbeatAt": Timestamp::now().to_string(),
                "currentJobId": null,
            })
        };
        Ok(json!({ "worker": worker, "jobs": jobs }))
    }

    /// `POST /api/roles/jobs/eval`
    pub async fn enqueue_eval(self: &Arc<Self>, input: &Value) -> LabdResult<Value> {
        let card_id = input
            .get("cardId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| is_valid_card_id(s))
            .ok_or_else(|| LabdError::BadRequest("cardId must match base-NNN".to_owned()))?;
        let custom_text = input
            .get("customText")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().count() <= 140)
            .ok_or_else(|| LabdError::BadRequest("customText must be 1..=140 chars".to_owned()))?;
        let dedupe = format!("eval:{card_id}:{}", custom_text.to_lowercase());
        let payload = json!({ "cardId": card_id, "customText": custom_text });
        self.enqueue_common("evaluate_custom_role", 10, &dedupe, &payload)
            .await
    }

    /// `POST /api/roles/jobs/generate`
    pub async fn enqueue_generate(self: &Arc<Self>, input: &Value) -> LabdResult<Value> {
        let raw_arr = input
            .get("cardIds")
            .and_then(Value::as_array)
            .ok_or_else(|| LabdError::BadRequest("cardIds must be an array".to_owned()))?;
        if raw_arr.is_empty() || raw_arr.len() > 120 {
            return Err(LabdError::BadRequest(
                "cardIds must contain 1..=120 cards".to_owned(),
            ));
        }
        let mut card_ids = Vec::with_capacity(raw_arr.len());
        for item in raw_arr {
            let cid = item
                .as_str()
                .map(str::trim)
                .filter(|s| is_valid_card_id(s))
                .ok_or_else(|| {
                    LabdError::BadRequest("every cardId must match base-NNN".to_owned())
                })?;
            card_ids.push(cid.to_owned());
        }
        let ideas_per_card = input
            .get("ideasPerCard")
            .and_then(Value::as_u64)
            .unwrap_or(6)
            .clamp(1, 12);
        let active_map = input
            .get("activeFlatNamesByCard")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let dedupe = format!("gen:{}:{ideas_per_card}", card_ids.join(","));
        let payload = json!({
            "cardIds": card_ids,
            "ideasPerCard": ideas_per_card,
            "activeFlatNamesByCard": active_map,
        });
        self.enqueue_common("generate_role_ideas", 0, &dedupe, &payload)
            .await
    }

    async fn enqueue_common(
        self: &Arc<Self>,
        kind: &str,
        priority: i64,
        dedupe_key: &str,
        payload: &Value,
    ) -> LabdResult<Value> {
        if self.shutting_down.load(Ordering::Acquire) {
            return Err(LabdError::Conflict(
                "daemon is shutting down; refusing new role job".to_owned(),
            ));
        }
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;

        if let Some(existing) = sqlx::query(
            "SELECT * FROM jobs WHERE dedupe_key = ? AND status IN (?, ?)
             ORDER BY created_at DESC LIMIT 1",
        )
        .bind(dedupe_key)
        .bind(JobStatus::Queued.as_str())
        .bind(JobStatus::Running.as_str())
        .fetch_optional(&mut *tx)
        .await?
            && let Some(job) = job_row_to_json(&existing)
        {
            tx.commit().await?;
            return Ok(json!({ "job": job, "deduplicated": true }));
        }

        let now = Timestamp::now().to_string();
        let seq = JOB_SEQ.fetch_add(1, Ordering::Relaxed);
        let id = format!("job-{}-{seq}", Timestamp::now().as_nanosecond());
        let payload_str = serde_json::to_string(payload)?;
        sqlx::query(
            "INSERT INTO jobs (id, kind, status, priority, dedupe_key, payload_json, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(kind)
        .bind(JobStatus::Queued.as_str())
        .bind(priority)
        .bind(dedupe_key)
        .bind(&payload_str)
        .bind(&now)
        .bind(&now)
        .execute(&mut *tx)
        .await?;

        let row = sqlx::query("SELECT * FROM jobs WHERE id = ?")
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
        let job = job_row_to_json(&row)
            .ok_or_else(|| LabdError::Internal(anyhow::anyhow!("failed reading inserted job")))?;
        tx.commit().await?;

        let mgr = Arc::clone(self);
        let spawn_kind = kind.to_owned();
        let spawn_payload = payload.clone();
        tokio::spawn(async move {
            mgr.run_job_background(id, spawn_kind, spawn_payload).await;
        });
        Ok(json!({ "job": job, "deduplicated": false }))
    }

    /// `POST /api/roles/jobs/:id/cancel`
    pub async fn cancel_job(&self, job_id: &str) -> LabdResult<Value> {
        let now = Timestamp::now().to_string();
        sqlx::query(
            "UPDATE jobs SET status = ?, updated_at = ?, finished_at = ?
             WHERE id = ? AND status IN (?, ?)",
        )
        .bind(JobStatus::Cancelled.as_str())
        .bind(&now)
        .bind(&now)
        .bind(job_id)
        .bind(JobStatus::Queued.as_str())
        .bind(JobStatus::Running.as_str())
        .execute(&self.pool)
        .await?;

        let cancel_tx = {
            let mut active = self
                .active_job
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if active.as_ref().is_some_and(|h| h.job_id == job_id) {
                active.as_mut().and_then(|h| h.cancel_tx.take())
            } else {
                None
            }
        };
        if let Some(tx) = cancel_tx {
            let _ = tx.send(());
        }

        let Some(row) = sqlx::query("SELECT * FROM jobs WHERE id = ?")
            .bind(job_id)
            .fetch_optional(&self.pool)
            .await?
        else {
            return Err(LabdError::NotFound(format!(
                "role job `{job_id}` not found"
            )));
        };
        Ok(job_row_to_json(&row).unwrap_or(Value::Null))
    }

    /// Gracefully shuts down all active/queued role jobs on daemon teardown: prevents new
    /// spawns, signals any active `lablife-jury` process group to be killed via
    /// `kill_process_group_and_child`, waits for in-flight teardown to finish, and marks
    /// queued/running jobs interrupted in SQLite.
    pub async fn shutdown(&self) {
        self.shutting_down.store(true, Ordering::Release);

        let cancel_tx = {
            let mut active = self
                .active_job
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            active.as_mut().and_then(|h| h.cancel_tx.take())
        };
        if let Some(tx) = cancel_tx {
            let _ = tx.send(());
        }

        let mark_interrupted = || async {
            let now = Timestamp::now().to_string();
            let _ = sqlx::query(
                "UPDATE jobs SET status = ?, error = 'interrupted by daemon shutdown',
                 updated_at = ?, finished_at = ?
                 WHERE status IN (?, ?)",
            )
            .bind(JobStatus::Failed.as_str())
            .bind(&now)
            .bind(&now)
            .bind(JobStatus::Queued.as_str())
            .bind(JobStatus::Running.as_str())
            .execute(&self.pool)
            .await;
        };

        mark_interrupted().await;
        // Wait for any in-flight `run_job_background` task to finish killing its process group.
        let _ = tokio::time::timeout(Duration::from_secs(5), self.exec_lock.lock()).await;
        mark_interrupted().await;
        let _ = self.touch_heartbeat(None).await;
    }

    async fn finalize_job_outcome(&self, job_id: &str, outcome: JuryExecOutcome) {
        let done_ts = Timestamp::now().to_string();
        match outcome {
            JuryExecOutcome::Succeeded { stdout } => match extract_last_json_line(&stdout) {
                Ok(json_line) => {
                    let _ = sqlx::query(
                        "UPDATE jobs SET status = ?, result_json = ?, error = NULL, updated_at = ?, finished_at = ?
                         WHERE id = ? AND status = ?",
                    )
                    .bind(JobStatus::Succeeded.as_str())
                    .bind(json_line)
                    .bind(&done_ts)
                    .bind(&done_ts)
                    .bind(job_id)
                    .bind(JobStatus::Running.as_str())
                    .execute(&self.pool)
                    .await;
                }
                Err(detail) => {
                    let _ = sqlx::query(
                        "UPDATE jobs SET status = ?, result_json = NULL, error = ?, updated_at = ?, finished_at = ?
                         WHERE id = ? AND status = ?",
                    )
                    .bind(JobStatus::Failed.as_str())
                    .bind(detail)
                    .bind(&done_ts)
                    .bind(&done_ts)
                    .bind(job_id)
                    .bind(JobStatus::Running.as_str())
                    .execute(&self.pool)
                    .await;
                }
            },
            JuryExecOutcome::Failed { detail } => {
                let _ = sqlx::query(
                    "UPDATE jobs SET status = ?, error = ?, updated_at = ?, finished_at = ?
                     WHERE id = ? AND status = ?",
                )
                .bind(JobStatus::Failed.as_str())
                .bind(detail)
                .bind(&done_ts)
                .bind(&done_ts)
                .bind(job_id)
                .bind(JobStatus::Running.as_str())
                .execute(&self.pool)
                .await;
            }
            JuryExecOutcome::Cancelled => {}
        }
    }

    async fn run_job_background(&self, job_id: String, kind: String, payload: Value) {
        let _exec_guard = self.exec_lock.lock().await;
        if self.shutting_down.load(Ordering::Acquire) {
            return;
        }

        let now = Timestamp::now().to_string();
        let Ok(res) = sqlx::query(
            "UPDATE jobs SET status = ?, worker_pid = ?, started_at = ?, updated_at = ?
             WHERE id = ? AND status = ?",
        )
        .bind(JobStatus::Running.as_str())
        .bind(i64::from(std::process::id()))
        .bind(&now)
        .bind(&now)
        .bind(&job_id)
        .bind(JobStatus::Queued.as_str())
        .execute(&self.pool)
        .await
        else {
            return;
        };
        if res.rows_affected() == 0 {
            return;
        }

        // Acquire RAII cancel lease BEFORE any further awaits/IO, then re-verify shutdown flag
        // and DB status so concurrent `cancel_job`/`shutdown` calls can never be missed.
        let (lease, mut cancel_rx) = ActiveJobLease::acquire(&self.active_job, job_id.clone());
        if self.shutting_down.load(Ordering::Acquire) {
            return;
        }

        let still_running = sqlx::query_scalar::<_, String>("SELECT status FROM jobs WHERE id = ?")
            .bind(&job_id)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten()
            .and_then(|s| JobStatus::parse(&s))
            == Some(JobStatus::Running);
        if !still_running || cancel_rx.try_recv().is_ok() {
            return;
        }

        let _ = self.touch_heartbeat(Some(&job_id)).await;

        let outcome = match prepare_jury_args(&job_id, &kind, &payload) {
            Err(e) => JuryExecOutcome::Failed {
                detail: format!("failed preparing job request: {e}"),
            },
            Ok(prepared) => {
                if cancel_rx.try_recv().is_ok() {
                    JuryExecOutcome::Cancelled
                } else {
                    run_jury_subprocess(
                        &self.cfg,
                        &self.pool,
                        &job_id,
                        &prepared,
                        self.job_timeout,
                        &mut cancel_rx,
                    )
                    .await
                }
            }
        };

        drop(lease);
        self.finalize_job_outcome(&job_id, outcome).await;
        let _ = self.touch_heartbeat(None).await;
    }
}
