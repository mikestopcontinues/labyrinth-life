//! Local CLI judge provider (e.g. `grok`) invoking a non-interactive subprocess with JSON output
//! and process-group termination on timeout.

use super::{BoxFuture, JudgeProvider, JudgeRequest, truncate_chars};
use crate::error::{JuryError, JuryResult};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

const POST_EXIT_PIPE_DRAIN_BUDGET: Duration = Duration::from_millis(250);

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

/// Local CLI provider (e.g. `grok`) invoking a non-interactive subprocess with JSON output.
pub struct CliJudgeProvider {
    name: String,
    binary: String,
    extra_args: Vec<String>,
}

impl CliJudgeProvider {
    pub fn new(
        name: impl Into<String>,
        binary: impl Into<String>,
        extra_args: Vec<String>,
    ) -> Self {
        Self {
            name: name.into(),
            binary: binary.into(),
            extra_args,
        }
    }
}

impl JudgeProvider for CliJudgeProvider {
    fn provider_name(&self) -> &str {
        &self.name
    }

    fn judge_json<'a>(&'a self, req: &'a JudgeRequest) -> BoxFuture<'a, JuryResult<Value>> {
        Box::pin(async move {
            let prompt = if req.system_prompt.trim().is_empty() {
                req.user_prompt.clone()
            } else {
                format!("{}\n\n{}", req.system_prompt.trim(), req.user_prompt)
            };
            let mut cmd = Command::new(&self.binary);
            cmd.current_dir(std::env::temp_dir())
                .kill_on_drop(true)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .args(&self.extra_args)
                .arg("-p")
                .arg(&prompt)
                .arg("-m")
                .arg(&req.model)
                .arg("--output-format")
                .arg("json");
            if let Some(schema) = &req.json_schema {
                cmd.arg("--json-schema").arg(schema.to_string());
            }
            #[cfg(unix)]
            {
                cmd.process_group(0);
            }
            let mut child = cmd.spawn().map_err(|e| JuryError::ProviderFailed {
                provider: self.name.clone(),
                detail: format!("failed to spawn {}: {e}", self.binary),
            })?;
            let child_pid = child.id();
            let stdout_handle = child.stdout.take().map(|mut pipe| {
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let _ = pipe.read_to_end(&mut buf).await;
                    buf
                })
            });
            let stderr_handle = child.stderr.take().map(|mut pipe| {
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let _ = pipe.read_to_end(&mut buf).await;
                    buf
                })
            });

            let status =
                match tokio::time::timeout(Duration::from_secs(req.timeout_secs), child.wait())
                    .await
                {
                    Ok(Ok(status)) => status,
                    Ok(Err(e)) => {
                        kill_process_group_and_child(&mut child, child_pid).await;
                        if let Some(h) = stdout_handle {
                            h.abort();
                        }
                        if let Some(h) = stderr_handle {
                            h.abort();
                        }
                        return Err(JuryError::ProviderFailed {
                            provider: self.name.clone(),
                            detail: format!("failed waiting on {}: {e}", self.binary),
                        });
                    }
                    Err(_) => {
                        kill_process_group_and_child(&mut child, child_pid).await;
                        if let Some(h) = stdout_handle {
                            h.abort();
                        }
                        if let Some(h) = stderr_handle {
                            h.abort();
                        }
                        return Err(JuryError::ProviderFailed {
                            provider: self.name.clone(),
                            detail: format!("timed out after {}s", req.timeout_secs),
                        });
                    }
                };

            let drain = |handle: Option<tokio::task::JoinHandle<Vec<u8>>>| async move {
                let Some(mut h) = handle else {
                    return Vec::new();
                };
                if let Ok(Ok(buf)) = tokio::time::timeout(POST_EXIT_PIPE_DRAIN_BUDGET, &mut h).await
                {
                    buf
                } else {
                    h.abort();
                    Vec::new()
                }
            };
            let (stdout_bytes, stderr_bytes) =
                tokio::join!(drain(stdout_handle), drain(stderr_handle));

            if !status.success() {
                let err = String::from_utf8_lossy(&stderr_bytes);
                return Err(JuryError::ProviderFailed {
                    provider: self.name.clone(),
                    detail: format!("exit {:?}: {}", status.code(), truncate_chars(&err, 300)),
                });
            }
            let stdout = String::from_utf8_lossy(&stdout_bytes);
            super::parse_json_object_from_text(&stdout)
        })
    }
}

use serde_json::Value;
