//! Subprocess command resolution, typed `JobStatus`, RAII `TempFileGuard`, argument preparation,
//! subprocess execution with cancellation/progress polling, and row projection for `RoleJobManager`.

use crate::config::{LabdConfig, read_json_with_stat, write_json_atomic};
use crate::error::LabdResult;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Row, SqlitePool};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::oneshot;

/// Typed lifecycle status stored in `lllab-jobs.sqlite` and returned on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl JobStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

/// RAII guard removing a temporary file automatically on drop across every exit path.
pub(crate) struct TempFileGuard(PathBuf);

impl TempFileGuard {
    pub(crate) const fn new(path: PathBuf) -> Self {
        Self(path)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Prepared `lablife-jury` CLI arguments plus RAII guards for any temporary request/status files.
pub(crate) struct PreparedJuryCommand {
    pub sub_args: Vec<String>,
    pub _req_tmp: Option<TempFileGuard>,
    pub status_tmp: Option<TempFileGuard>,
}

/// Outcome of executing one `lablife-jury` subprocess with cancellation & progress polling.
pub(crate) enum JuryExecOutcome {
    Succeeded { stdout: Vec<u8> },
    Failed { detail: String },
    Cancelled,
}

#[must_use]
pub fn is_valid_card_id(id: &str) -> bool {
    id.len() == 8 && id.starts_with("base-") && id[5..].bytes().all(|b| b.is_ascii_digit())
}

pub(crate) fn job_row_to_json(r: &sqlx::sqlite::SqliteRow) -> Option<Value> {
    let id: String = r.try_get("id").ok()?;
    let kind: String = r.try_get("kind").ok()?;
    let status_raw: String = r.try_get("status").ok()?;
    let status: &str = match JobStatus::parse(&status_raw) {
        Some(parsed) => parsed.as_str(),
        None => status_raw.as_str(),
    };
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

pub(crate) fn resolve_jury_command(cfg: &LabdConfig, sub_args: &[String]) -> (PathBuf, Vec<String>) {
    if let Ok(bin) = std::env::var("LABLIFE_JURY_BIN")
        && !bin.trim().is_empty()
    {
        return (PathBuf::from(bin.trim()), sub_args.to_vec());
    }
    for rel in ["target/release/lablife-jury", "target/debug/lablife-jury"] {
        let p = cfg.repo_root.join(rel);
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

pub(crate) fn prepare_jury_args(
    job_id: &str,
    kind: &str,
    payload: &Value,
) -> LabdResult<PreparedJuryCommand> {
    if kind == "evaluate_custom_role" {
        let card = payload["cardId"].as_str().unwrap_or("");
        let text = payload["customText"].as_str().unwrap_or("");
        return Ok(PreparedJuryCommand {
            sub_args: vec![
                "eval-role".to_owned(),
                "--card".to_owned(),
                card.to_owned(),
                format!("--text={text}"),
            ],
            _req_tmp: None,
            status_tmp: None,
        });
    }

    let tmp_dir = std::env::temp_dir();
    let req_path = tmp_dir.join(format!("lablife-gen-req-{job_id}.json"));
    let status_path = tmp_dir.join(format!("lablife-gen-status-{job_id}.json"));
    let req_body = json!({
        "jobId": job_id,
        "cardIds": payload.get("cardIds").cloned().unwrap_or_else(|| json!([])),
        "ideasPerCard": payload.get("ideasPerCard").cloned().unwrap_or_else(|| json!(6)),
        "activeFlatNamesByCard": payload
            .get("activeFlatNamesByCard")
            .cloned()
            .unwrap_or_else(|| json!({})),
    });
    write_json_atomic(&req_path, &req_body)?;
    Ok(PreparedJuryCommand {
        sub_args: vec![
            "gen-roles".to_owned(),
            "--request".to_owned(),
            req_path.display().to_string(),
            "--status".to_owned(),
            status_path.display().to_string(),
        ],
        _req_tmp: Some(TempFileGuard::new(req_path)),
        status_tmp: Some(TempFileGuard::new(status_path)),
    })
}

/// Spawns `lablife-jury`, drains stdout/stderr concurrently, polls atomic status updates,
/// and enforces cooperative subprocess cancellation via `cancel_rx`.
pub(crate) async fn run_jury_subprocess(
    cfg: &LabdConfig,
    pool: &SqlitePool,
    job_id: &str,
    prepared: &PreparedJuryCommand,
    cancel_rx: &mut oneshot::Receiver<()>,
) -> JuryExecOutcome {
    let (bin, args) = resolve_jury_command(cfg, &prepared.sub_args);
    let mut child = match Command::new(&bin)
        .args(&args)
        .current_dir(&cfg.repo_root)
        .env("LABLIFE_DATA_DIR", &cfg.data_dir)
        .kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return JuryExecOutcome::Failed {
                detail: format!("failed spawning lablife-jury: {e}"),
            };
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

    let status_path = prepared.status_tmp.as_ref().map(TempFileGuard::path);
    let mut status_poll = tokio::time::interval(Duration::from_millis(400));
    status_poll.tick().await;
    let wait_res = loop {
        tokio::select! {
            st = child.wait() => break Some(st),
            _ = &mut *cancel_rx => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                break None;
            }
            _ = status_poll.tick(), if status_path.is_some() => {
                if let Some(sp) = status_path
                    && let Some((prog, _, _)) = read_json_with_stat(sp)
                    && let Ok(prog_str) = serde_json::to_string(&prog)
                {
                    let ts = Timestamp::now().to_string();
                    let _ = sqlx::query(
                        "UPDATE jobs SET progress_json = ?, updated_at = ? WHERE id = ? AND status = ?",
                    )
                    .bind(prog_str)
                    .bind(ts)
                    .bind(job_id)
                    .bind(JobStatus::Running.as_str())
                    .execute(pool)
                    .await;
                }
            }
        }
    };

    let Some(wait_status) = wait_res else {
        if let Some(t) = stdout_task {
            t.abort();
        }
        if let Some(t) = stderr_task {
            t.abort();
        }
        return JuryExecOutcome::Cancelled;
    };

    let stdout = match stdout_task {
        Some(t) => t.await.unwrap_or_default(),
        None => Vec::new(),
    };
    let stderr = match stderr_task {
        Some(t) => t.await.unwrap_or_default(),
        None => Vec::new(),
    };

    match wait_status {
        Ok(st) if st.success() => JuryExecOutcome::Succeeded { stdout },
        Ok(_) => {
            let err_msg = String::from_utf8_lossy(&stderr);
            let detail = err_msg.trim().chars().take(400).collect::<String>();
            JuryExecOutcome::Failed {
                detail: if detail.is_empty() {
                    "lablife-jury exited non-zero".to_owned()
                } else {
                    detail
                },
            }
        }
        Err(e) => JuryExecOutcome::Failed {
            detail: format!("failed waiting on lablife-jury: {e}"),
        },
    }
}

pub(crate) fn extract_last_json_line(stdout: &[u8]) -> String {
    let text = String::from_utf8_lossy(stdout);
    text.lines()
        .map(str::trim)
        .rfind(|l| l.starts_with('{'))
        .unwrap_or("{}")
        .to_owned()
}
