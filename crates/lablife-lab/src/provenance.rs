//! Universal `RunMetadata` provenance, structured `tracing` initialization, and graceful
//! SQLite WAL checkpoint shutdown helpers shared across research pipelines.

use anyhow::{Context, Result, anyhow};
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
        let run_seed = format!("{started_at}:{command}:{git_sha}:{config_hash}:{}", std::process::id());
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

/// Initializes structured `tracing` with `RUST_LOG` filtering (defaults to `info`).
/// Idempotent: subsequent calls in the same process are no-ops.
pub fn init_tracing(default_filter: &str) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(default_filter));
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

/// Registers `SIGTERM` and `SIGINT` handlers on a dedicated OS thread with its own Tokio runtime
/// and blocks until kernel signal registration completes. Synchronous compute loops can poll
/// `stop_flag` cleanly without needing an active async poll loop on the main thread.
pub fn spawn_shutdown_signal_listener(stop_flag: Arc<AtomicBool>) -> Result<()> {
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<()>>(1);
    std::thread::Builder::new()
        .name("lablife-shutdown-signal".to_owned())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready_tx.send(Err(anyhow!("signal tokio runtime: {e}")));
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
                            let _ = ready_tx.send(Err(anyhow!("register unix signal handler: {e}")));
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
        .context("spawn dedicated signal listener thread")?;

    ready_rx
        .recv()
        .map_err(|_| anyhow!("signal listener thread exited before registering handlers"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Row;
    use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
    use std::path::{Path, PathBuf};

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
                let seq = SEQ.fetch_add(1, Ordering::Relaxed);
                let name = format!("{prefix}-{pid}-{nanos}-{seq}");
                let path = base.join(name);
                match std::fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(err) => {
                        panic!("failed to create test temp dir {}: {err}", path.display())
                    }
                }
            }
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestTempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn run_metadata_capture_populates_provenance_and_hashes_config_deterministically() {
        let meta_a = RunMetadata::capture(
            "lablife-az sweep --dry-run",
            r#"{"axis":"board","players":4}"#,
            Some("abc123def456".to_owned()),
            Some("seed-42".to_owned()),
        );
        let meta_b = RunMetadata::capture(
            "lablife-az sweep --dry-run",
            r#"{"axis":"board","players":4}"#,
            None,
            None,
        );
        let meta_c = RunMetadata::capture(
            "lablife-az sweep --dry-run",
            r#"{"axis":"board","players":6}"#,
            None,
            None,
        );

        assert!(meta_a.run_id.starts_with("run-"));
        assert_eq!(meta_a.run_id.len(), 20);
        assert_eq!(meta_a.command, "lablife-az sweep --dry-run");
        assert_ne!(meta_a.git_sha, "");
        assert!(meta_a.started_at.parse::<Timestamp>().is_ok());
        assert_ne!(meta_a.host, "");
        assert_eq!(meta_a.config_hash.len(), 16);
        assert!(meta_a.config_hash.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(meta_a.config_hash, meta_b.config_hash);
        assert_ne!(meta_a.config_hash, meta_c.config_hash);
        assert_eq!(
            meta_a.parent_model_sha256.as_deref(),
            Some("abc123def456")
        );
        assert_eq!(meta_a.rng_seed.as_deref(), Some("seed-42"));

        let json_a = serde_json::to_value(&meta_a).expect("serialize meta_a");
        assert_eq!(json_a["runId"], meta_a.run_id);
        assert_eq!(json_a["configHash"], meta_a.config_hash);
        assert_eq!(json_a["parentModelSha256"], "abc123def456");
        assert_eq!(json_a["rngSeed"], "seed-42");
        let parsed_a: RunMetadata =
            serde_json::from_value(json_a).expect("round-trip deserialize meta_a");
        assert_eq!(parsed_a, meta_a);

        // Optional None fields must be omitted via skip_serializing_if.
        let json_b = serde_json::to_value(&meta_b).expect("serialize meta_b");
        assert!(json_b.get("parentModelSha256").is_none());
        assert!(json_b.get("rngSeed").is_none());
    }

    #[tokio::test]
    async fn wal_checkpoint_truncate_flushes_and_truncates_wal_file_to_zero_bytes() {
        let tmp = TestTempDir::new("lablife-provenance-wal");
        let db_path = tmp.path().join("wal-truncate.sqlite");
        let wal_path = PathBuf::from(format!("{}-wal", db_path.display()));

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(&db_path)
                    .create_if_missing(true)
                    .journal_mode(SqliteJournalMode::Wal),
            )
            .await
            .expect("open WAL sqlite db");

        // Disable automatic WAL checkpoints so committed writes accumulate in `-wal`.
        sqlx::query("PRAGMA wal_autocheckpoint = 0;")
            .execute(&pool)
            .await
            .expect("disable autocheckpoint");
        sqlx::query("CREATE TABLE items (id INTEGER PRIMARY KEY, payload TEXT NOT NULL);")
            .execute(&pool)
            .await
            .expect("create table");

        let payload = "x".repeat(2048);
        let mut tx = pool.begin().await.expect("begin tx");
        for id in 0..40i64 {
            sqlx::query("INSERT INTO items (id, payload) VALUES (?, ?);")
                .bind(id)
                .bind(&payload)
                .execute(&mut *tx)
                .await
                .expect("insert item");
        }
        tx.commit().await.expect("commit tx");

        let wal_len_before = std::fs::metadata(&wal_path)
            .expect("WAL file must exist after uncheckpointed writes")
            .len();
        assert!(
            wal_len_before > 0,
            "expected non-empty -wal before checkpoint, got {wal_len_before}"
        );

        wal_checkpoint_truncate(&pool).await;

        let wal_len_after = std::fs::metadata(&wal_path).map_or(0, |m| m.len());
        assert_eq!(
            wal_len_after, 0,
            "wal_checkpoint_truncate must truncate -wal to 0 bytes (got {wal_len_after})"
        );
        pool.close().await;

        // Re-open read-only and verify all 40 rows were flushed cleanly to the main DB file.
        let ro_pool = crate::open_sqlite_read_only(&db_path, 1)
            .await
            .expect("reopen read-only");
        let count: i64 = sqlx::query("SELECT COUNT(*) FROM items;")
            .fetch_one(&ro_pool)
            .await
            .expect("count items")
            .try_get(0)
            .expect("decode count");
        assert_eq!(count, 40);
        ro_pool.close().await;
    }

    #[test]
    fn spawn_shutdown_signal_listener_registers_and_handles_sigterm() {
        let stop_flag = Arc::new(AtomicBool::new(false));
        spawn_shutdown_signal_listener(Arc::clone(&stop_flag))
            .expect("register shutdown signal listener");
        assert!(
            !stop_flag.load(Ordering::SeqCst),
            "stop_flag must start false before any signal arrives"
        );

        #[cfg(unix)]
        {
            let status = Command::new("kill")
                .args(["-TERM", &std::process::id().to_string()])
                .status()
                .expect("invoke kill -TERM on self");
            assert!(status.success(), "kill -TERM exited with {status}");

            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while !stop_flag.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(
                stop_flag.load(Ordering::SeqCst),
                "SIGTERM must set shutdown stop_flag to true"
            );
        }
    }
}
