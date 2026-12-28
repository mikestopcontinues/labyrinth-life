//! Crash-safe atomic file persistence helpers shared across research and training pipelines.

use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Returns a unique sibling temporary path in the same directory as `path`
/// (`.<stem>.tmp.<pid>.<seq><suffix>`), ensuring atomic same-filesystem renames.
///
/// When `suffix` is empty, the format matches `.<file_name>.tmp.<pid>.<seq>`.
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
pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = unique_sibling_tmp_path(path, "");

    let write_res = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

/// Atomically serializes `value` as JSON (pretty or compact) and persists it to `path`.
pub fn atomic_write_json<T: Serialize + ?Sized>(
    path: &Path,
    value: &T,
    pretty: bool,
) -> std::io::Result<()> {
    let bytes = if pretty {
        serde_json::to_vec_pretty(value)
    } else {
        serde_json::to_vec(value)
    }
    .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    atomic_write_bytes(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_bytes_and_json_leave_no_temp_files() {
        let dir = std::env::temp_dir().join(format!(
            "lablife-lab-atomic-io-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let bin_path = dir.join("nested/payload.bin");
        atomic_write_bytes(&bin_path, b"hello-atomic").expect("atomic bytes");
        assert_eq!(std::fs::read(&bin_path).expect("read bytes"), b"hello-atomic");

        let json_path = dir.join("nested/state.json");
        atomic_write_json(&json_path, &serde_json::json!({"round": 7}), true)
            .expect("atomic json");
        let parsed: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&json_path).expect("read json"))
                .expect("parse json");
        assert_eq!(parsed["round"], 7);

        let leftovers: Vec<_> = std::fs::read_dir(dir.join("nested"))
            .expect("readdir")
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");

        let tmp_bpk = unique_sibling_tmp_path(&dir.join("best.bpk"), ".bpk");
        assert!(tmp_bpk.to_string_lossy().ends_with(".bpk"));
        assert!(tmp_bpk.to_string_lossy().contains(".tmp."));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
