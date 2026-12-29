//! Universal `RunMetadata` provenance, structured `tracing` initialization, SQLite WAL
//! truncate checkpoint helper, and `ShutdownGuard` signal listener.

use crate::error::{StoreError, StoreResult};
use jiff::Timestamp;
use lablife_core::{FNV1A_64_OFFSET, fnv1a_64_mix};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tracing_subscriber::EnvFilter;

/// Universal provenance metadata embedded into every experiment DB run, checkpoint, and batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunMetadata {
    pub run_id: String,
    pub command: String,
    pub git_sha: String,
    pub git_dirty: bool,
    pub started_at: String,
    pub host: String,
    pub config_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_model_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rng_seed: Option<String>,
}

impl RunMetadata {
    /// Captures live provenance metadata (`jiff::Timestamp`, git HEAD/dirty status, hostname,
    /// deterministic config hash, and unique run ID).
    #[must_use]
    pub fn capture(
        command: impl Into<String>,
        config_payload: &str,
        parent_model_sha256: Option<String>,
        rng_seed: Option<String>,
    ) -> Self {
        let started_at = Timestamp::now().to_string();
        let command = command.into();
        let (git_sha, git_dirty) = probe_git_state();
        let host = probe_hostname();
        let config_hash = hash_str_hex(config_payload);
        let run_seed = format!(
            "{started_at}:{command}:{git_sha}:{config_hash}:{}",
            std::process::id()
        );
        let run_id = format!("run-{}", hash_str_hex(&run_seed));
        Self {
            run_id,
            command,
            git_sha,
            git_dirty,
            started_at,
            host,
            config_hash,
            parent_model_sha256,
            rng_seed,
        }
    }
}

fn hash_str_hex(s: &str) -> String {
    let mut h = FNV1A_64_OFFSET;
    h = fnv1a_64_mix(h, s.len() as u64);
    for &b in s.as_bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn probe_git_state() -> (String, bool) {
    let sha = Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map_or_else(|| "unknown".to_owned(), |s| s.trim().to_owned());

    let dirty = Command::new("git")
        .args(["status", "--porcelain"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .is_some_and(|o| !o.stdout.is_empty());

    (sha, dirty)
}

fn probe_hostname() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            Command::new("hostname")
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .map(|s| s.trim().to_owned())
        })
        .unwrap_or_else(|| "unknown-host".to_owned())
}

/// Initializes structured `tracing` with `RUST_LOG` filtering (defaults to `default_filter`).
/// Idempotent: subsequent calls in the same process are no-ops.
pub fn init_tracing(default_filter: &str) {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_filter));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .compact()
        .try_init();
}

/// Flushes and truncates the SQLite WAL cleanly on graceful shutdown (`SIGTERM`/`SIGINT`).
pub async fn wal_checkpoint_truncate(pool: &SqlitePool) {
    if let Err(err) = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .execute(pool)
        .await
    {
        tracing::warn!(error = %err, "SQLite WAL truncate checkpoint failed during shutdown");
    }
}

/// Guard owning a cooperative `SIGTERM`/`SIGINT` shutdown flag backed by a dedicated
/// kernel-registered OS signal listener thread.
#[derive(Debug, Clone)]
pub struct ShutdownGuard {
    stop_flag: Arc<AtomicBool>,
}

impl ShutdownGuard {
    /// Installs `SIGTERM`/`SIGINT` handlers and returns a `ShutdownGuard` whose `is_triggered()`
    /// flips to `true` once a shutdown signal arrives.
    pub fn install() -> StoreResult<Self> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        spawn_shutdown_signal_listener(Arc::clone(&stop_flag))?;
        Ok(Self { stop_flag })
    }

    /// Installs `SIGTERM`/`SIGINT` handlers bound to an existing shared `AtomicBool`.
    pub fn from_flag(stop_flag: Arc<AtomicBool>) -> StoreResult<Self> {
        spawn_shutdown_signal_listener(Arc::clone(&stop_flag))?;
        Ok(Self { stop_flag })
    }

    /// Returns a cloned handle to the underlying atomic stop flag.
    #[must_use]
    pub fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop_flag)
    }

    /// Returns a reference to the underlying atomic stop flag.
    #[must_use]
    pub fn as_atomic(&self) -> &AtomicBool {
        &self.stop_flag
    }

    /// Returns `true` once a shutdown signal (or manual `trigger()`) has fired.
    #[must_use]
    pub fn is_triggered(&self) -> bool {
        self.stop_flag.load(Ordering::SeqCst)
    }

    /// Manually triggers shutdown (useful for tests or programmatic stop conditions).
    pub fn trigger(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
    }
}

/// Registers `SIGTERM` and `SIGINT` handlers on a dedicated OS thread with its own Tokio runtime
/// and blocks until kernel signal registration completes. Synchronous compute loops can poll
/// `stop_flag` cleanly without needing an active async poll loop on the main thread.
pub fn spawn_shutdown_signal_listener(stop_flag: Arc<AtomicBool>) -> StoreResult<()> {
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<StoreResult<()>>(1);
    std::thread::Builder::new()
        .name("lablife-shutdown-signal".to_owned())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready_tx.send(Err(StoreError::Signal(format!(
                        "signal tokio runtime: {e}"
                    ))));
                    return;
                }
            };
            rt.block_on(async move {
                #[cfg(unix)]
                {
                    use tokio::signal::unix::{SignalKind, signal};
                    match (
                        signal(SignalKind::terminate()),
                        signal(SignalKind::interrupt()),
                    ) {
                        (Ok(mut sigterm), Ok(mut sigint)) => {
                            let _ = ready_tx.send(Ok(()));
                            tokio::select! {
                                _ = sigint.recv() => {
                                    tracing::info!("Received SIGINT; pausing cleanly after current batch.");
                                }
                                _ = sigterm.recv() => {
                                    tracing::info!("Received SIGTERM; pausing cleanly after current batch.");
                                }
                            }
                            stop_flag.store(true, Ordering::SeqCst);
                        }
                        (Err(e), _) | (_, Err(e)) => {
                            let _ = ready_tx.send(Err(StoreError::Signal(format!(
                                "register unix signal handler: {e}"
                            ))));
                        }
                    }
                }
                #[cfg(not(unix))]
                {
                    let _ = ready_tx.send(Ok(()));
                    let _ = tokio::signal::ctrl_c().await;
                    tracing::info!("Received SIGINT; pausing cleanly after current batch.");
                    stop_flag.store(true, Ordering::SeqCst);
                }
            });
        })
        .map_err(|e| StoreError::Signal(format!("spawn dedicated signal listener thread: {e}")))?;

    ready_rx.recv().map_err(|_| {
        StoreError::Signal("signal listener thread exited before registering handlers".to_owned())
    })?
}
