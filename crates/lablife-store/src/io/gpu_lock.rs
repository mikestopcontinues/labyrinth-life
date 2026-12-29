//! Single-owner Metal GPU lease guard (`~/.local/share/lablife/gpu.lock`).
//!
//! Prevents concurrent macOS Metal GPU trainers (`lablife-az`, `lablife-solo-az`) from
//! contending for unified GPU memory/compute while permitting automatic, race-free recovery
//! from crashed processes whose PID is no longer alive on the same host.

use super::provenance::{UNKNOWN_HOST, probe_hostname};
use super::{resolve_default_data_dir, unique_sibling_tmp_path};
use crate::error::{StoreError, StoreResult};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Default filename under the Labyrinth Life runtime data directory (`~/.local/share/lablife`).
pub const DEFAULT_GPU_LOCK_FILENAME: &str = "gpu.lock";

/// Metadata stored inside `gpu.lock` identifying the current Metal GPU lease holder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuLeaseRecord {
    pub owner: String,
    pub pid: u32,
    pub command: String,
    pub started_at: String,
    pub host: String,
}

/// Returns the default Metal GPU lease path (`<data-dir>/gpu.lock`).
#[must_use]
pub fn default_gpu_lock_path() -> PathBuf {
    resolve_default_data_dir().join(DEFAULT_GPU_LOCK_FILENAME)
}

/// Persistent sibling coordinator file used to serialize stale-lock eviction and release via
/// kernel `flock` (`File::lock`), preventing concurrent eviction TOCTOU races without `unsafe`.
fn coordinator_lock_path(path: &Path) -> PathBuf {
    let base_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(DEFAULT_GPU_LOCK_FILENAME);
    let coord_name = format!(".{base_name}.evict");
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from(&coord_name), |p| p.join(&coord_name))
}

fn lock_coordinator(path: &Path) -> StoreResult<File> {
    let coord_path = coordinator_lock_path(path);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&coord_path)
        .map_err(|err| StoreError::io("open gpu lease coordinator", &coord_path, err))?;
    file.lock()
        .map_err(|err| StoreError::io("lock gpu lease coordinator", &coord_path, err))?;
    Ok(file)
}

/// Reads and parses an existing GPU lease file if present.
///
/// Returns `Ok(None)` when the lock file does not exist and fails loud on corrupt JSON or I/O errors.
pub fn inspect_gpu_lease(path: &Path) -> StoreResult<Option<GpuLeaseRecord>> {
    match std::fs::read_to_string(path) {
        Ok(raw) => {
            let record: GpuLeaseRecord = serde_json::from_str(&raw).map_err(|err| {
                StoreError::InvalidData(format!(
                    "corrupt Metal GPU lease file at {}: {err}",
                    path.display()
                ))
            })?;
            Ok(Some(record))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(StoreError::io("read gpu lease", path, err)),
    }
}

/// Checks whether a local OS process `pid` is alive without using `unsafe` code.
///
/// Rejects `pid == 0` and values exceeding `i32::MAX` (`pid_t`) so process-group or invalid
/// negative signals are never emitted.
#[must_use]
pub fn is_pid_alive_os(pid: u32) -> bool {
    if pid == 0 || i32::try_from(pid).is_err() {
        return false;
    }
    #[cfg(unix)]
    {
        let Ok(output) = Command::new("kill")
            .env("LC_ALL", "C")
            .args(["-0", &pid.to_string()])
            .output()
        else {
            // Fail closed (assume alive) if `kill` cannot be executed.
            return true;
        };
        if output.status.success() {
            return true;
        }
        let stderr = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
        // `EPERM` means the PID exists and belongs to another user.
        stderr.contains("operation not permitted") || stderr.contains("not permitted")
    }
    #[cfg(not(unix))]
    {
        // Conservative fallback on non-Unix hosts: avoid evicting unknown processes.
        let _ = pid;
        true
    }
}

/// RAII lease guard holding exclusive ownership of the local Metal GPU lock file.
///
/// Dropping the guard removes the lock file only if it still matches this lease's exact record.
#[derive(Debug)]
pub struct GpuLease {
    path: PathBuf,
    record: GpuLeaseRecord,
    released: bool,
}

impl GpuLease {
    /// Acquires the default Metal GPU lease (`~/.local/share/lablife/gpu.lock`).
    pub fn acquire(owner: impl Into<String>, command: impl Into<String>) -> StoreResult<Self> {
        Self::acquire_at(default_gpu_lock_path(), owner, command)
    }

    /// Acquires a Metal GPU lease at an explicit path using OS PID liveness checks.
    pub fn acquire_at(
        path: impl Into<PathBuf>,
        owner: impl Into<String>,
        command: impl Into<String>,
    ) -> StoreResult<Self> {
        Self::acquire_with_liveness(path, owner, command, is_pid_alive_os)
    }

    /// Acquires a Metal GPU lease at `path` using a caller-supplied PID liveness probe.
    ///
    /// Serializes stale-lock inspection, eviction, and atomic `hard_link` under a kernel-managed
    /// sibling coordinator `flock` (`File::lock`) so concurrent callers can never unlink a live
    /// winner's lease or observe a half-written JSON file.
    pub fn acquire_with_liveness<F>(
        path: impl Into<PathBuf>,
        owner: impl Into<String>,
        command: impl Into<String>,
        is_pid_alive: F,
    ) -> StoreResult<Self>
    where
        F: Fn(u32) -> bool,
    {
        let path = path.into();
        let owner = owner.into();
        let command = command.into();
        if owner.trim().is_empty() {
            return Err(StoreError::Validation(
                "GPU lease owner must not be empty".to_owned(),
            ));
        }
        if command.trim().is_empty() {
            return Err(StoreError::Validation(
                "GPU lease command must not be empty".to_owned(),
            ));
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|err| StoreError::io("create gpu lease parent dir", parent, err))?;
        }

        let record = GpuLeaseRecord {
            owner,
            pid: std::process::id(),
            command,
            started_at: Timestamp::now().to_string(),
            host: probe_hostname(),
        };
        let mut payload = serde_json::to_vec_pretty(&record)?;
        payload.push(b'\n');

        let tmp = unique_sibling_tmp_path(&path, ".lock");
        let write_res = (|| -> StoreResult<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .map_err(|err| StoreError::io("create temp gpu lease", &tmp, err))?;
            file.write_all(&payload)
                .map_err(|err| StoreError::io("write temp gpu lease", &tmp, err))?;
            file.sync_all()
                .map_err(|err| StoreError::io("fsync temp gpu lease", &tmp, err))?;
            Ok(())
        })();
        if let Err(err) = write_res {
            let _ = std::fs::remove_file(&tmp);
            return Err(err);
        }

        let acquire_res = Self::acquire_serialized(&tmp, &path, &record, &is_pid_alive);
        let _ = std::fs::remove_file(&tmp);
        acquire_res
    }

    fn acquire_serialized<F>(
        tmp: &Path,
        path: &Path,
        record: &GpuLeaseRecord,
        is_pid_alive: &F,
    ) -> StoreResult<Self>
    where
        F: Fn(u32) -> bool,
    {
        // Hold exclusive kernel flock on sibling `.evict` file across check + optional eviction + link.
        let _coord_guard = lock_coordinator(path)?;

        match std::fs::hard_link(tmp, path) {
            Ok(()) => {
                tracing::info!(
                    owner = %record.owner,
                    pid = record.pid,
                    command = %record.command,
                    path = %path.display(),
                    "Acquired Metal GPU lease"
                );
                return Ok(Self {
                    path: path.to_path_buf(),
                    record: record.clone(),
                    released: false,
                });
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(err) => {
                return Err(StoreError::io("hard_link gpu lease", path, err));
            }
        }

        if let Some(existing) = inspect_gpu_lease(path)? {
            let same_host = existing.host != UNKNOWN_HOST && existing.host == record.host;
            let is_stale = same_host && existing.pid != record.pid && !is_pid_alive(existing.pid);
            if !is_stale {
                return Err(StoreError::GpuBusy {
                    path: path.display().to_string(),
                    holder: Box::new(existing),
                });
            }
            tracing::warn!(
                stale_owner = %existing.owner,
                stale_pid = existing.pid,
                stale_command = %existing.command,
                path = %path.display(),
                "Removing stale Metal GPU lease for exited process"
            );
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(rm_err) if rm_err.kind() == std::io::ErrorKind::NotFound => {}
                Err(rm_err) => {
                    return Err(StoreError::io("remove stale gpu lease", path, rm_err));
                }
            }
        }

        // Still inside `_coord_guard`: immediately link our lease file into place.
        match std::fs::hard_link(tmp, path) {
            Ok(()) => {
                tracing::info!(
                    owner = %record.owner,
                    pid = record.pid,
                    command = %record.command,
                    path = %path.display(),
                    "Acquired Metal GPU lease after stale recovery"
                );
                Ok(Self {
                    path: path.to_path_buf(),
                    record: record.clone(),
                    released: false,
                })
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                if let Some(existing) = inspect_gpu_lease(path)? {
                    return Err(StoreError::GpuBusy {
                        path: path.display().to_string(),
                        holder: Box::new(existing),
                    });
                }
                Err(StoreError::io("hard_link gpu lease", path, err))
            }
            Err(err) => Err(StoreError::io("hard_link gpu lease", path, err)),
        }
    }

    /// Returns metadata for the active lease.
    #[must_use]
    pub fn record(&self) -> &GpuLeaseRecord {
        &self.record
    }

    /// Returns the filesystem path of this lease file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Explicitly releases the lease, surfacing any filesystem error.
    pub fn release(mut self) -> StoreResult<()> {
        self.release_inner()
    }

    fn release_inner(&mut self) -> StoreResult<()> {
        if self.released {
            return Ok(());
        }
        self.released = true;
        if !self.path.exists() {
            return Ok(());
        }
        let _coord_guard = lock_coordinator(&self.path)?;
        let Some(existing) = inspect_gpu_lease(&self.path)? else {
            return Ok(());
        };
        if existing == self.record {
            match std::fs::remove_file(&self.path) {
                Ok(()) => {
                    tracing::info!(
                        owner = %self.record.owner,
                        pid = self.record.pid,
                        path = %self.path.display(),
                        "Released Metal GPU lease"
                    );
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(StoreError::io("remove gpu lease", &self.path, err)),
            }
        }
        Ok(())
    }
}

impl Drop for GpuLease {
    fn drop(&mut self) {
        if let Err(err) = self.release_inner() {
            tracing::warn!(
                error = %err,
                path = %self.path.display(),
                "Failed to clean up Metal GPU lease on drop"
            );
        }
    }
}
