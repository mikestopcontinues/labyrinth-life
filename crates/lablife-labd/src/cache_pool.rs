//! Unix inode-tracked read-only SQLite `PoolCache`, `SqliteWalStamp`, and `FileStamp` helpers.

use crate::config::mtime_to_ms_iso;
use crate::error::{LabdError, LabdResult};
use sqlx::{Row, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Mutex as StdMutex, MutexGuard};

pub(crate) fn lock_unpoison<T>(m: &StdMutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Unix `(dev, ino)` identity detecting atomic file replacement even within one timestamp tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InodeId {
    pub dev: u64,
    pub ino: u64,
}

/// Complete regular-file stat identity (`(dev, ino, len, mtime_sec, mtime_nsec)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileStamp {
    pub inode: InodeId,
    pub len: u64,
    pub mtime_sec: i64,
    pub mtime_nsec: i64,
}

/// Combined main-DB + optional `-wal` stat identity for SQLite WAL databases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SqliteWalStamp {
    pub main: FileStamp,
    pub wal: Option<FileStamp>,
}

#[cfg(unix)]
fn metadata_to_stamp(meta: &std::fs::Metadata) -> FileStamp {
    use std::os::unix::fs::MetadataExt;
    FileStamp {
        inode: InodeId {
            dev: meta.dev(),
            ino: meta.ino(),
        },
        len: meta.len(),
        mtime_sec: meta.mtime(),
        mtime_nsec: meta.mtime_nsec(),
    }
}

#[cfg(not(unix))]
fn metadata_to_stamp(meta: &std::fs::Metadata) -> FileStamp {
    let dur = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .unwrap_or_default();
    FileStamp {
        inode: InodeId { dev: 0, ino: 0 },
        len: meta.len(),
        mtime_sec: dur.as_secs() as i64,
        mtime_nsec: i64::from(dur.subsec_nanos()),
    }
}

/// Probes a regular file's `FileStamp` and ISO mtime without reading its contents.
#[must_use]
pub fn stat_file(path: &Path) -> Option<(FileStamp, String)> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let stamp = metadata_to_stamp(&meta);
    let (_, iso) = mtime_to_ms_iso(&meta);
    Some((stamp, iso))
}

/// Probes a SQLite WAL database's `(main, wal)` `SqliteWalStamp` and latest ISO mtime.
#[must_use]
pub fn stat_sqlite_wal(db_path: &Path) -> Option<(SqliteWalStamp, String)> {
    let main_meta = std::fs::metadata(db_path).ok()?;
    if !main_meta.is_file() {
        return None;
    }
    let main = metadata_to_stamp(&main_meta);
    let (mut mtime_ms, mut mtime_iso) = mtime_to_ms_iso(&main_meta);
    let wal_path = PathBuf::from(format!("{}-wal", db_path.display()));
    let wal = if let Ok(wal_meta) = std::fs::metadata(&wal_path)
        && wal_meta.is_file()
    {
        let (w_ms, w_iso) = mtime_to_ms_iso(&wal_meta);
        if w_ms > mtime_ms {
            mtime_ms = w_ms;
            mtime_iso = w_iso;
        }
        Some(metadata_to_stamp(&wal_meta))
    } else {
        None
    };
    let _ = mtime_ms;
    Some((SqliteWalStamp { main, wal }, mtime_iso))
}

/// Resolves the highest-priority existing regular file in a candidate list.
#[must_use]
pub fn resolve_candidate(
    candidates: &[(&'static str, PathBuf)],
) -> Option<(&'static str, PathBuf, FileStamp, String)> {
    for (source, path) in candidates {
        if let Some((stamp, iso)) = stat_file(path) {
            return Some((*source, path.clone(), stamp, iso));
        }
    }
    None
}

/// Compact bitmask of SQLite schema capabilities probed per `(path, inode, schema_version)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SqliteSchemaCaps(u8);

impl SqliteSchemaCaps {
    const TARGET_CURVES: u8 = 1 << 0;
    const P95: u8 = 1 << 1;
    const BGG_DELTA: u8 = 1 << 2;
    const PURE_ROTARY: u8 = 1 << 3;
    const STALL_ROTARY: u8 = 1 << 4;
    const SOLO_ABLATIONS: u8 = 1 << 5;

    #[must_use]
    pub const fn has_target_curves(self) -> bool {
        self.0 & Self::TARGET_CURVES != 0
    }
    #[must_use]
    pub const fn has_p95(self) -> bool {
        self.0 & Self::P95 != 0
    }
    #[must_use]
    pub const fn has_bgg_delta(self) -> bool {
        self.0 & Self::BGG_DELTA != 0
    }
    #[must_use]
    pub const fn has_pure_rotary_rate(self) -> bool {
        self.0 & Self::PURE_ROTARY != 0
    }
    #[must_use]
    pub const fn has_stall_rotary_rate(self) -> bool {
        self.0 & Self::STALL_ROTARY != 0
    }
    #[must_use]
    pub const fn has_solo_ablations(self) -> bool {
        self.0 & Self::SOLO_ABLATIONS != 0
    }
}

/// Read-only `SqlitePool` paired with its inode identity, SQLite `PRAGMA schema_version`,
/// and probed schema capabilities.
#[derive(Clone)]
pub struct CachedSqlitePool {
    pub inode: InodeId,
    pub pool: SqlitePool,
    pub schema_version: i64,
    pub caps: SqliteSchemaCaps,
}

async fn probe_schema_state(pool: &SqlitePool) -> LabdResult<(i64, SqliteSchemaCaps)> {
    let mut tx = pool.begin().await?;
    let schema_version: i64 = sqlx::query_scalar("PRAGMA schema_version")
        .fetch_one(&mut *tx)
        .await?;

    let mut bits = 0u8;
    let table_rows = sqlx::query(
        "SELECT name FROM sqlite_master WHERE type = 'table' \
         AND name IN ('target_curves', 'solo_evaluations', 'solo_ablations')",
    )
    .fetch_all(&mut *tx)
    .await?;
    let tables: HashSet<String> = table_rows
        .into_iter()
        .filter_map(|r| r.try_get::<String, _>("name").ok())
        .collect();

    if tables.contains("target_curves") {
        bits |= SqliteSchemaCaps::TARGET_CURVES;
        let cols = sqlx::query("PRAGMA table_info(target_curves)")
            .fetch_all(&mut *tx)
            .await?;
        for r in cols {
            if let Ok(name) = r.try_get::<String, _>("name") {
                if name == "p95" {
                    bits |= SqliteSchemaCaps::P95;
                } else if name == "bgg_delta" {
                    bits |= SqliteSchemaCaps::BGG_DELTA;
                }
            }
        }
    }

    if tables.contains("solo_evaluations") {
        let cols = sqlx::query("PRAGMA table_info(solo_evaluations)")
            .fetch_all(&mut *tx)
            .await?;
        for r in cols {
            if let Ok(name) = r.try_get::<String, _>("name") {
                if name == "pure_rotary_rate" {
                    bits |= SqliteSchemaCaps::PURE_ROTARY;
                } else if name == "stall_rotary_rate" {
                    bits |= SqliteSchemaCaps::STALL_ROTARY;
                }
            }
        }
    }

    if tables.contains("solo_ablations") {
        bits |= SqliteSchemaCaps::SOLO_ABLATIONS;
    }

    tx.commit().await?;
    Ok((schema_version, SqliteSchemaCaps(bits)))
}

/// Caches read-only `SqlitePool` instances by `PathBuf` + Unix `(dev, ino)` with automatic
/// eviction on atomic DB swap while SQLite WAL serves live writes on the same inode.
#[derive(Default)]
pub struct PoolCache {
    pools: StdMutex<HashMap<PathBuf, CachedSqlitePool>>,
}

impl PoolCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn get_or_open(
        &self,
        db_path: &Path,
        max_conns: u32,
    ) -> LabdResult<CachedSqlitePool> {
        for attempt in 0..3 {
            let Some((stamp, _)) = stat_file(db_path) else {
                return Err(LabdError::Io {
                    path: db_path.display().to_string(),
                    source: std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "SQLite database file not found",
                    ),
                });
            };

            let (existing_hit, stale_pool) = {
                let mut guard = lock_unpoison(&self.pools);
                if let Some(existing) = guard.get(db_path) {
                    if existing.inode == stamp.inode {
                        (Some(existing.clone()), None)
                    } else {
                        (None, guard.remove(db_path).map(|old| old.pool))
                    }
                } else {
                    (None, None)
                }
            };
            if let Some(mut existing) = existing_hit {
                let live_schema_version: i64 = sqlx::query_scalar("PRAGMA schema_version")
                    .fetch_one(&existing.pool)
                    .await?;
                if live_schema_version != existing.schema_version {
                    let (fresh_ver, fresh_caps) = probe_schema_state(&existing.pool).await?;
                    existing.schema_version = fresh_ver;
                    existing.caps = fresh_caps;
                    let mut guard = lock_unpoison(&self.pools);
                    if let Some(slot) = guard.get_mut(db_path)
                        && slot.inode == existing.inode
                    {
                        slot.schema_version = fresh_ver;
                        slot.caps = fresh_caps;
                    }
                }
                return Ok(existing);
            }
            if let Some(old) = stale_pool {
                tokio::spawn(async move { old.close().await });
            }

            let pool = lablife_lab::open_sqlite_read_only(db_path, max_conns)
                .await
                .map_err(LabdError::Internal)?;
            let (schema_version, caps) = probe_schema_state(&pool).await?;
            let post_inode = stat_file(db_path).map(|(s, _)| s.inode);
            if post_inode != Some(stamp.inode) {
                tokio::spawn(async move { pool.close().await });
                if attempt == 2 {
                    return Err(LabdError::Internal(anyhow::anyhow!(
                        "SQLite file '{}' changed inode repeatedly while opening",
                        db_path.display()
                    )));
                }
                continue;
            }
            let fresh = CachedSqlitePool {
                inode: stamp.inode,
                pool,
                schema_version,
                caps,
            };

            let (chosen, dup) = {
                let mut guard = lock_unpoison(&self.pools);
                if let Some(existing) = guard.get(db_path)
                    && existing.inode == stamp.inode
                {
                    (existing.clone(), Some(fresh.pool))
                } else {
                    let prev = guard.insert(db_path.to_path_buf(), fresh.clone());
                    (fresh, prev.map(|p| p.pool))
                }
            };
            if let Some(dup_pool) = dup {
                tokio::spawn(async move { dup_pool.close().await });
            }
            return Ok(chosen);
        }
        Err(LabdError::Internal(anyhow::anyhow!(
            "SQLite file '{}' could not be opened consistently",
            db_path.display()
        )))
    }

    /// Opens or reuses a cached read-only pool, runs `probe` against that pool, and verifies the
    /// on-disk `SqliteWalStamp` belongs to the exact same inode (`wal_stamp.main.inode ==
    /// cached.inode`). If `db_path` was atomically replaced (`rename()`) mid-probe, evicts the
    /// stale inode pool and retries (up to 3 attempts) so cache entries never pair rows from an
    /// unlinked old inode with a replacement file's stamp.
    pub async fn open_consistent<T, F, Fut>(
        &self,
        db_path: &Path,
        max_conns: u32,
        mut probe: F,
    ) -> LabdResult<Option<(CachedSqlitePool, SqliteWalStamp, String, T)>>
    where
        F: FnMut(CachedSqlitePool) -> Fut,
        Fut: Future<Output = LabdResult<T>>,
    {
        for attempt in 0..3 {
            let cached = match self.get_or_open(db_path, max_conns).await {
                Ok(c) => c,
                Err(LabdError::Io { source, .. })
                    if source.kind() == std::io::ErrorKind::NotFound =>
                {
                    return Ok(None);
                }
                Err(e) => return Err(e),
            };
            let value = probe(cached.clone()).await?;
            let Some((wal_stamp, mtime_iso)) = stat_sqlite_wal(db_path) else {
                return Ok(None);
            };
            if wal_stamp.main.inode == cached.inode {
                return Ok(Some((cached, wal_stamp, mtime_iso, value)));
            }
            if attempt == 2 {
                return Err(LabdError::Internal(anyhow::anyhow!(
                    "SQLite file '{}' changed inode repeatedly during read",
                    db_path.display()
                )));
            }
        }
        Ok(None)
    }
}
