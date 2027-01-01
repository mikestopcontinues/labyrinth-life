//! Stat-validated caching, read-only SQLite `PoolCache`, schema capability caching, and
//! `spawn_blocking` multi-MB JSON parsing for `lablife-labd`.

mod pool;

use crate::api::icon::CachedIconIndex;
use crate::config::LabdConfig;
use crate::error::LabdResult;
use crate::option_perf::OptionFamilyPerfWire;
use crate::solo::overlay::SoloAudienceOverlay;
use crate::solo::tuner::{SoloSurrogateCacheKey, SoloSurrogateSession};
use crate::solo::{SoloDatasetDbSnap, WaveArchRaw};
use axum::body::Bytes;
use lablife_audience::{BggCqrModelV3, parse_and_validate_cqr_model_v3};
use lablife_jury::HumanRoleRatingsStore;
use lablife_lab::OnDemandSurrogateEngine;
use pool::lock_unpoison;
pub use pool::{
    CachedSqlitePool, FileStamp, InodeId, PoolCache, SqliteWalStamp, resolve_candidate, stat_file,
    stat_sqlite_wal,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};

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

static NEXT_RULES_SNAPSHOT_ID: AtomicU64 = AtomicU64::new(1);

/// Cached `/api/rules` snapshot: pre-serialized `Bytes` for zero-copy `/api/rules` hits plus
/// pre-sliced 240-record `overview_ruleset` for `/api/overview`.
pub struct RulesSnapshot {
    pub snap_id: u64,
    pub cacheable: bool,
    pub raw_json: Bytes,
    pub overview_ruleset: Value,
}

impl RulesSnapshot {
    pub(crate) fn new(raw_json: Bytes, overview_ruleset: Value, cacheable: bool) -> Arc<Self> {
        Arc::new(Self {
            snap_id: NEXT_RULES_SNAPSHOT_ID.fetch_add(1, Ordering::Relaxed),
            cacheable,
            raw_json,
            overview_ruleset,
        })
    }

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
            snap_id: 0,
            cacheable: true,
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
pub struct MpOptionPerfCacheKey {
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

/// Complete invalidation key for pre-serialized `GET /api/solo?dataset=<key>` `Bytes`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoloResponseCacheKey {
    pub dataset: String,
    pub dbs: Vec<(&'static str, PathBuf, SqliteWalStamp)>,
    pub overlay_stamps: Vec<(PathBuf, FileStamp)>,
    pub rules_report_stamp: Option<(PathBuf, FileStamp)>,
    pub bayes_status_stamp: Option<(PathBuf, FileStamp)>,
    pub mp_base_bgg_bits: Option<u64>,
}

/// Complete invalidation key for pre-serialized `GET /api/overview` `Bytes`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewCacheKey {
    pub rules_snap_id: u64,
    pub has_cqr_model: bool,
    pub effective_config_key: Option<String>,
    pub priority_stamp: Option<FileStamp>,
    pub sweep_config_stamp: Option<FileStamp>,
    pub sweep_status_stamp: Option<FileStamp>,
    pub manifest_stamp: Option<FileStamp>,
    pub solo_rules_report_stamp: Option<FileStamp>,
    pub solo_confirm_stamp: Option<(PathBuf, FileStamp)>,
    pub solo_per_seed_stamp: Option<(PathBuf, FileStamp)>,
    pub solo_bayes_status_stamp: Option<(PathBuf, FileStamp)>,
    pub page_stamps: Vec<(String, FileStamp)>,
    pub ratings_stamp: Option<FileStamp>,
    pub base_roles_stamp: Option<FileStamp>,
    pub audience_stamps: Vec<(PathBuf, FileStamp)>,
    pub has_frontier_audience_file: bool,
}

type RoleStudioCacheEntry = (Vec<Option<(PathBuf, FileStamp)>>, Bytes);
type SoloWaveMap = HashMap<String, WaveArchRaw>;
type SoloWaveCacheMap = HashMap<PathBuf, (SqliteWalStamp, Arc<SoloWaveMap>)>;
type SoloDatasetCacheMap = HashMap<PathBuf, (SqliteWalStamp, Arc<SoloDatasetDbSnap>)>;
type SoloResponseCacheMap = HashMap<String, (SoloResponseCacheKey, Bytes)>;
type SoloSurrogateCacheMap = HashMap<PathBuf, (SoloSurrogateCacheKey, Arc<SoloSurrogateSession>)>;
type OverviewCacheMap = HashMap<Option<String>, (OverviewCacheKey, Bytes)>;
type MpOptionPerfMap = BTreeMap<String, OptionFamilyPerfWire>;

const MAX_SOLO_RESPONSE_ENTRIES: usize = 32;
const MAX_SOLO_SURROGATE_ENTRIES: usize = 8;
const MAX_OVERVIEW_ENTRIES: usize = 16;

/// Central stat- and `publishSeq`-validated cache attached to `LabdState`.
#[derive(Default)]
pub struct LabdCache {
    pub pools: PoolCache,
    pub json_files: StatFileCache<Value>,
    pub cqr_model: StatFileCache<BggCqrModelV3>,
    pub icon_index: StatFileCache<CachedIconIndex>,
    pub writers_room: StatFileCache<Value>,
    pub solo_overlay: StatFileCache<SoloAudienceOverlay>,
    pub ratings_store: StatFileCache<HumanRoleRatingsStore>,
    rules_rebuild_lock: tokio::sync::Mutex<()>,
    mp_option_perf_rebuild_lock: tokio::sync::Mutex<()>,
    solo_surrogate_rebuild_lock: tokio::sync::Mutex<()>,
    surrogate: StdMutex<Option<(SurrogateCacheKey, Arc<OnDemandSurrogateEngine>)>>,
    mp_option_perf: StdMutex<Option<(MpOptionPerfCacheKey, Arc<MpOptionPerfMap>)>>,
    rules_snapshot: StdMutex<Option<(RulesSnapshotKey, Arc<RulesSnapshot>)>>,
    overview_bytes: StdMutex<OverviewCacheMap>,
    role_studio_bytes: StdMutex<Option<RoleStudioCacheEntry>>,
    solo_waves: StdMutex<SoloWaveCacheMap>,
    solo_datasets: StdMutex<SoloDatasetCacheMap>,
    solo_response_bytes: StdMutex<SoloResponseCacheMap>,
    solo_surrogate: StdMutex<SoloSurrogateCacheMap>,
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

    pub async fn lock_mp_option_perf_rebuild(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.mp_option_perf_rebuild_lock.lock().await
    }

    #[must_use]
    pub fn get_mp_option_perf(&self, key: &MpOptionPerfCacheKey) -> Option<Arc<MpOptionPerfMap>> {
        lock_unpoison(&self.mp_option_perf)
            .as_ref()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| Arc::clone(v))
    }

    pub fn set_mp_option_perf(&self, key: MpOptionPerfCacheKey, val: Arc<MpOptionPerfMap>) {
        *lock_unpoison(&self.mp_option_perf) = Some((key, val));
    }

    #[must_use]
    pub fn get_rules_snapshot(&self, key: &RulesSnapshotKey) -> Option<Arc<RulesSnapshot>> {
        lock_unpoison(&self.rules_snapshot)
            .as_ref()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| Arc::clone(v))
    }

    /// Peeks the active MP default candidate's BGG score from the warm `RulesSnapshot` without
    /// triggering a blocking DB load or cross-domain cache rebuild.
    #[must_use]
    pub fn cached_mp_default_bgg(&self) -> Option<f64> {
        let guard = lock_unpoison(&self.rules_snapshot);
        let (_, snap) = guard.as_ref()?;
        let rs = &snap.overview_ruleset;
        let candidates = rs.get("candidates").and_then(Value::as_array)?;
        let default_key = rs.get("defaultKey").and_then(Value::as_str);
        let rec = default_key
            .and_then(|dk| {
                candidates
                    .iter()
                    .find(|c| c.get("key").and_then(Value::as_str) == Some(dk))
            })
            .or_else(|| candidates.first())?;
        let aud = rec.get("audience")?;
        aud.get("cqrBgg")
            .and_then(Value::as_f64)
            .or_else(|| aud.get("coalition").and_then(Value::as_f64))
            .filter(|v| v.is_finite())
    }

    pub async fn lock_rules_rebuild(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.rules_rebuild_lock.lock().await
    }

    pub fn set_rules_snapshot(&self, key: RulesSnapshotKey, snap: Arc<RulesSnapshot>) {
        *lock_unpoison(&self.rules_snapshot) = Some((key, snap));
    }

    #[must_use]
    pub fn get_overview_bytes(&self, key: &OverviewCacheKey) -> Option<Bytes> {
        lock_unpoison(&self.overview_bytes)
            .get(&key.effective_config_key)
            .filter(|(k, _)| k == key)
            .map(|(_, bytes)| bytes.clone())
    }

    pub fn set_overview_bytes(&self, key: OverviewCacheKey, bytes: Bytes) {
        let mut guard = lock_unpoison(&self.overview_bytes);
        if !guard.contains_key(&key.effective_config_key) && guard.len() >= MAX_OVERVIEW_ENTRIES {
            guard.clear();
        }
        guard.insert(key.effective_config_key.clone(), (key, bytes));
    }

    #[must_use]
    pub fn get_solo_response_bytes(&self, key: &SoloResponseCacheKey) -> Option<Bytes> {
        lock_unpoison(&self.solo_response_bytes)
            .get(&key.dataset)
            .filter(|(k, _)| k == key)
            .map(|(_, bytes)| bytes.clone())
    }

    pub fn set_solo_response_bytes(&self, key: SoloResponseCacheKey, bytes: Bytes) {
        let mut guard = lock_unpoison(&self.solo_response_bytes);
        if !guard.contains_key(&key.dataset) && guard.len() >= MAX_SOLO_RESPONSE_ENTRIES {
            guard.clear();
        }
        guard.insert(key.dataset.clone(), (key, bytes));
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

    pub async fn lock_solo_surrogate_rebuild(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.solo_surrogate_rebuild_lock.lock().await
    }

    #[must_use]
    pub fn get_solo_surrogate(
        &self,
        key: &SoloSurrogateCacheKey,
    ) -> Option<Arc<SoloSurrogateSession>> {
        lock_unpoison(&self.solo_surrogate)
            .get(&key.db_path)
            .filter(|(k, _)| k == key)
            .map(|(_, v)| Arc::clone(v))
    }

    pub fn set_solo_surrogate(
        &self,
        key: SoloSurrogateCacheKey,
        session: Arc<SoloSurrogateSession>,
    ) {
        let mut guard = lock_unpoison(&self.solo_surrogate);
        if !guard.contains_key(&key.db_path) && guard.len() >= MAX_SOLO_SURROGATE_ENTRIES {
            guard.clear();
        }
        guard.insert(key.db_path.clone(), (key, session));
    }
}

/// Reads and parses a JSON file synchronously (intended for `spawn_blocking` cold loads).
#[must_use]
pub fn read_json_value_blocking(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}
