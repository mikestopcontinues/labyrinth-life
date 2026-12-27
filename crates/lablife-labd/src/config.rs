//! Runtime configuration, path-traversal-safe resolution, file metadata probing,
//! and crash-safe atomic JSON writes for `lablife-labd`.

use crate::error::{LabdError, LabdResult};
use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::UNIX_EPOCH;

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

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
}

impl LabdConfig {
    #[must_use]
    pub fn from_env(
        data_dir_override: Option<PathBuf>,
        repo_root: PathBuf,
        static_dir: Option<PathBuf>,
    ) -> Self {
        let data_dir = data_dir_override.unwrap_or_else(resolve_default_data_dir);
        let audience_dir = std::env::var("LLLAB_AUDIENCE_DATA_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map_or_else(|| data_dir.join("audience"), PathBuf::from);
        let solo_dir = std::env::var("LLLAB_SOLO_DATA_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map_or_else(|| data_dir.clone(), PathBuf::from);
        Self {
            data_dir,
            audience_dir,
            solo_dir,
            repo_root,
            static_dir,
        }
    }

    #[must_use]
    pub fn repo_audience_dir(&self) -> PathBuf {
        self.repo_root.join("data/audience")
    }

    #[must_use]
    pub fn ratings_store_path(&self) -> PathBuf {
        self.audience_dir.join("human-role-ratings.json")
    }

    #[must_use]
    pub fn ratings_backup_path(&self) -> PathBuf {
        self.audience_dir.join("human-role-ratings.bak.json")
    }
}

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

pub fn write_json_atomic<T: Serialize>(target: &Path, value: &T) -> LabdResult<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    if !parent.as_os_str().is_empty() {
        std::fs::create_dir_all(parent).map_err(|source| LabdError::Io {
            path: parent.display().to_string(),
            source,
        })?;
    }
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("payload.json");
    let tmp = parent.join(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));
    let mut body = serde_json::to_string_pretty(value)?;
    body.push('\n');
    if let Err(source) = std::fs::write(&tmp, body) {
        let _ = std::fs::remove_file(&tmp);
        return Err(LabdError::Io {
            path: tmp.display().to_string(),
            source,
        });
    }
    if let Err(source) = std::fs::rename(&tmp, target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(LabdError::Io {
            path: target.display().to_string(),
            source,
        });
    }
    Ok(())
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
