//! Crash-safe atomic file persistence, canonical data-dir resolution, read-only SQLite WAL
//! connection helpers, universal `RunMetadata` provenance, structured `tracing`, and graceful
//! shutdown helpers.

mod gpu_lock;
mod provenance;

pub use gpu_lock::{
    DEFAULT_GPU_LOCK_FILENAME, GpuLease, GpuLeaseRecord, default_gpu_lock_path, inspect_gpu_lease,
    is_pid_alive_os,
};
pub use provenance::{
    RunMetadata, ShutdownGuard, init_tracing, spawn_shutdown_signal_listener,
    wal_checkpoint_truncate,
};

use crate::error::{StoreError, StoreResult};
use serde::Serialize;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Resolves the canonical Labyrinth Life runtime data directory from `LABLIFE_DATA_DIR`,
/// `LLLAB_DATA_DIR`, or `$HOME/.local/share/lablife`.
#[must_use]
pub fn resolve_default_data_dir() -> PathBuf {
    for key in ["LABLIFE_DATA_DIR", "LLLAB_DATA_DIR"] {
        if let Ok(val) = std::env::var(key)
            && !val.trim().is_empty()
        {
            return PathBuf::from(val.trim());
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_owned());
    PathBuf::from(home).join(".local/share/lablife")
}

/// Opens a read-only SQLite WAL pool with `query_only = ON` and a 5-second busy timeout.
pub async fn open_sqlite_read_only(
    db_path: &Path,
    max_connections: u32,
) -> StoreResult<SqlitePool> {
    let opts = SqliteConnectOptions::new()
        .filename(db_path)
        .read_only(true)
        .busy_timeout(Duration::from_millis(5000))
        .pragma("query_only", "ON");

    SqlitePoolOptions::new()
        .max_connections(max_connections.max(1))
        .connect_with(opts)
        .await
        .map_err(StoreError::Sqlx)
}

/// Returns a unique sibling temporary path in the same directory as `path`
/// (`.<name>.tmp.<pid>.<seq><suffix>`), ensuring atomic same-filesystem renames.
///
/// Passing an explicit extension suffix (e.g. `".bpk"`) preserves formats like Burnpack
/// that inspect the trailing file extension.
#[must_use]
pub fn unique_sibling_tmp_path(path: &Path, suffix: &str) -> PathBuf {
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let base_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("artifact");
    let tmp_name = format!(".{base_name}.tmp.{}.{seq}{suffix}", std::process::id());
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from(&tmp_name), |p| p.join(&tmp_name))
}

/// Atomically writes `bytes` to `path` via a unique sibling temp file
/// (`.<name>.tmp.<pid>.<seq>` -> `write_all` -> `sync_all` -> `rename`), removing the temp file
/// on any I/O failure so crashes or errors never leave half-written targets or orphaned temps.
pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> StoreResult<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| StoreError::io("create parent dir", parent, err))?;
    }
    let tmp = unique_sibling_tmp_path(path, "");

    let write_res = (|| -> StoreResult<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|err| StoreError::io("create temp", &tmp, err))?;
        file.write_all(bytes)
            .map_err(|err| StoreError::io("write temp", &tmp, err))?;
        file.sync_all()
            .map_err(|err| StoreError::io("fsync temp", &tmp, err))?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(StoreError::io("rename temp", path, err));
    }
    Ok(())
}

/// Atomically persists a file at `path` by invoking `write_fn` on a unique sibling temporary path
/// (`unique_sibling_tmp_path(path, suffix)`), `sync_all()`-ing the written temp file, and renaming
/// it over `path`. Always removes the temp file on any error so failures never leave partial
/// targets or orphaned temps.
pub fn atomic_write_with_tmp<F, E>(path: &Path, suffix: &str, write_fn: F) -> StoreResult<()>
where
    F: FnOnce(&Path) -> Result<(), E>,
    E: std::fmt::Display,
{
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| StoreError::io("create parent dir", parent, err))?;
    }
    let tmp = unique_sibling_tmp_path(path, suffix);
    let write_res = (|| -> StoreResult<()> {
        write_fn(&tmp).map_err(|err| StoreError::WriteCallback {
            path: tmp.display().to_string(),
            detail: err.to_string(),
        })?;
        std::fs::File::open(&tmp)
            .and_then(|f| f.sync_all())
            .map_err(|err| StoreError::io("fsync temp", &tmp, err))?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(StoreError::io("rename temp", path, err));
    }
    Ok(())
}

/// Atomically serializes `value` as JSON (pretty with trailing newline, or compact) and persists
/// it to `path` via `atomic_write_bytes`.
pub fn write_json_atomic<T: Serialize + ?Sized>(
    path: &Path,
    value: &T,
    pretty: bool,
) -> StoreResult<()> {
    let mut bytes = if pretty {
        serde_json::to_vec_pretty(value)?
    } else {
        serde_json::to_vec(value)?
    };
    if pretty {
        bytes.push(b'\n');
    }
    atomic_write_bytes(path, &bytes)
}

/// Alias for `write_json_atomic` preserving ergonomic naming for trainer callers.
pub fn atomic_write_json<T: Serialize + ?Sized>(
    path: &Path,
    value: &T,
    pretty: bool,
) -> StoreResult<()> {
    write_json_atomic(path, value, pretty)
}
