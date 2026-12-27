//! Integrated SQLite WAL role-job queue (`lllab-jobs.sqlite`) + in-process async worker
//! invoking `lablife-jury`, retiring the separate Node `apps/lllab/scripts/job-worker.ts`.

use crate::config::LabdConfig;
use crate::error::{LabdError, LabdResult};
use jiff::Timestamp;
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;

pub const JOBS_SQLITE_FILENAME: &str = "lllab-jobs.sqlite";

pub struct RoleJobManager {
    pool: SqlitePool,
    cfg: LabdConfig,
    started_at: String,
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
            .busy_timeout(Duration::from_millis(5000));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await?;

        sqlx::query("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")
            .execute(&pool)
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

        let mgr = Arc::new(Self {
            pool,
            cfg,
            started_at: Timestamp::now().to_string(),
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

    fn row_to_json(r: &sqlx::sqlite::SqliteRow) -> Option<Value> {
        let id: String = r.try_get("id").ok()?;
        let kind: String = r.try_get("kind").ok()?;
        let status: String = r.try_get("status").ok()?;
        let priority: i64 = r.try_get("priority").ok()?;
        let payload_json: String = r.try_get("payload_json").ok()?;
        let progress_json: Option<String> = r.try_get("progress_json").ok().flatten();
        let result_json: Option<String> = r.try_get("result_json").ok().flatten();
        let error: Option<String> = r.try_get("error").ok().flatten();
        let worker_pid: Option<i64> = r.try_get("worker_pid").ok().flatten();
        let created_at: String = r.try_get("created_at").ok()?;
        let started_at: Option<String> = r.try_get("started_at").ok().flatten();
        let updated_at: String = r.try_get("updated_at").ok()?;
        let finished_at: Option<String> = r.try_get("finished_at").ok().flatten();

        let payload: Value = serde_json::from_str(&payload_json).ok()?;
        let progress = progress_json.and_then(|s| serde_json::from_str::<Value>(&s).ok());
        let result = result_json.and_then(|s| serde_json::from_str::<Value>(&s).ok());

        Some(json!({
            "id": id,
            "kind": kind,
            "status": status,
            "priority": priority,
            "payload": payload,
            "progress": progress,
            "result": result,
            "error": error,
            "workerPid": worker_pid,
            "createdAt": created_at,
            "startedAt": started_at,
            "updatedAt": updated_at,
            "finishedAt": finished_at,
        }))
    }

    /// `GET /api/roles/jobs`
    pub async fn list_snapshot(&self, limit: i64) -> LabdResult<Value> {
        self.touch_heartbeat(None).await?;
        let rows = sqlx::query(
            "SELECT * FROM jobs ORDER BY
             CASE status WHEN 'running' THEN 0 WHEN 'queued' THEN 1 ELSE 2 END,
             priority DESC, created_at DESC LIMIT ?",
        )
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await?;
        let jobs: Vec<Value> = rows.iter().filter_map(Self::row_to_json).collect();

        let hb = sqlx::query("SELECT pid, started_at, heartbeat_at, current_job_id FROM worker_heartbeat WHERE id = 1")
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
            .filter(|s| s.starts_with("base-") && s.len() == 8)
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
        let card_ids: Vec<String> = input
            .get("cardIds")
            .and_then(Value::as_array)
            .map_or_default(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            });
        if card_ids.is_empty() || card_ids.len() > 120 {
            return Err(LabdError::BadRequest("cardIds must contain 1..=120 cards".to_owned()));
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
        if let Some(existing) = sqlx::query(
            "SELECT * FROM jobs WHERE dedupe_key = ? AND status IN ('queued', 'running') ORDER BY created_at DESC LIMIT 1",
        )
        .bind(dedupe_key)
        .fetch_optional(&self.pool)
        .await?
            && let Some(job) = Self::row_to_json(&existing)
        {
            return Ok(json!({ "job": job, "deduplicated": true }));
        }

        let now = Timestamp::now().to_string();
        let id = format!("job-{}", Timestamp::now().as_nanosecond());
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
        .execute(&self.pool)
        .await?;

        let row = sqlx::query("SELECT * FROM jobs WHERE id = ?")
            .bind(&id)
            .fetch_one(&self.pool)
            .await?;
        let job = Self::row_to_json(&row)
            .ok_or_else(|| LabdError::Internal(anyhow::anyhow!("failed reading inserted job")))?;

        let mgr = Arc::clone(self);
        let spawn_id = id.clone();
        let spawn_kind = kind.to_owned();
        let spawn_payload = payload.clone();
        tokio::spawn(async move {
            mgr.run_job_background(spawn_id, spawn_kind, spawn_payload).await;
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
        let row = sqlx::query("SELECT * FROM jobs WHERE id = ?")
            .bind(job_id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.and_then(|r| Self::row_to_json(&r)).unwrap_or(Value::Null))
    }

    fn resolve_jury_command(&self, sub_args: &[String]) -> (PathBuf, Vec<String>) {
        if let Ok(bin) = std::env::var("LABLIFE_JURY_BIN")
            && !bin.trim().is_empty()
        {
            return (PathBuf::from(bin.trim()), sub_args.to_vec());
        }
        for rel in ["target/release/lablife-jury", "target/debug/lablife-jury"] {
            let p = self.cfg.repo_root.join(rel);
            if p.exists() {
                return (p, sub_args.to_vec());
            }
        }
        let mut args = vec![
            "run".to_owned(),
            "--release".to_owned(),
            "--bin".to_owned(),
            "lablife-jury".to_owned(),
            "--".to_owned(),
        ];
        args.extend_from_slice(sub_args);
        (PathBuf::from("cargo"), args)
    }

    async fn run_job_background(&self, job_id: String, kind: String, payload: Value) {
        let now = Timestamp::now().to_string();
        let _ = sqlx::query(
            "UPDATE jobs SET status = 'running', worker_pid = ?, started_at = ?, updated_at = ?
             WHERE id = ? AND status = 'queued'",
        )
        .bind(i64::from(std::process::id()))
        .bind(&now)
        .bind(&now)
        .bind(&job_id)
        .execute(&self.pool)
        .await;
        let _ = self.touch_heartbeat(Some(&job_id)).await;

        let sub_args: Vec<String> = if kind == "evaluate_custom_role" {
            let card = payload["cardId"].as_str().unwrap_or("");
            let text = payload["customText"].as_str().unwrap_or("");
            vec![
                "eval-role".to_owned(),
                "--card".to_owned(),
                card.to_owned(),
                "--text".to_owned(),
                text.to_owned(),
            ]
        } else {
            let cards: Vec<&str> = payload["cardIds"]
                .as_array()
                .map_or_default(|a| a.iter().filter_map(Value::as_str).collect());
            let per_card = payload["ideasPerCard"].as_u64().unwrap_or(6);
            vec![
                "gen-roles".to_owned(),
                "--cards".to_owned(),
                cards.join(","),
                "--per-card".to_owned(),
                per_card.to_string(),
            ]
        };

        let (bin, args) = self.resolve_jury_command(&sub_args);
        let output = Command::new(&bin)
            .args(&args)
            .current_dir(&self.cfg.repo_root)
            .env("LABLIFE_DATA_DIR", &self.cfg.data_dir)
            .output()
            .await;

        let done_ts = Timestamp::now().to_string();
        match output {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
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
            Ok(out) => {
                let err_msg = String::from_utf8_lossy(&out.stderr);
                let detail = err_msg.trim().chars().take(400).collect::<String>();
                let _ = sqlx::query(
                    "UPDATE jobs SET status = 'failed', error = ?, updated_at = ?, finished_at = ?
                     WHERE id = ? AND status = 'running'",
                )
                .bind(if detail.is_empty() { "lablife-jury exited non-zero" } else { &detail })
                .bind(&done_ts)
                .bind(&done_ts)
                .bind(&job_id)
                .execute(&self.pool)
                .await;
            }
            Err(e) => {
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
            }
        }
        let _ = self.touch_heartbeat(None).await;
    }
}
