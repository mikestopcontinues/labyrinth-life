//! Crash-safe atomic file persistence helpers shared across research and training pipelines.

use anyhow::Context;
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

/// Atomically persists a file at `path` by invoking `write_fn` on a unique sibling temporary path
/// (`unique_sibling_tmp_path(path, suffix)`), `sync_all()`-ing the written temp file, and renaming
/// it over `path`. Always removes the temp file on any error so failures never leave partial
/// targets or orphaned temps.
pub fn atomic_write_with_tmp<F>(path: &Path, suffix: &str, write_fn: F) -> anyhow::Result<()>
where
    F: FnOnce(&Path) -> anyhow::Result<()>,
{
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create parent dir {}", parent.display()))?;
    }
    let tmp = unique_sibling_tmp_path(path, suffix);
    let write_res = (|| -> anyhow::Result<()> {
        write_fn(&tmp)?;
        std::fs::File::open(&tmp)
            .and_then(|f| f.sync_all())
            .with_context(|| format!("fsync temp {}", tmp.display()))?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err)
            .with_context(|| format!("rename temp {} to {}", tmp.display(), path.display()));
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
    use std::ops::Deref;

    struct TestTempDir(PathBuf);

    impl TestTempDir {
        fn new(prefix: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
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
    }

    impl Deref for TestTempDir {
        type Target = Path;

        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    impl Drop for TestTempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn atomic_write_bytes_and_json_leave_no_temp_files() {
        let dir = TestTempDir::new("lablife-lab-atomic-io-test");
        let bin_path = dir.join("nested/payload.bin");
        atomic_write_bytes(&bin_path, b"hello-atomic").expect("atomic bytes");
        assert_eq!(
            std::fs::read(&bin_path).expect("read bytes"),
            b"hello-atomic"
        );

        let json_path = dir.join("nested/state.json");
        atomic_write_json(&json_path, &serde_json::json!({"round": 7}), true).expect("atomic json");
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
    }

    #[test]
    fn atomic_write_with_tmp_commits_cleanly_and_cleans_up_without_clobbering_on_error() {
        let dir = TestTempDir::new("lablife-lab-atomic-tmp-fn-test");
        let target = dir.join("nested/checkpoint.bpk");

        atomic_write_with_tmp(&target, ".bpk", |tmp| {
            assert!(tmp.to_string_lossy().ends_with(".bpk"));
            std::fs::write(tmp, b"v1-good-checkpoint")?;
            Ok(())
        })
        .expect("initial atomic write with tmp");
        assert_eq!(
            std::fs::read(&target).expect("read v1"),
            b"v1-good-checkpoint"
        );

        // Simulated partial write followed by failure must remove temp file and preserve target.
        let mut observed_tmp = None;
        let err = atomic_write_with_tmp(&target, ".bpk", |tmp| {
            observed_tmp = Some(tmp.to_path_buf());
            std::fs::write(tmp, b"corrupt-partial")?;
            anyhow::bail!("simulated serialization failure");
        })
        .expect_err("failing closure must return error");
        assert!(err.to_string().contains("simulated serialization failure"));
        assert!(
            !observed_tmp.expect("tmp path recorded").exists(),
            "temp file must be cleaned up on write error"
        );
        assert_eq!(
            std::fs::read(&target).expect("re-read v1"),
            b"v1-good-checkpoint",
            "existing target must remain byte-for-byte intact on error"
        );

        // Closure that returns Ok without writing tmp must fail at fsync and preserve target.
        let missing_err = atomic_write_with_tmp(&target, ".bpk", |_tmp| Ok(()))
            .expect_err("missing temp file must fail at fsync");
        assert!(missing_err.to_string().contains("fsync temp"));
        assert_eq!(
            std::fs::read(&target).expect("re-read v1 after missing tmp"),
            b"v1-good-checkpoint"
        );

        // Subsequent successful write replaces target cleanly with zero leftover temps.
        atomic_write_with_tmp(&target, ".bpk", |tmp| {
            std::fs::write(tmp, b"v2-good-checkpoint")?;
            Ok(())
        })
        .expect("v2 replace");
        assert_eq!(
            std::fs::read(&target).expect("read v2"),
            b"v2-good-checkpoint"
        );
        let leftovers: Vec<_> = std::fs::read_dir(dir.join("nested"))
            .expect("readdir")
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");
    }
}
