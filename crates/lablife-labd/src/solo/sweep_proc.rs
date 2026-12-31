//! Fail-closed Unix process-group supervisor for `POST /api/solo/sync-cosmo`.
//!
//! Retains the `OwnedMutexGuard` inside a detached Tokio task until the kernel confirms the
//! spawned process group is gone (`PgidProbe::Gone`) on exit, timeout, or caller future drop.

use crate::error::{LabdError, LabdResult};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio::sync::{OwnedMutexGuard, oneshot};

#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PgidProbe {
    Gone,
    Alive,
    ProbeError,
}

#[cfg(unix)]
fn kill_binary() -> &'static str {
    if std::path::Path::new("/bin/kill").is_file() {
        "/bin/kill"
    } else {
        "kill"
    }
}

#[cfg(unix)]
pub(super) fn parse_pgid_output(res: std::io::Result<std::process::Output>) -> PgidProbe {
    match res {
        Ok(out) if out.status.success() => PgidProbe::Alive,
        Ok(out)
            if out.status.code() == Some(1)
                && String::from_utf8_lossy(&out.stderr)
                    .to_ascii_lowercase()
                    .contains("no such process") =>
        {
            PgidProbe::Gone
        }
        Ok(out) => {
            tracing::warn!(
                "ambiguous kill -0 pgid probe (status={}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            );
            PgidProbe::ProbeError
        }
        Err(err) => {
            tracing::warn!("failed probing process group via kill -0: {err}");
            PgidProbe::ProbeError
        }
    }
}

#[cfg(unix)]
async fn send_pgid_signal(pgid: u32, sig: &str) {
    let neg_pgid = format!("-{pgid}");
    if let Err(err) = Command::new(kill_binary())
        .args([sig, "--", &neg_pgid])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
    {
        tracing::warn!("failed sending {sig} to pgid {pgid}: {err}");
    }
}

#[cfg(unix)]
async fn probe_pgid(pgid: u32) -> PgidProbe {
    let neg_pgid = format!("-{pgid}");
    let res = Command::new(kill_binary())
        .env("LC_ALL", "C")
        .args(["-0", "--", &neg_pgid])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await;
    parse_pgid_output(res)
}

#[cfg(unix)]
async fn wait_for_pgid_gone(
    pgid: u32,
    fast_wait: Duration,
    done_tx: Option<(
        &mut Option<oneshot::Sender<SupervisorOutcome>>,
        SupervisorOutcome,
    )>,
) {
    let deadline = tokio::time::Instant::now() + fast_wait;
    let (mut ticks, mut escalated, mut done) = (0u32, false, done_tx);
    loop {
        if probe_pgid(pgid).await == PgidProbe::Gone {
            return;
        }
        if !escalated && tokio::time::Instant::now() >= deadline {
            tracing::error!(
                "pgid {pgid} unconfirmed after {}s; retaining sync lock",
                fast_wait.as_secs()
            );
            escalated = true;
            if let Some((slot, outcome)) = done.take()
                && let Some(tx) = slot.take()
            {
                let _ = tx.send(outcome);
            }
        }
        ticks = ticks.wrapping_add(1);
        if escalated || ticks.is_multiple_of(8) {
            send_pgid_signal(pgid, "-KILL").await;
        }
        tokio::time::sleep(Duration::from_millis(if escalated { 500 } else { 25 })).await;
    }
}

async fn kill_process_group_and_wait(
    child: &mut Child,
    pid: Option<u32>,
    grace: Duration,
    done_tx: Option<(
        &mut Option<oneshot::Sender<SupervisorOutcome>>,
        SupervisorOutcome,
    )>,
) {
    #[cfg(unix)]
    if let Some(pgid) = pid {
        send_pgid_signal(pgid, "-TERM").await;
        let reaped = matches!(tokio::time::timeout(grace, child.wait()).await, Ok(Ok(_)));
        if !reaped || probe_pgid(pgid).await != PgidProbe::Gone {
            send_pgid_signal(pgid, "-KILL").await;
            let _ = child.kill().await;
            let _ = child.wait().await;
            wait_for_pgid_gone(pgid, Duration::from_secs(3), done_tx).await;
        }
        return;
    }
    #[cfg(not(unix))]
    let _ = (pid, grace, done_tx);
    let _ = child.kill().await;
    let _ = child.wait().await;
}

struct CancelOnDrop {
    tx: Option<oneshot::Sender<()>>,
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(());
        }
    }
}

enum SupervisorOutcome {
    Exited {
        status: std::process::ExitStatus,
        out_buf: Vec<u8>,
        err_buf: Vec<u8>,
    },
    TimedOut,
    WaitError(String),
}

enum SelectOutcome {
    Cancelled,
    TimedOut,
    Finished(Vec<u8>, Vec<u8>, std::io::Result<std::process::ExitStatus>),
}

/// Runs `cmd` inside its own Unix process group under a detached supervisor that retains `guard`
/// until the entire process group is confirmed gone on completion, timeout, or caller drop.
pub(super) async fn run_script_supervised(
    mut cmd: Command,
    timeout: Duration,
    guard: OwnedMutexGuard<()>,
) -> LabdResult<(std::process::ExitStatus, Vec<u8>, Vec<u8>)> {
    cmd.kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    cmd.process_group(0);

    let mut child = cmd
        .spawn()
        .map_err(|e| LabdError::Internal(anyhow::anyhow!("failed spawning sync script: {e}")))?;
    let pid = child.id();
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();

    let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
    let (done_tx, done_rx) = oneshot::channel::<SupervisorOutcome>();
    let mut cancel_guard = CancelOnDrop {
        tx: Some(cancel_tx),
    };

    tokio::spawn(async move {
        let _lock = guard;
        let sel = {
            let mut out_buf = Vec::new();
            let mut err_buf = Vec::new();
            let work = async {
                let out_fut = async {
                    if let Some(mut r) = stdout.take() {
                        let _ = r.read_to_end(&mut out_buf).await;
                    }
                };
                let err_fut = async {
                    if let Some(mut r) = stderr.take() {
                        let _ = r.read_to_end(&mut err_buf).await;
                    }
                };
                tokio::join!(out_fut, err_fut);
                let status = child.wait().await;
                (out_buf, err_buf, status)
            };
            let sleep = tokio::time::sleep(timeout);
            tokio::pin!(work, sleep);
            tokio::select! {
                biased;
                _ = &mut cancel_rx => SelectOutcome::Cancelled,
                () = &mut sleep => SelectOutcome::TimedOut,
                (o, e, s) = &mut work => SelectOutcome::Finished(o, e, s),
            }
        };
        let mut done_slot = Some(done_tx);
        match sel {
            SelectOutcome::Cancelled => {
                kill_process_group_and_wait(&mut child, pid, Duration::from_millis(500), None)
                    .await;
            }
            SelectOutcome::TimedOut => {
                kill_process_group_and_wait(
                    &mut child,
                    pid,
                    Duration::from_millis(500),
                    Some((&mut done_slot, SupervisorOutcome::TimedOut)),
                )
                .await;
                if let Some(tx) = done_slot.take() {
                    let _ = tx.send(SupervisorOutcome::TimedOut);
                }
            }
            SelectOutcome::Finished(out_buf, err_buf, Ok(status)) => {
                #[cfg(unix)]
                if let Some(pgid) = pid
                    && probe_pgid(pgid).await != PgidProbe::Gone
                {
                    let err_msg = "process group did not confirm exit after 3s; sync lock retained"
                        .to_owned();
                    kill_process_group_and_wait(
                        &mut child,
                        pid,
                        Duration::from_millis(500),
                        Some((&mut done_slot, SupervisorOutcome::WaitError(err_msg))),
                    )
                    .await;
                }
                if let Some(tx) = done_slot.take() {
                    let _ = tx.send(SupervisorOutcome::Exited {
                        status,
                        out_buf,
                        err_buf,
                    });
                }
            }
            SelectOutcome::Finished(_, _, Err(e)) => {
                let msg = e.to_string();
                #[cfg(unix)]
                if let Some(pgid) = pid
                    && probe_pgid(pgid).await != PgidProbe::Gone
                {
                    kill_process_group_and_wait(
                        &mut child,
                        pid,
                        Duration::from_millis(500),
                        Some((&mut done_slot, SupervisorOutcome::WaitError(msg.clone()))),
                    )
                    .await;
                }
                if let Some(tx) = done_slot.take() {
                    let _ = tx.send(SupervisorOutcome::WaitError(msg));
                }
            }
        }
    });

    let outcome = done_rx
        .await
        .map_err(|_| LabdError::Internal(anyhow::anyhow!("Cosmo sync supervisor dropped")))?;
    let _ = cancel_guard.tx.take();
    match outcome {
        SupervisorOutcome::Exited {
            status,
            out_buf,
            err_buf,
        } => Ok((status, out_buf, err_buf)),
        SupervisorOutcome::TimedOut => Err(LabdError::Internal(anyhow::anyhow!(
            "Cosmo sync timed out after {}s",
            timeout.as_secs()
        ))),
        SupervisorOutcome::WaitError(msg) => Err(LabdError::Internal(anyhow::anyhow!(
            "Cosmo sync failed: {msg}"
        ))),
    }
}
