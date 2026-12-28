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
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::oneshot;

const MIN_POST_EXIT_DRAIN_BUDGET: Duration = Duration::from_millis(250);
const MAX_POST_EXIT_DRAIN_BUDGET: Duration = Duration::from_secs(5);

async fn kill_process_group_and_child(child: &mut tokio::process::Child, pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(pgid) = pid {
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{pgid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    #[cfg(not(unix))]
    let _ = pid;
    let _ = child.kill().await;
    let _ = child.wait().await;
}

struct PipeReader {
    handle: tokio::task::JoinHandle<()>,
    buf: Arc<Mutex<Vec<u8>>>,
}

fn spawn_pipe_reader<R: AsyncRead + Unpin + Send + 'static>(mut reader: R) -> PipeReader {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let buf_task = Arc::clone(&buf);
    let handle = tokio::spawn(async move {
        let mut chunk = [0u8; 4096];
        loop {
            match reader.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    buf_task
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .extend_from_slice(&chunk[..n]);
                }
            }
        }
    });
    PipeReader { handle, buf }
}

async fn finish_pipe_reader(
    reader: Option<PipeReader>,
    budget: Duration,
    stream_name: &'static str,
    job_id: &str,
) -> Vec<u8> {
    let Some(mut pr) = reader else {
        return Vec::new();
    };
    if tokio::time::timeout(budget, &mut pr.handle).await.is_err() {
        pr.handle.abort();
        let _ = pr.handle.await;
        tracing::warn!(
            job_id,
            stream = stream_name,
            budget_ms = budget.as_millis(),
            "aborted post-exit pipe drain after deadline (inherited grandchild kept pipe open)"
        );
    }
    std::mem::take(
        &mut *pr
            .buf
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
}

pub const DEFAULT_ROLE_JOB_TIMEOUT_SECS: u64 = 1800;

pub(crate) fn parse_role_job_timeout_secs(raw: Option<&str>) -> Duration {
    if let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) {
        match s.parse::<u64>() {
            Ok(secs) if secs > 0 => return Duration::from_secs(secs),
            _ => {
                tracing::warn!(
                    value = %s,
                    default_secs = DEFAULT_ROLE_JOB_TIMEOUT_SECS,
                    "invalid LABLIFE_ROLE_JOB_TIMEOUT_SECS; falling back to default"
                );
            }
        }
    }
    Duration::from_secs(DEFAULT_ROLE_JOB_TIMEOUT_SECS)
}

pub(crate) fn resolve_role_job_timeout() -> Duration {
    let raw = std::env::var("LABLIFE_ROLE_JOB_TIMEOUT_SECS").ok();
    parse_role_job_timeout_secs(raw.as_deref())
}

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

    let payload: Value = match serde_json::from_str(&payload_json) {
        Ok(v) => v,
        Err(err) => {
            tracing::warn!(
                job_id = %id,
                error = %err,
                "skipping role job row with corrupt payload_json"
            );
            return None;
        }
    };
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

fn resolve_jury_command_with_env(
    cfg: &LabdConfig,
    env_bin: Option<&str>,
    sub_args: &[String],
) -> Result<(PathBuf, Vec<String>), String> {
    if let Some(bin) = env_bin.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(bin);
        if p.is_file() {
            return Ok((p, sub_args.to_vec()));
        }
        return Err(format!(
            "LABLIFE_JURY_BIN points to missing binary `{}`; build it with `cargo build --release --bin lablife-jury`",
            p.display()
        ));
    }
    let release_bin = cfg.repo_root.join("target/release/lablife-jury");
    if release_bin.is_file() {
        return Ok((release_bin, sub_args.to_vec()));
    }
    let debug_bin = cfg.repo_root.join("target/debug/lablife-jury");
    if debug_bin.is_file() {
        return Ok((debug_bin, sub_args.to_vec()));
    }
    Err(format!(
        "prebuilt `lablife-jury` binary not found at `{}` or `{}` (and `LABLIFE_JURY_BIN` is unset); build it first with `cargo build --release --bin lablife-jury`",
        release_bin.display(),
        debug_bin.display(),
    ))
}

pub(crate) fn resolve_jury_command(
    cfg: &LabdConfig,
    sub_args: &[String],
) -> Result<(PathBuf, Vec<String>), String> {
    let env_bin = std::env::var("LABLIFE_JURY_BIN").ok();
    resolve_jury_command_with_env(cfg, env_bin.as_deref(), sub_args)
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

/// Spawns `lablife-jury`, drains stdout/stderr concurrently, refreshes worker heartbeat and
/// offloads atomic progress polling off Tokio worker threads, and enforces cooperative
/// cancellation plus a bounded subprocess timeout.
pub(crate) async fn run_jury_subprocess(
    cfg: &LabdConfig,
    pool: &SqlitePool,
    job_id: &str,
    prepared: &PreparedJuryCommand,
    timeout: Duration,
    cancel_rx: &mut oneshot::Receiver<()>,
) -> JuryExecOutcome {
    enum WaitOutcome {
        Exited(std::io::Result<std::process::ExitStatus>),
        Cancelled,
        TimedOut,
    }

    let (bin, args) = match resolve_jury_command(cfg, &prepared.sub_args) {
        Ok(cmd) => cmd,
        Err(detail) => return JuryExecOutcome::Failed { detail },
    };
    let mut cmd = Command::new(&bin);
    cmd.args(&args)
        .current_dir(&cfg.repo_root)
        .env("LABLIFE_DATA_DIR", &cfg.data_dir)
        .kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        cmd.process_group(0);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return JuryExecOutcome::Failed {
                detail: format!("failed spawning lablife-jury: {e}"),
            };
        }
    };
    let child_pid = child.id();

    let stdout_task = child.stdout.take().map(spawn_pipe_reader);
    let stderr_task = child.stderr.take().map(spawn_pipe_reader);

    let status_path = prepared.status_tmp.as_ref().map(TempFileGuard::path);
    let mut status_poll = tokio::time::interval(Duration::from_millis(400));
    status_poll.tick().await;
    let deadline_at = tokio::time::Instant::now() + timeout;
    let deadline = tokio::time::sleep_until(deadline_at);
    tokio::pin!(deadline);

    let wait_outcome = loop {
        tokio::select! {
            st = child.wait() => break WaitOutcome::Exited(st),
            _ = &mut *cancel_rx => {
                kill_process_group_and_child(&mut child, child_pid).await;
                break WaitOutcome::Cancelled;
            }
            () = &mut deadline => {
                kill_process_group_and_child(&mut child, child_pid).await;
                break WaitOutcome::TimedOut;
            }
            _ = status_poll.tick() => {
                let hb_ts = Timestamp::now().to_string();
                let _ = sqlx::query(
                    "UPDATE worker_heartbeat SET heartbeat_at = ? WHERE id = 1 AND current_job_id = ?",
                )
                .bind(&hb_ts)
                .bind(job_id)
                .execute(pool)
                .await;

                if let Some(sp) = status_path {
                    let sp_owned = sp.to_path_buf();
                    let prog_opt = tokio::task::spawn_blocking(move || read_json_with_stat(&sp_owned))
                        .await
                        .ok()
                        .flatten();
                    if let Some((prog, _, _)) = prog_opt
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
        }
    };

    let wait_status = match wait_outcome {
        WaitOutcome::Exited(st) => st,
        WaitOutcome::Cancelled => {
            if let Some(t) = stdout_task {
                t.handle.abort();
            }
            if let Some(t) = stderr_task {
                t.handle.abort();
            }
            return JuryExecOutcome::Cancelled;
        }
        WaitOutcome::TimedOut => {
            if let Some(t) = stdout_task {
                t.handle.abort();
            }
            if let Some(t) = stderr_task {
                t.handle.abort();
            }
            let detail = if timeout.subsec_millis() == 0 {
                format!("lablife-jury timed out after {}s", timeout.as_secs())
            } else {
                format!("lablife-jury timed out after {}ms", timeout.as_millis())
            };
            return JuryExecOutcome::Failed { detail };
        }
    };

    let remaining = deadline_at.saturating_duration_since(tokio::time::Instant::now());
    let drain_budget = remaining
        .max(MIN_POST_EXIT_DRAIN_BUDGET)
        .min(MAX_POST_EXIT_DRAIN_BUDGET);
    let (stdout, stderr) = tokio::join!(
        finish_pipe_reader(stdout_task, drain_budget, "stdout", job_id),
        finish_pipe_reader(stderr_task, drain_budget, "stderr", job_id),
    );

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

pub(crate) fn extract_last_json_line(stdout: &[u8]) -> Result<String, String> {
    let text = String::from_utf8_lossy(stdout);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("lablife-jury exited 0 with empty stdout (expected JSON object)".to_owned());
    }
    if let Some(line) = text
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty() && l.starts_with('{'))
    {
        match serde_json::from_str::<Value>(line) {
            Ok(Value::Object(_)) => return Ok(line.to_owned()),
            Ok(_) => {
                return Err("lablife-jury stdout JSON must be an object".to_owned());
            }
            Err(line_err) => {
                // Allow valid pretty-printed multi-line JSON objects as a clean fallback
                if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed)
                    && let Ok(compact) = serde_json::to_string(&Value::Object(map))
                {
                    return Ok(compact);
                }
                let preview: String = line.chars().take(160).collect();
                return Err(format!(
                    "lablife-jury exited 0 with malformed JSON stdout ({line_err}): {preview}"
                ));
            }
        }
    }
    let preview: String = trimmed.chars().take(160).collect();
    Err(format!(
        "lablife-jury exited 0 without JSON object stdout: {preview}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_timeout_env_handles_valid_invalid_and_missing_values() {
        assert_eq!(
            parse_role_job_timeout_secs(None),
            Duration::from_secs(DEFAULT_ROLE_JOB_TIMEOUT_SECS)
        );
        assert_eq!(
            parse_role_job_timeout_secs(Some("45")),
            Duration::from_secs(45)
        );
        assert_eq!(
            parse_role_job_timeout_secs(Some("0")),
            Duration::from_secs(DEFAULT_ROLE_JOB_TIMEOUT_SECS)
        );
        assert_eq!(
            parse_role_job_timeout_secs(Some("not-a-number")),
            Duration::from_secs(DEFAULT_ROLE_JOB_TIMEOUT_SECS)
        );
    }

    #[test]
    fn extract_last_json_line_rejects_empty_garbage_and_truncated_stdout() {
        assert!(extract_last_json_line(b"").is_err());
        assert!(extract_last_json_line(b"   \n\t ").is_err());
        assert!(extract_last_json_line(b"plain text output\n").is_err());
        assert!(extract_last_json_line(b"{\"truncated\": 1").is_err());
        assert!(extract_last_json_line(b"[1, 2, 3]").is_err());
        assert_eq!(
            extract_last_json_line(b"log line\n{\"ok\":true}\n")
                .ok()
                .as_deref(),
            Some("{\"ok\":true}")
        );
        assert_eq!(
            extract_last_json_line(b"{\n  \"ok\": true\n}\n")
                .ok()
                .as_deref(),
            Some("{\"ok\":true}")
        );
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn resolve_jury_command_fails_fast_without_cargo_fallback_when_prebuilt_binary_missing() {
        struct TestTempDir(PathBuf);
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
                    let name = format!("{prefix}-{pid}-{nanos}-{seq}");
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

        let tmp = TestTempDir::new("lablife-jury-res");
        let cfg = LabdConfig {
            data_dir: tmp.0.clone(),
            audience_dir: tmp.0.join("audience"),
            solo_dir: tmp.0.clone(),
            repo_root: tmp.0.clone(),
            static_dir: None,
        };
        let args = vec!["eval-role".to_owned()];

        let err = resolve_jury_command_with_env(&cfg, None, &args).unwrap_err();
        assert!(
            err.contains("cargo build --release --bin lablife-jury"),
            "missing actionable build hint: {err}"
        );

        let missing_env =
            resolve_jury_command_with_env(&cfg, Some("/nonexistent/lablife-jury"), &args)
                .unwrap_err();
        assert!(missing_env.contains("LABLIFE_JURY_BIN"));

        let dbg_bin = tmp.0.join("target/debug/lablife-jury");
        std::fs::create_dir_all(dbg_bin.parent().unwrap()).unwrap();
        std::fs::write(&dbg_bin, b"stub").unwrap();
        let (resolved, resolved_args) = resolve_jury_command_with_env(&cfg, None, &args).unwrap();
        assert_eq!(resolved, dbg_bin);
        assert_eq!(resolved_args, args);
    }
}
