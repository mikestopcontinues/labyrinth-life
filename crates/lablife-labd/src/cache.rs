//! Stat-validated caching, read-only SQLite `PoolCache`, schema capability caching, and
//! `spawn_blocking` multi-MB JSON parsing for `lablife-labd`.

use crate::config::{LabdConfig, mtime_to_ms_iso};
use crate::error::{LabdError, LabdResult};
use crate::icon_api::CachedIconIndex;
use crate::solo::{SoloDatasetDbSnap, WaveArchRaw};
use crate::solo_overlay::SoloAudienceOverlay;
use axum::body::Bytes;
use lablife_audience::{BggCqrModelV3, parse_and_validate_cqr_model_v3};
use lablife_lab::OnDemandSurrogateEngine;
use serde_json::Value;
use sqlx::{Row, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard};

fn lock_unpoison<T>(m: &StdMutex<T>) -> MutexGuard<'_, T> {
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

/// Compact bitmask of SQLite schema capabilities probed once per `(path, inode)`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SqliteSchemaCaps(u8);

impl SqliteSchemaCaps {
    const TARGET_CURVES: u8 = 1 << 0;
    const P95: u8 = 1 << 1;
    const BGG_DELTA: u8 = 1 << 2;
    const PURE_ROTARY: u8 = 1 << 3;
    const STALL_ROTARY: u8 = 1 << 4;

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
}

/// Read-only `SqlitePool` paired with its inode identity and probed schema capabilities.
#[derive(Clone)]
pub struct CachedSqlitePool {
    pub inode: InodeId,
    pub pool: SqlitePool,
    pub caps: SqliteSchemaCaps,
}

async fn probe_schema_caps(pool: &SqlitePool) -> SqliteSchemaCaps {
    let mut bits = 0u8;
    let tables: HashSet<String> = sqlx::query(
        "SELECT name FROM sqlite_master WHERE type = 'table' \
         AND name IN ('target_curves', 'solo_evaluations')",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default()
    .into_iter()
    .filter_map(|r| r.try_get::<String, _>("name").ok())
    .collect();

    if tables.contains("target_curves") {
        bits |= SqliteSchemaCaps::TARGET_CURVES;
        if let Ok(cols) = sqlx::query("PRAGMA table_info(target_curves)")
            .fetch_all(pool)
            .await
        {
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
    }

    if tables.contains("solo_evaluations")
        && let Ok(cols) = sqlx::query("PRAGMA table_info(solo_evaluations)")
            .fetch_all(pool)
            .await
    {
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

    SqliteSchemaCaps(bits)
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
        let Some((stamp, _)) = stat_file(db_path) else {
            return Err(LabdError::Io {
                path: db_path.display().to_string(),
                source: std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "SQLite database file not found",
                ),
            });
        };

        let stale_pool = {
            let mut guard = lock_unpoison(&self.pools);
            if let Some(existing) = guard.get(db_path) {
                if existing.inode == stamp.inode {
                    return Ok(existing.clone());
                }
                guard.remove(db_path).map(|old| old.pool)
            } else {
                None
            }
        };
        if let Some(old) = stale_pool {
            tokio::spawn(async move { old.close().await });
        }

        let pool = lablife_lab::open_sqlite_read_only(db_path, max_conns)
            .await
            .map_err(LabdError::Internal)?;
        let caps = probe_schema_caps(&pool).await;
        let fresh = CachedSqlitePool {
            inode: stamp.inode,
            pool,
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
        Ok(chosen)
    }
}

struct StatCacheHit<T> {
    path: PathBuf,
    stamp: FileStamp,
    source: &'static str,
    mtime_iso: String,
    value: Arc<T>,
}

struct StatCacheEntry<T> {
    skipped: Vec<(PathBuf, FileStamp)>,
    hit: Option<StatCacheHit<T>>,
}

/// Stat-validated in-memory cache of parsed `Arc<T>` payloads keyed by logical key +
/// `(resolved_path, dev, ino, len, mtime_ns)`, including negative-caching of unchanged corrupt
/// files (`hit: None`) so repeated reads return `None` in `O(1)` until a file stamp changes or
/// a new candidate appears.
pub struct StatFileCache<T> {
    entries: StdMutex<HashMap<String, StatCacheEntry<T>>>,
}

impl<T> Default for StatFileCache<T> {
    fn default() -> Self {
        Self {
            entries: StdMutex::new(HashMap::new()),
        }
    }
}

impl<T: Send + Sync + 'static> StatFileCache<T> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads or returns a cached payload for one file path, parsing cold misses on `spawn_blocking`
    /// and negative-caching unchanged corrupt files until their stat stamp changes.
    pub async fn get_or_load_path<F>(&self, path: &Path, parser: F) -> Option<(Arc<T>, String)>
    where
        F: FnOnce(&Path) -> Option<T> + Send + 'static,
    {
        let key = path.to_string_lossy().into_owned();
        let Some((stamp, mtime_iso)) = stat_file(path) else {
            lock_unpoison(&self.entries).remove(&key);
            return None;
        };
        if let Some(entry) = lock_unpoison(&self.entries).get(&key) {
            match &entry.hit {
                Some(hit) => {
                    if hit.path == path && hit.stamp == stamp {
                        return Some((Arc::clone(&hit.value), hit.mtime_iso.clone()));
                    }
                }
                None => {
                    if entry.skipped.len() == 1
                        && entry.skipped[0].0 == path
                        && entry.skipped[0].1 == stamp
                    {
                        return None;
                    }
                }
            }
        }
        let owned = path.to_path_buf();
        let parsed = tokio::task::spawn_blocking(move || parser(&owned))
            .await
            .ok()?;
        let Some(parsed) = parsed else {
            lock_unpoison(&self.entries).insert(
                key,
                StatCacheEntry {
                    skipped: vec![(path.to_path_buf(), stamp)],
                    hit: None,
                },
            );
            return None;
        };
        let arc = Arc::new(parsed);
        lock_unpoison(&self.entries).insert(
            key,
            StatCacheEntry {
                skipped: Vec::new(),
                hit: Some(StatCacheHit {
                    path: path.to_path_buf(),
                    stamp,
                    source: "file",
                    mtime_iso: mtime_iso.clone(),
                    value: Arc::clone(&arc),
                }),
            },
        );
        Some((arc, mtime_iso))
    }

    /// Resolves candidate paths in priority order (detecting newly appearing higher-priority
    /// files, falling through on corrupt/unparseable candidates, and negative-caching unchanged
    /// all-corrupt candidate sets), serving cached `Arc<T>` on exact `(skipped, path, stamp)`
    /// match and using `spawn_blocking` on cold misses.
    pub async fn get_or_load_candidates<F>(
        &self,
        logical_key: &str,
        candidates: &[(&'static str, PathBuf)],
        mut parser: F,
    ) -> Option<(Arc<T>, &'static str, String)>
    where
        F: FnMut(&Path) -> Option<T> + Send + 'static,
    {
        let mut seen_paths = HashSet::with_capacity(candidates.len());
        let mut existing: Vec<(&'static str, PathBuf, FileStamp, String)> = Vec::new();
        for (source, path) in candidates {
            if seen_paths.insert(path.clone())
                && let Some((stamp, iso)) = stat_file(path)
            {
                existing.push((*source, path.clone(), stamp, iso));
            }
        }
        if existing.is_empty() {
            lock_unpoison(&self.entries).remove(logical_key);
            return None;
        }

        if let Some(entry) = lock_unpoison(&self.entries).get(logical_key) {
            match &entry.hit {
                Some(hit) => {
                    let idx = entry.skipped.len();
                    if existing.len() > idx
                        && existing[..idx]
                            .iter()
                            .zip(&entry.skipped)
                            .all(|((_, p, st, _), (sp, sst))| p == sp && st == sst)
                        && existing[idx].1 == hit.path
                        && existing[idx].2 == hit.stamp
                    {
                        return Some((Arc::clone(&hit.value), hit.source, hit.mtime_iso.clone()));
                    }
                }
                None => {
                    if existing.len() == entry.skipped.len()
                        && existing
                            .iter()
                            .zip(&entry.skipped)
                            .all(|((_, p, st, _), (sp, sst))| p == sp && st == sst)
                    {
                        return None;
                    }
                }
            }
        }

        let key_owned = logical_key.to_owned();
        let (skipped, maybe_hit) = tokio::task::spawn_blocking(move || {
            let mut skipped = Vec::new();
            for (source, path, stamp, mtime_iso) in existing {
                if let Some(parsed) = parser(&path) {
                    return (skipped, Some((source, path, stamp, mtime_iso, parsed)));
                }
                tracing::warn!(
                    logical_key = %key_owned,
                    path = %path.display(),
                    "candidate JSON file is corrupt or unparseable; falling back to next candidate"
                );
                skipped.push((path, stamp));
            }
            (skipped, None)
        })
        .await
        .ok()?;

        let Some((source, resolved_path, stamp, mtime_iso, parsed)) = maybe_hit else {
            lock_unpoison(&self.entries).insert(
                logical_key.to_owned(),
                StatCacheEntry { skipped, hit: None },
            );
            return None;
        };

        let arc = Arc::new(parsed);
        lock_unpoison(&self.entries).insert(
            logical_key.to_owned(),
            StatCacheEntry {
                skipped,
                hit: Some(StatCacheHit {
                    path: resolved_path,
                    stamp,
                    source,
                    mtime_iso: mtime_iso.clone(),
                    value: Arc::clone(&arc),
                }),
            },
        );
        Some((arc, source, mtime_iso))
    }
}

/// Cached `/api/rules` snapshot: pre-serialized `Bytes` for zero-copy `/api/rules` hits plus
/// pre-sliced 240-record `overview_ruleset` for `/api/overview`.
pub struct RulesSnapshot {
    pub raw_json: Bytes,
    pub overview_ruleset: Value,
}

impl RulesSnapshot {
    pub(crate) fn empty() -> LabdResult<Arc<Self>> {
        let payload = serde_json::json!({
            "ready": false, "epoch": "mp", "availableEpochs": [], "bayesianRun": null,
            "model": null, "sourceFile": null, "records": [], "topPeakKey": null,
            "initialDetails": {}, "activeSweepConfig": null, "generatedAt": null,
            "snapshotVersion": null,
        });
        let overview_ruleset = serde_json::json!({
            "ready": false, "epoch": "mp", "model": null, "generatedAt": null,
            "snapshotVersion": null, "bayesianRun": null, "defaultKey": null,
            "candidates": [], "initialDetails": {},
        });
        Ok(Arc::new(Self {
            raw_json: Bytes::from(serde_json::to_vec(&payload)?),
            overview_ruleset,
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurrogateCacheKey {
    pub db_path: PathBuf,
    pub wal_stamp: SqliteWalStamp,
    pub publish_seq: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesSnapshotKey {
    pub db_path: PathBuf,
    pub wal_stamp: SqliteWalStamp,
    pub publish_seq: String,
    pub cqr_model_fp: Option<String>,
    pub cqr_model_stamp: Option<(PathBuf, FileStamp)>,
}

type RoleStudioCacheEntry = (Vec<Option<(PathBuf, FileStamp)>>, Bytes);
type SoloWaveMap = HashMap<String, WaveArchRaw>;
type SoloWaveCacheMap = HashMap<PathBuf, (SqliteWalStamp, Arc<SoloWaveMap>)>;
type SoloDatasetCacheMap = HashMap<PathBuf, (SqliteWalStamp, Arc<SoloDatasetDbSnap>)>;

/// Central stat- and `publishSeq`-validated cache attached to `LabdState`.
#[derive(Default)]
pub struct LabdCache {
    pub pools: PoolCache,
    pub json_files: StatFileCache<Value>,
    pub cqr_model: StatFileCache<BggCqrModelV3>,
    pub icon_index: StatFileCache<CachedIconIndex>,
    pub writers_room: StatFileCache<Value>,
    pub solo_overlay: StatFileCache<SoloAudienceOverlay>,
    surrogate: StdMutex<Option<(SurrogateCacheKey, Arc<OnDemandSurrogateEngine>)>>,
    rules_snapshot: StdMutex<Option<(RulesSnapshotKey, Arc<RulesSnapshot>)>>,
    role_studio_bytes: StdMutex<Option<RoleStudioCacheEntry>>,
    solo_waves: StdMutex<SoloWaveCacheMap>,
    solo_datasets: StdMutex<SoloDatasetCacheMap>,
}

impl LabdCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads and caches the highest-priority `bgg-cqr-runtime-model.json`, invalidated live
    /// whenever the file's stat identity `(dev, ino, len, mtime)` or candidate priority changes.
    pub async fn load_cqr_model_cached(&self, cfg: &LabdConfig) -> Option<Arc<BggCqrModelV3>> {
        let candidates = cfg.audience_candidate_paths("bgg-cqr-runtime-model.json");
        self.cqr_model
            .get_or_load_candidates("bgg-cqr-runtime-model.json", &candidates, |path| {
                let raw = std::fs::read_to_string(path).ok()?;
                parse_and_validate_cqr_model_v3(&raw).ok()
            })
            .await
            .map(|(model, _, _)| model)
    }

    #[must_use]
    pub fn get_surrogate(&self, key: &SurrogateCacheKey) -> Option<Arc<OnDemandSurrogateEngine>> {
        lock_unpoison(&self.surrogate)
            .as_ref()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| Arc::clone(v))
    }

    pub fn set_surrogate(&self, key: SurrogateCacheKey, engine: Arc<OnDemandSurrogateEngine>) {
        *lock_unpoison(&self.surrogate) = Some((key, engine));
    }

    #[must_use]
    pub fn get_rules_snapshot(&self, key: &RulesSnapshotKey) -> Option<Arc<RulesSnapshot>> {
        lock_unpoison(&self.rules_snapshot)
            .as_ref()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| Arc::clone(v))
    }

    pub fn set_rules_snapshot(&self, key: RulesSnapshotKey, snap: Arc<RulesSnapshot>) {
        *lock_unpoison(&self.rules_snapshot) = Some((key, snap));
    }

    #[must_use]
    pub fn get_role_studio_bytes(&self, stamps: &[Option<(PathBuf, FileStamp)>]) -> Option<Bytes> {
        lock_unpoison(&self.role_studio_bytes)
            .as_ref()
            .filter(|(k, _)| k.as_slice() == stamps)
            .map(|(_, bytes)| bytes.clone())
    }

    pub fn set_role_studio_bytes(&self, stamps: Vec<Option<(PathBuf, FileStamp)>>, bytes: Bytes) {
        *lock_unpoison(&self.role_studio_bytes) = Some((stamps, bytes));
    }

    #[must_use]
    pub fn get_solo_wave(&self, db_path: &Path, stamp: SqliteWalStamp) -> Option<Arc<SoloWaveMap>> {
        lock_unpoison(&self.solo_waves)
            .get(db_path)
            .filter(|(s, _)| *s == stamp)
            .map(|(_, v)| Arc::clone(v))
    }

    pub fn set_solo_wave(&self, db_path: PathBuf, stamp: SqliteWalStamp, val: Arc<SoloWaveMap>) {
        lock_unpoison(&self.solo_waves).insert(db_path, (stamp, val));
    }

    #[must_use]
    pub fn get_solo_dataset(
        &self,
        db_path: &Path,
        stamp: SqliteWalStamp,
    ) -> Option<Arc<SoloDatasetDbSnap>> {
        lock_unpoison(&self.solo_datasets)
            .get(db_path)
            .filter(|(s, _)| *s == stamp)
            .map(|(_, v)| Arc::clone(v))
    }

    pub fn set_solo_dataset(
        &self,
        db_path: PathBuf,
        stamp: SqliteWalStamp,
        val: Arc<SoloDatasetDbSnap>,
    ) {
        lock_unpoison(&self.solo_datasets).insert(db_path, (stamp, val));
    }
}

/// Reads and parses a JSON file synchronously (intended for `spawn_blocking` cold loads).
#[must_use]
pub fn read_json_value_blocking(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}
