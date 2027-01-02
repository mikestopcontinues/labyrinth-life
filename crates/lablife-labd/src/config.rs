//! Runtime configuration, path-traversal-safe resolution, file metadata probing,
//! unified audience lookup, and crash-safe atomic JSON writes for `lablife-labd`.

use crate::error::{LabdError, LabdResult};
use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::UNIX_EPOCH;

/// Per-file async mutex registry serializing concurrent read-modify-write JSON mutations.
#[derive(Default)]
pub struct FileLockMap {
    locks: StdMutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
}

impl FileLockMap {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn lock(&self, path: &Path) -> tokio::sync::OwnedMutexGuard<()> {
        let mutex = {
            let mut guard = self
                .locks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Arc::clone(
                guard
                    .entry(path.to_path_buf())
                    .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
            )
        };
        mutex.lock_owned().await
    }
}

#[derive(Debug, Clone)]
pub struct LabdConfig {
    pub data_dir: PathBuf,
    pub audience_dir: PathBuf,
    pub solo_dir: PathBuf,
    pub repo_root: PathBuf,
    pub static_dir: Option<PathBuf>,
    pub solo_cosmo_host: Option<String>,
}

/// Validates a Cosmo SSH host alias/address strictly (rejects empty strings, leading `-`,
/// whitespace, and shell/option metacharacters outside `[A-Za-z0-9._@-]`).
#[must_use]
pub fn validate_cosmo_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    let ok = trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'@' | b'-'));
    ok.then(|| trimmed.to_owned())
}

/// Non-env-overridable default data directory (`$HOME/.local/share/lablife`).
#[must_use]
pub fn home_default_data_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_owned());
    PathBuf::from(home).join(".local/share/lablife")
}

/// Pure resolver ensuring implicit `"cosmo"` SSH auto-activation ONLY triggers when running
/// against the real home data dir with no explicit `--data-dir`, `LABLIFE_DATA_DIR`, or
/// `LLLAB_DATA_DIR` override (so hermetic E2E fixtures never accidentally hit Cosmo).
#[must_use]
pub fn resolve_default_cosmo_host(
    data_dir: &Path,
    data_dir_override: Option<&Path>,
    env_data_dir: Option<&str>,
    env_cosmo_host: Option<&str>,
) -> Option<String> {
    if let Some(raw) = env_cosmo_host {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            if trimmed.eq_ignore_ascii_case("off") || trimmed.eq_ignore_ascii_case("none") {
                return None;
            }
            if let Some(valid) = validate_cosmo_host(trimmed) {
                return Some(valid);
            }
            tracing::warn!(
                host = %trimmed,
                "ignoring invalid LABLIFE_SOLO_COSMO_HOST (allowed: [A-Za-z0-9._@-], no leading '-')"
            );
            return None;
        }
    }
    let has_env_override = env_data_dir.is_some_and(|s| !s.trim().is_empty());
    if data_dir_override.is_some() || has_env_override {
        return None;
    }
    (data_dir == home_default_data_dir()).then(|| "cosmo".to_owned())
}

fn resolve_solo_cosmo_host(data_dir: &Path, data_dir_override: Option<&Path>) -> Option<String> {
    let env_data_dir = std::env::var("LABLIFE_DATA_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("LLLAB_DATA_DIR")
                .ok()
                .filter(|s| !s.trim().is_empty())
        });
    let env_cosmo_host = std::env::var("LABLIFE_SOLO_COSMO_HOST").ok();
    resolve_default_cosmo_host(
        data_dir,
        data_dir_override,
        env_data_dir.as_deref(),
        env_cosmo_host.as_deref(),
    )
}

impl LabdConfig {
    #[must_use]
    pub fn from_env(
        data_dir_override: Option<PathBuf>,
        repo_root: PathBuf,
        static_dir: Option<PathBuf>,
    ) -> Self {
        let has_override = data_dir_override.is_some();
        let data_dir = data_dir_override.unwrap_or_else(resolve_default_data_dir);
        let audience_dir = std::env::var("LLLAB_AUDIENCE_DATA_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map_or_else(|| data_dir.join("audience"), PathBuf::from);
        let solo_dir = std::env::var("LLLAB_SOLO_DATA_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map_or_else(|| data_dir.clone(), PathBuf::from);
        let solo_cosmo_host = resolve_solo_cosmo_host(&data_dir, has_override.then_some(&data_dir));
        Self {
            data_dir,
            audience_dir,
            solo_dir,
            repo_root,
            static_dir,
            solo_cosmo_host,
        }
    }

    #[must_use]
    pub fn repo_audience_dir(&self) -> PathBuf {
        self.repo_root.join("data/audience")
    }

    #[must_use]
    pub fn sweep_config_path(&self) -> PathBuf {
        self.data_dir.join("sweep-config.json")
    }

    #[must_use]
    pub fn solo_sweep_config_path(&self) -> PathBuf {
        self.data_dir.join("solo-sweep-config.json")
    }

    #[must_use]
    pub fn priority_requests_path(&self) -> PathBuf {
        self.data_dir.join("priority-requests.json")
    }

    #[must_use]
    pub fn role_browser_state_path(&self) -> PathBuf {
        self.data_dir
            .join("audience/user-role-selections-live.json")
    }

    #[must_use]
    pub fn role_browser_state_backup_path(&self) -> PathBuf {
        self.data_dir
            .join("audience/user-role-selections-live.bak.json")
    }

    #[must_use]
    pub fn ratings_store_path(&self) -> PathBuf {
        self.audience_dir.join("human-role-ratings.json")
    }

    #[must_use]
    pub fn ratings_backup_path(&self) -> PathBuf {
        self.audience_dir.join("human-role-ratings.bak.json")
    }

    /// Returns prioritized candidate paths for an audience JSON artifact across
    /// `data_dir/audience`, `data_dir`, `audience_dir`, and `repo_root/data/audience`,
    /// paired with its source tag (`"drop"` or `"sims-worktree"`).
    #[must_use]
    pub fn audience_candidate_paths(&self, filename: &str) -> Vec<(&'static str, PathBuf)> {
        let mut out = Vec::with_capacity(4);
        if let Some(p) = safe_resolve(&self.data_dir, &format!("audience/{filename}")) {
            out.push(("drop", p));
        }
        if let Some(p) = safe_resolve(&self.data_dir, filename) {
            out.push(("drop", p));
        }
        if let Some(p) = safe_resolve(&self.audience_dir, filename) {
            out.push(("sims-worktree", p));
        }
        if let Some(p) = safe_resolve(&self.repo_audience_dir(), filename) {
            out.push(("drop", p));
        }
        out
    }

    /// Loads the highest-priority existing audience JSON file, returning `(value, source, mtime_iso)`.
    #[must_use]
    pub fn load_audience_json(&self, filename: &str) -> Option<(Value, &'static str, String)> {
        for (source, path) in self.audience_candidate_paths(filename) {
            if let Some((val, _, iso)) = read_json_with_stat(&path) {
                return Some((val, source, iso));
            }
        }
        None
    }
}

#[must_use]
pub fn resolve_default_data_dir() -> PathBuf {
    lablife_store::io::resolve_default_data_dir()
}

/// Rejects null bytes, absolute paths, and `..` traversal components.
#[must_use]
pub fn safe_resolve(root: &Path, relative: &str) -> Option<PathBuf> {
    if relative.is_empty() || relative.contains('\0') {
        return None;
    }
    let rel_path = Path::new(relative);
    if rel_path.is_absolute() {
        return None;
    }
    let mut out = root.to_path_buf();
    let mut depth = 0usize;
    for comp in rel_path.components() {
        match comp {
            Component::Normal(part) => {
                out.push(part);
                depth += 1;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (depth > 0).then_some(out)
}

#[derive(Debug, Clone)]
pub struct FileStatEntry {
    pub name: String,
    pub size: u64,
    pub mtime_ms: u64,
    pub mtime_iso: String,
}

#[must_use]
pub fn mtime_to_ms_iso(meta: &std::fs::Metadata) -> (u64, String) {
    let dur = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .unwrap_or_default();
    let ms = dur.as_millis() as u64;
    let iso = Timestamp::from_millisecond(ms as i64)
        .map_or_else(|_| Timestamp::now().to_string(), |t| t.to_string());
    (ms, iso)
}

#[must_use]
pub fn list_json_files(dir: &Path) -> Vec<FileStatEntry> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if !Path::new(&name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let (mtime_ms, mtime_iso) = mtime_to_ms_iso(&meta);
        entries.push(FileStatEntry {
            name,
            size: meta.len(),
            mtime_ms,
            mtime_iso,
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    entries
}

#[must_use]
pub fn stat_sqlite_with_wal(db_path: &Path) -> Option<(u64, u64, String)> {
    let main_meta = std::fs::metadata(db_path).ok()?;
    if !main_meta.is_file() {
        return None;
    }
    let mut size = main_meta.len();
    let (mut mtime_ms, mut mtime_iso) = mtime_to_ms_iso(&main_meta);
    let wal_path = PathBuf::from(format!("{}-wal", db_path.display()));
    if let Ok(wal_meta) = std::fs::metadata(&wal_path) {
        size += wal_meta.len();
        let (w_ms, w_iso) = mtime_to_ms_iso(&wal_meta);
        if w_ms > mtime_ms {
            mtime_ms = w_ms;
            mtime_iso = w_iso;
        }
    }
    Some((size, mtime_ms, mtime_iso))
}

#[must_use]
pub fn read_json_with_stat(path: &Path) -> Option<(Value, u64, String)> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&text).ok()?;
    let (_, mtime_iso) = mtime_to_ms_iso(&meta);
    Some((val, meta.len(), mtime_iso))
}

/// Strictly reads and deserializes an existing JSON store for write paths.
/// Returns `Ok(None)` ONLY when the file does not exist (`ErrorKind::NotFound`).
/// Returns `Err` on any other I/O error or corrupt JSON so write handlers refuse destructive
/// updates and preserve both the live file and any `.bak.json` sibling untouched.
pub fn read_optional_json_strict<T: serde::de::DeserializeOwned>(
    path: &Path,
) -> LabdResult<Option<T>> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(LabdError::Io {
                path: path.display().to_string(),
                source,
            });
        }
    };
    let parsed = serde_json::from_slice::<T>(&bytes).map_err(|e| {
        LabdError::Conflict(format!(
            "refusing to overwrite corrupt JSON store at {}: {e}",
            path.display()
        ))
    })?;
    Ok(Some(parsed))
}

pub fn write_json_atomic<T: Serialize>(target: &Path, value: &T) -> LabdResult<()> {
    lablife_store::io::write_json_atomic(target, value, true)?;
    Ok(())
}

/// Copies an existing `target` file to `backup` (best-effort) before atomically writing `value`.
pub fn write_json_atomic_with_backup<T: Serialize>(
    target: &Path,
    backup: &Path,
    value: &T,
) -> LabdResult<()> {
    if target.exists() {
        let _ = std::fs::copy(target, backup);
    }
    write_json_atomic(target, value)
}

#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", (bytes as f64) / 1024.0)
    } else {
        format!("{:.2} MB", (bytes as f64) / (1024.0 * 1024.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_cosmo_host_disabled_whenever_data_dir_or_env_is_overridden() {
        let home_dir = home_default_data_dir();
        let fixture = Path::new("/tmp/e2e-fixture");

        // Real home dir with zero overrides -> implicit "cosmo".
        assert_eq!(
            resolve_default_cosmo_host(&home_dir, None, None, None).as_deref(),
            Some("cosmo")
        );
        // Hermetic E2E matching LABLIFE_DATA_DIR == --data-dir -> disabled!
        assert_eq!(
            resolve_default_cosmo_host(fixture, Some(fixture), Some("/tmp/e2e-fixture"), None),
            None
        );
        // Even if env override equals home path, explicit override disables implicit default.
        let home_str = home_dir.to_string_lossy();
        assert_eq!(
            resolve_default_cosmo_host(&home_dir, None, Some(home_str.as_ref()), None),
            None
        );
        assert_eq!(
            resolve_default_cosmo_host(&home_dir, Some(&home_dir), None, None),
            None
        );
        // Explicit LABLIFE_SOLO_COSMO_HOST overrides cleanly.
        assert_eq!(
            resolve_default_cosmo_host(fixture, Some(fixture), None, Some("cosmo-alt")).as_deref(),
            Some("cosmo-alt")
        );
        assert_eq!(
            resolve_default_cosmo_host(&home_dir, None, None, Some("off")),
            None
        );
    }

    #[test]
    fn list_json_files_skips_dotfiles() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        std::fs::write(tmp.path().join(".solo-auto-sync-state.json"), "{}")?;
        std::fs::write(tmp.path().join("loops.json"), "{}")?;
        let names: Vec<String> = list_json_files(tmp.path())
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, vec!["loops.json"]);
        Ok(())
    }
}
