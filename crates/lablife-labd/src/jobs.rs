//! Integrated SQLite WAL role-job queue (`lllab-jobs.sqlite`) + serialized in-process async
//! worker invoking `lablife-jury` with real subprocess cancellation and atomic progress updates.

use crate::config::{LabdConfig, read_json_with_stat};
use crate::error::{LabdError, LabdResult};
pub use crate::jobs_exec::is_valid_card_id;
use crate::jobs_exec::{job_row_to_json, prepare_jury_args, resolve_jury_command};
use jiff::Timestamp;
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{Mutex as AsyncMutex, oneshot};

pub const JOBS_SQLITE_FILENAME: &str = "lllab-jobs.sqlite";

static JOB_SEQ: AtomicU64 = AtomicU64::new(0);

struct ActiveJobHandle {
    job_id: String,
    cancel_tx: Option<oneshot::Sender<()>>,
}

pub struct RoleJobManager {
    pool: SqlitePool,
    cfg: LabdConfig,
    started_at: String,
    exec_lock: AsyncMutex<()>,
    active_job: StdMutex<Option<ActiveJobHandle>>,
}

impl RoleJobManager {
    pub async fn open(cfg: LabdConfig) -> LabdResult<Arc<Self>> {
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
            "UPDATE jobs SET status = 'failed', error = 'interrupted by daemon restart',
             updated_at = ?, finished_at = ?
             WHERE status IN ('queued', 'running')",
        )
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await?;

        let mgr = Arc::new(Self {
            pool,
            cfg,
            started_at: now,
            exec_lock: AsyncMutex::new(()),
            active_job: StdMutex::new(None),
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
             priority DESC, created_at DESC LIMIT ?",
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
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;

        if let Some(existing) = sqlx::query(
            "SELECT * FROM jobs WHERE dedupe_key = ? AND status IN ('queued', 'running')
             ORDER BY created_at DESC LIMIT 1",
        )
        .bind(dedupe_key)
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
             VALUES (?, ?, 'queued', ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(kind)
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
            "UPDATE jobs SET status = 'cancelled', updated_at = ?, finished_at = ?
             WHERE id = ? AND status IN ('queued', 'running')",
        )
        .bind(&now)
        .bind(&now)
        .bind(job_id)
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

        let row = sqlx::query("SELECT * FROM jobs WHERE id = ?")
            .bind(job_id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.and_then(|r| job_row_to_json(&r)).unwrap_or(Value::Null))
    }

    async fn run_job_background(&self, job_id: String, kind: String, payload: Value) {
        let _exec_guard = self.exec_lock.lock().await;

        let now = Timestamp::now().to_string();
        let transition = sqlx::query(
            "UPDATE jobs SET status = 'running', worker_pid = ?, started_at = ?, updated_at = ?
             WHERE id = ? AND status = 'queued'",
        )
        .bind(i64::from(std::process::id()))
        .bind(&now)
        .bind(&now)
        .bind(&job_id)
        .execute(&self.pool)
        .await;
        let Ok(res) = transition else {
            return;
        };
        if res.rows_affected() == 0 {
            return;
        }

        // Register cancel handle BEFORE any further awaits/IO, then re-verify DB status so
        // concurrent `cancel_job` calls between status='running' and spawn() can never be missed.
        let (cancel_tx, mut cancel_rx) = oneshot::channel();
        {
            let mut active = self
                .active_job
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *active = Some(ActiveJobHandle {
                job_id: job_id.clone(),
                cancel_tx: Some(cancel_tx),
            });
        }
        let clear_active = || {
            let mut active = self
                .active_job
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if active.as_ref().is_some_and(|h| h.job_id == job_id) {
                *active = None;
            }
        };

        let still_running = sqlx::query_scalar::<_, String>("SELECT status FROM jobs WHERE id = ?")
            .bind(&job_id)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten()
            .is_some_and(|s| s == "running");
        if !still_running || cancel_rx.try_recv().is_ok() {
            clear_active();
            return;
        }

        let _ = self.touch_heartbeat(Some(&job_id)).await;

        let (sub_args, req_tmp, status_tmp) = match prepare_jury_args(&job_id, &kind, &payload) {
            Ok(v) => v,
            Err(e) => {
                clear_active();
                let done_ts = Timestamp::now().to_string();
                let _ = sqlx::query(
                    "UPDATE jobs SET status = 'failed', error = ?, updated_at = ?, finished_at = ?
                     WHERE id = ? AND status = 'running'",
                )
                .bind(format!("failed preparing job request: {e}"))
                .bind(&done_ts)
                .bind(&done_ts)
                .bind(&job_id)
                .execute(&self.pool)
                .await;
                let _ = self.touch_heartbeat(None).await;
                return;
            }
        };

        if cancel_rx.try_recv().is_ok() {
            if let Some(p) = &req_tmp {
                let _ = std::fs::remove_file(p);
            }
            if let Some(p) = &status_tmp {
                let _ = std::fs::remove_file(p);
            }
            clear_active();
            let _ = self.touch_heartbeat(None).await;
            return;
        }

        let (bin, args) = resolve_jury_command(&self.cfg, &sub_args);
        let spawn_res = Command::new(&bin)
            .args(&args)
            .current_dir(&self.cfg.repo_root)
            .env("LABLIFE_DATA_DIR", &self.cfg.data_dir)
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();

        let mut child = match spawn_res {
            Ok(c) => c,
            Err(e) => {
                clear_active();
                if let Some(p) = &req_tmp {
                    let _ = std::fs::remove_file(p);
                }
                if let Some(p) = &status_tmp {
                    let _ = std::fs::remove_file(p);
                }
                let done_ts = Timestamp::now().to_string();
                let _ = sqlx::query(
                    "UPDATE jobs SET status = 'failed', error = ?, updated_at = ?, finished_at = ?
                     WHERE id = ? AND status = 'running'",
                )
                .bind(format!("failed spawning lablife-jury: {e}"))
                .bind(&done_ts)
                .bind(&done_ts)
                .bind(&job_id)
                .execute(&self.pool)
                .await;
                let _ = self.touch_heartbeat(None).await;
                return;
            }
        };

        let stdout_task = child.stdout.take().map(|mut s| {
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let _ = s.read_to_end(&mut buf).await;
                buf
            })
        });
        let stderr_task = child.stderr.take().map(|mut s| {
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let _ = s.read_to_end(&mut buf).await;
                buf
            })
        });

        let mut was_cancelled = false;
        let mut status_poll = tokio::time::interval(Duration::from_millis(400));
        status_poll.tick().await;
        let wait_status = loop {
            tokio::select! {
                st = child.wait() => break Some(st),
                _ = &mut cancel_rx => {
                    was_cancelled = true;
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    break None;
                }
                _ = status_poll.tick(), if status_tmp.is_some() => {
                    if let Some(sp) = status_tmp.as_deref()
                        && let Some((prog, _, _)) = read_json_with_stat(sp)
                        && let Ok(prog_str) = serde_json::to_string(&prog)
                    {
                        let ts = Timestamp::now().to_string();
                        let _ = sqlx::query(
                            "UPDATE jobs SET progress_json = ?, updated_at = ? WHERE id = ? AND status = 'running'",
                        )
                        .bind(prog_str)
                        .bind(ts)
                        .bind(&job_id)
                        .execute(&self.pool)
                        .await;
                    }
                }
            }
        };

        {
            let mut active = self
                .active_job
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if active.as_ref().is_some_and(|h| h.job_id == job_id) {
                *active = None;
            }
        }

        let (stdout_bytes, stderr_bytes) = if was_cancelled {
            if let Some(t) = stdout_task {
                t.abort();
            }
            if let Some(t) = stderr_task {
                t.abort();
            }
            (Vec::new(), Vec::new())
        } else {
            let out = match stdout_task {
                Some(t) => t.await.unwrap_or_default(),
                None => Vec::new(),
            };
            let err = match stderr_task {
                Some(t) => t.await.unwrap_or_default(),
                None => Vec::new(),
            };
            (out, err)
        };

        if let Some(p) = &req_tmp {
            let _ = std::fs::remove_file(p);
        }
        if let Some(p) = &status_tmp {
            let _ = std::fs::remove_file(p);
        }

        if !was_cancelled {
            let done_ts = Timestamp::now().to_string();
            match wait_status {
                Some(Ok(st)) if st.success() => {
                    let stdout = String::from_utf8_lossy(&stdout_bytes);
                    let json_line = stdout
                        .lines()
                        .map(str::trim)
                        .rfind(|l| l.starts_with('{'))
                        .unwrap_or("{}");
                    let _ = sqlx::query(
                        "UPDATE jobs SET status = 'succeeded', result_json = ?, error = NULL, updated_at = ?, finished_at = ?
                         WHERE id = ? AND status = 'running'",
                    )
                    .bind(json_line)
                    .bind(&done_ts)
                    .bind(&done_ts)
                    .bind(&job_id)
                    .execute(&self.pool)
                    .await;
                }
                Some(Ok(_)) => {
                    let err_msg = String::from_utf8_lossy(&stderr_bytes);
                    let detail = err_msg.trim().chars().take(400).collect::<String>();
                    let _ = sqlx::query(
                        "UPDATE jobs SET status = 'failed', error = ?, updated_at = ?, finished_at = ?
                         WHERE id = ? AND status = 'running'",
                    )
                    .bind(if detail.is_empty() {
                        "lablife-jury exited non-zero"
                    } else {
                        &detail
                    })
                    .bind(&done_ts)
                    .bind(&done_ts)
                    .bind(&job_id)
                    .execute(&self.pool)
                    .await;
                }
                Some(Err(e)) => {
                    let _ = sqlx::query(
                        "UPDATE jobs SET status = 'failed', error = ?, updated_at = ?, finished_at = ?
                         WHERE id = ? AND status = 'running'",
                    )
                    .bind(format!("failed waiting on lablife-jury: {e}"))
                    .bind(&done_ts)
                    .bind(&done_ts)
                    .bind(&job_id)
                    .execute(&self.pool)
                    .await;
                }
                None => {}
            }
        }
        let _ = self.touch_heartbeat(None).await;
    }
}
