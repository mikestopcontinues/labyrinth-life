//! Solo (1P) SQLite dataset discovery (`solo-*.sqlite`), cross-wave convergence orchestration,
//! rules report loader, and liveSync fingerprinting.

pub mod audience;
pub mod auto_sync;
pub mod option_perf;
pub mod overlay;
mod overlay_types;
mod queries;
pub mod screen_score;
pub mod swaps;
pub mod sweep;
mod sweep_proc;
pub mod tuner;
pub mod tuner_fit;

use audience::{
    DEFAULT_BASE_MP_BGG, DEFAULT_SOLO_VOTER_SHARE, LiveSharedBoxPortfolio, LiveSharedBoxSummary,
    attach_live_solo_audience,
};
use swaps::{
    SoloSingleKnobSwap, collect_tuner_unsupported_config_ids, compute_single_knob_swaps_by_config,
    compute_single_knob_swaps_by_config_filtered,
};

use crate::cache::{
    FileStamp, LabdCache, SoloResponseCacheKey, SqliteWalStamp, read_json_value_blocking,
    stat_file, stat_sqlite_wal,
};
use crate::config::{
    LabdConfig, mtime_to_ms_iso, read_json_with_stat, safe_resolve, stat_sqlite_with_wal,
};
use crate::error::{LabdError, LabdResult};
use axum::body::Bytes;
use overlay::{load_solo_audience_overlay_cached, solo_calibration_candidate_paths};
use queries::{load_single_wave_convergence_raw, load_solo_dataset_db_snap};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::task::Poll;

pub const SOLO_RULES_REPORT_FILENAME: &str = "solo-rules-report.json";

const SOLO_DATASETS: &[(&str, &str, &str)] = &[
    (
        "bayes-wave65",
        "solo-bayes-wave65.sqlite",
        "Wave 6.5 · Extended Space & v3.5 Metrics",
    ),
    (
        "bayes-wave6",
        "solo-bayes-wave6.sqlite",
        "Wave 6 · Per-Seed Cross-Mode Bayes",
    ),
    (
        "bayes",
        "solo-bayes.sqlite",
        "Solo Explorer · Cross-Mode Bayes",
    ),
    (
        "v7b-cosmo",
        "solo-v7b-llnn-cosmo.sqlite",
        "Wave 5 Final · solo-v7b Cosmo",
    ),
    ("v7", "solo-v7-final.sqlite", "Wave 5 Final · solo-v7 AZ"),
    ("wave55", "solo-wave55.sqlite", "Wave 5.5 · Centering"),
    ("wave5", "solo-wave5.sqlite", "Wave 5 · 8.00+"),
    ("wave45", "solo-wave45.sqlite", "Wave 4.5 · Stacked"),
    ("wave4", "solo-wave4.sqlite", "Wave 4 · Breakthroughs"),
    ("v6", "solo-v6-final.sqlite", "Wave 3.5 Final · solo-v6 AZ"),
    ("wave35", "solo-wave35.sqlite", "Wave 3.5 · Zero-BFS"),
    ("wave3", "solo-wave3.sqlite", "Wave 3 · Unified"),
    ("phase2", "solo-phase2.sqlite", "Phase 2 · AlphaZero"),
    ("wave25", "solo-wave25.sqlite", "Wave 2.5 · Refined"),
    ("wave2", "solo-wave2.sqlite", "Wave 2 · Enhanced"),
    ("phase15", "solo-phase15.sqlite", "Phase 1.5 · Ablated"),
    ("phase1", "solo-phase1.sqlite", "Phase 1 · Calibrated"),
    ("phase0", "solo-sweep.sqlite", "Sweep · solo-sweep.sqlite"),
];

const SOLO_CONVERGENCE_WAVES: &[(&str, &str)] = &[
    ("phase1", "P1"),
    ("phase15", "P1.5"),
    ("wave2", "W2"),
    ("wave25", "W2.5"),
    ("phase2", "v5 AZ"),
    ("wave3", "W3"),
    ("wave35", "W3.5"),
    ("v6", "v6 AZ"),
    ("wave4", "W4"),
    ("wave45", "W4.5"),
    ("wave5", "W5"),
    ("wave55", "W5.5"),
    ("v7", "v7 AZ"),
];

pub use overlay_types::{SoloDatasetDbSnap, WaveArchRaw};
pub use queries::load_solo_config_details_cached;

pub(crate) fn solo_wave6_mode_def(
    mode_id: &str,
) -> Option<&'static lablife_audience::solo_space::SoloWave6ModeDef> {
    lablife_audience::solo_space::canonical_solo_wave6_space()
        .modes
        .iter()
        .find(|m| m.mode_id == mode_id)
}

pub(crate) type FoundSoloDb = (
    &'static str,
    &'static str,
    &'static str,
    PathBuf,
    SqliteWalStamp,
);

pub(crate) fn resolve_solo_dbs_with_stamps(cfg: &LabdConfig) -> Vec<FoundSoloDb> {
    let mut out = Vec::new();
    let same_dir = cfg.data_dir == cfg.solo_dir;
    for &(key, file, label) in SOLO_DATASETS {
        if let Some(p) = safe_resolve(&cfg.data_dir, file)
            && let Some((ws, _)) = stat_sqlite_wal(&p)
        {
            out.push((key, file, label, p, ws));
            continue;
        }
        if !same_dir
            && let Some(p) = safe_resolve(&cfg.solo_dir, file)
            && let Some((ws, _)) = stat_sqlite_wal(&p)
        {
            out.push((key, file, label, p, ws));
        }
    }
    out
}

fn is_bayes_dataset(ds_key: &str) -> bool {
    ds_key.starts_with("bayes")
}

/// Derives `<db-stem>-status.json` matching `lablife-solo-train/src/bayes/status.rs::status_path_for_db`.
fn bayes_status_filename_for_db(db_path: &Path) -> Option<String> {
    let stem = db_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())?;
    Some(format!("{stem}-status.json"))
}

fn resolve_bayes_status_path_for_db(cfg: &LabdConfig, db_path: &Path) -> Option<PathBuf> {
    let filename = bayes_status_filename_for_db(db_path)?;
    if let Some(parent) = db_path.parent()
        && let Some(p) = safe_resolve(parent, &filename)
        && stat_file(&p).is_some()
    {
        return Some(p);
    }
    if let Some(p) = safe_resolve(&cfg.data_dir, &filename)
        && stat_file(&p).is_some()
    {
        return Some(p);
    }
    if cfg.data_dir != cfg.solo_dir
        && let Some(p) = safe_resolve(&cfg.solo_dir, &filename)
        && stat_file(&p).is_some()
    {
        return Some(p);
    }
    None
}

pub(crate) fn resolve_bayes_status_path(
    cfg: &LabdConfig,
    found: &[FoundSoloDb],
    ds_key: &str,
) -> Option<PathBuf> {
    if !is_bayes_dataset(ds_key) {
        return None;
    }
    let (_, _, _, bayes_db, _) = found.iter().find(|(k, _, _, _, _)| *k == ds_key)?;
    resolve_bayes_status_path_for_db(cfg, bayes_db)
}

fn probe_solo_response_key(
    cfg: &LabdConfig,
    found: &[FoundSoloDb],
    ds_key: &str,
    mp_base_bgg: Option<f64>,
) -> SoloResponseCacheKey {
    let dbs = found
        .iter()
        .map(|(k, _, _, p, ws)| (*k, p.clone(), *ws))
        .collect();
    let mut seen_cal = HashSet::new();
    let mut overlay_stamps: Vec<(PathBuf, FileStamp)> = Vec::new();
    for (_, path) in solo_calibration_candidate_paths(cfg) {
        if seen_cal.insert(path.clone())
            && let Some((stamp, _)) = stat_file(&path)
        {
            overlay_stamps.push((path, stamp));
        }
    }
    let rules_report_stamp = safe_resolve(&cfg.data_dir, SOLO_RULES_REPORT_FILENAME)
        .and_then(|p| stat_file(&p).map(|(st, _)| (p, st)));
    let bayes_status_stamp = resolve_bayes_status_path(cfg, found, ds_key)
        .and_then(|p| stat_file(&p).map(|(st, _)| (p, st)));
    SoloResponseCacheKey {
        dataset: ds_key.to_owned(),
        dbs,
        overlay_stamps,
        rules_report_stamp,
        bayes_status_stamp,
        mp_base_bgg_bits: mp_base_bgg.map(f64::to_bits),
    }
}

#[must_use]
pub fn load_solo_rules_report(cfg: &LabdConfig) -> Option<Value> {
    let p = safe_resolve(&cfg.data_dir, SOLO_RULES_REPORT_FILENAME)?;
    read_json_with_stat(&p).map(|(v, _, _)| v)
}

pub async fn load_solo_rules_report_arc_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
) -> Option<Arc<Value>> {
    let p = safe_resolve(&cfg.data_dir, SOLO_RULES_REPORT_FILENAME)?;
    cache
        .json_files
        .get_or_load_path(&p, read_json_value_blocking)
        .await
        .map(|(v, _)| v)
}

pub async fn load_solo_rules_report_cached(cfg: &LabdConfig, cache: &LabdCache) -> Option<Value> {
    load_solo_rules_report_arc_cached(cfg, cache)
        .await
        .map(|v| (*v).clone())
}

#[must_use]
pub fn get_solo_fingerprint(cfg: &LabdConfig) -> String {
    get_solo_fingerprint_with_auto_sync(cfg, None)
}

#[must_use]
pub fn get_solo_fingerprint_with_auto_sync(cfg: &LabdConfig, auto_sync_fp: Option<&str>) -> String {
    let mut parts = Vec::new();
    let found = resolve_solo_dbs_with_stamps(cfg);
    for (key, _, _, path, _) in &found {
        if let Some((sz, ms, _)) = stat_sqlite_with_wal(path) {
            parts.push(format!("s/{key}:{sz}:{ms}"));
        }
    }
    for (key, _, _, path, _) in &found {
        if is_bayes_dataset(key)
            && let Some(status_path) = resolve_bayes_status_path_for_db(cfg, path)
            && let Some((stamp, _)) = stat_file(&status_path)
        {
            parts.push(format!(
                "bayes-status:{key}:{:x}:{}:{}.{}",
                stamp.inode.ino, stamp.len, stamp.mtime_sec, stamp.mtime_nsec
            ));
        }
    }
    // Include ALL existing calibration candidates (not breaking at the first file) so editing
    // a lower-priority fallback file while a higher-priority file is corrupt still advances liveSync.
    let mut seen_cal = HashSet::new();
    for (tag, path) in solo_calibration_candidate_paths(cfg) {
        if seen_cal.insert(path.clone())
            && let Some((stamp, _)) = stat_file(&path)
        {
            parts.push(format!(
                "{tag}:{:x}:{}:{}.{}",
                stamp.inode.ino, stamp.len, stamp.mtime_sec, stamp.mtime_nsec
            ));
        }
    }
    if let Some(p) = safe_resolve(&cfg.data_dir, SOLO_RULES_REPORT_FILENAME)
        && let Ok(meta) = std::fs::metadata(&p)
        && meta.is_file()
    {
        let (ms, _) = mtime_to_ms_iso(&meta);
        parts.push(format!("rules:{}:{ms}", meta.len()));
    }
    let sweep_cfg_path = cfg.solo_sweep_config_path();
    if let Some((stamp, _)) = stat_file(&sweep_cfg_path) {
        parts.push(format!(
            "sweep-cfg:{:x}:{}:{}.{}",
            stamp.inode.ino, stamp.len, stamp.mtime_sec, stamp.mtime_nsec
        ));
    }
    if let Some(fp) = auto_sync_fp.filter(|s| !s.is_empty()) {
        parts.push(fp.to_owned());
    }
    if parts.is_empty() {
        "empty".to_owned()
    } else {
        parts.join("|")
    }
}

const MAX_CONCURRENT_CONVERGENCE_WAVES: usize = 6;

async fn join_bounded<'a, F, T>(mut pending: VecDeque<(usize, F)>, max_in_flight: usize) -> Vec<T>
where
    F: Future<Output = T> + 'a,
{
    let limit = max_in_flight.max(1);
    let total = pending.len();
    let mut results: Vec<Option<T>> = (0..total).map(|_| None).collect();
    let mut active: Vec<(usize, Pin<Box<F>>)> = Vec::with_capacity(limit);
    std::future::poll_fn(|cx| {
        while active.len() < limit {
            let Some((idx, fut)) = pending.pop_front() else {
                break;
            };
            active.push((idx, Box::pin(fut)));
        }
        let mut i = 0;
        while i < active.len() {
            match active[i].1.as_mut().poll(cx) {
                Poll::Ready(val) => {
                    let (idx, _) = active.swap_remove(i);
                    results[idx] = Some(val);
                    if let Some((next_idx, next_fut)) = pending.pop_front() {
                        active.push((next_idx, Box::pin(next_fut)));
                    }
                }
                Poll::Pending => {
                    i += 1;
                }
            }
        }
        if active.is_empty() && pending.is_empty() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    results.into_iter().flatten().collect()
}

async fn load_convergence_by_archetype(
    found: &[FoundSoloDb],
    wave_best_bgg: &HashMap<String, HashMap<String, f64>>,
    cache: &LabdCache,
) -> (Value, bool) {
    let by_key: HashMap<&str, &Path> = found
        .iter()
        .map(|(k, _, _, p, _)| (*k, p.as_path()))
        .collect();
    let targets: Vec<(&'static str, &'static str, &Path)> = SOLO_CONVERGENCE_WAVES
        .iter()
        .filter_map(|&(wave_key, wave_label)| {
            by_key.get(wave_key).map(|&p| (wave_key, wave_label, p))
        })
        .collect();
    let pending: VecDeque<_> = targets
        .iter()
        .enumerate()
        .map(|(idx, &(wave_key, wave_label, db_path))| {
            (idx, async move {
                let res = load_single_wave_convergence_raw(db_path, cache).await;
                (wave_key, wave_label, db_path, res)
            })
        })
        .collect();
    let wave_outcomes = join_bounded(pending, MAX_CONCURRENT_CONVERGENCE_WAVES).await;

    let mut grouped: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut had_wave_error = false;
    for (wave_key, wave_label, db_path, res) in wave_outcomes {
        match res {
            Ok(wave_map) => {
                for (arch, pt) in wave_map.iter() {
                    let best_bgg = wave_best_bgg
                        .get(arch)
                        .and_then(|m| m.get(wave_key))
                        .copied();
                    grouped.entry(arch.clone()).or_default().push(json!({
                        "waveKey": wave_key,
                        "waveLabel": wave_label,
                        "evalFamily": pt.eval_family,
                        "gamesPerTier": pt.games_per_tier,
                        "configCount": pt.config_count,
                        "bestConfigLabel": pt.best_config_label,
                        "bestTotal": pt.best_total,
                        "bestBgg": best_bgg,
                        "sk": pt.sk,
                        "dr": pt.dr,
                        "tn": pt.tn,
                        "ae": pt.ae,
                        "sf": pt.sf,
                        "mn": pt.mn,
                        "primaryWinRate": pt.primary_win_rate,
                        "victoryLapFrac": pt.victory_lap_frac,
                    }));
                }
            }
            Err(err) => {
                had_wave_error = true;
                tracing::warn!(
                    wave = wave_key,
                    path = %db_path.display(),
                    error = %err,
                    "failed loading solo wave convergence summary"
                );
            }
        }
    }
    let out: Map<String, Value> = grouped
        .into_iter()
        .map(|(k, v)| (k, Value::Array(v)))
        .collect();
    (Value::Object(out), had_wave_error)
}

/// Above this config count, Bayes datasets serve live 1-knob neighbors on demand via
/// `POST /api/solo/tuner` (`tunerAxes`) and heavy tier diagnostics on demand via
/// `GET /api/solo/config-details` rather than embedding multi-megabyte inline blobs.
pub(super) const BAYES_INLINE_SWAPS_MAX_CONFIGS: usize = 250;

fn should_omit_inline_swaps(dataset_key: &str, config_count: usize) -> bool {
    is_bayes_dataset(dataset_key) && config_count > BAYES_INLINE_SWAPS_MAX_CONFIGS
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SoloDatasetWire<'a> {
    ready: bool,
    dataset: &'a str,
    available_datasets: &'a [&'static str],
    dataset_labels: Map<String, Value>,
    source_file: &'static str,
    updated_at: Option<&'a str>,
    run: Option<&'a Value>,
    configs: &'a [Value],
    ablations: &'a [Value],
    audience_study_label: Option<&'a str>,
    audience_by_archetype: &'a Value,
    audience_by_variant: &'a Value,
    audience_calibration: &'a Value,
    live_shared_box_summary: Option<&'a LiveSharedBoxSummary>,
    live_portfolio: Option<&'a LiveSharedBoxPortfolio>,
    single_knob_swaps_by_config: BTreeMap<String, Vec<SoloSingleKnobSwap>>,
    tier_diagnostics_deferred: bool,
    bayes_status: Option<&'a Value>,
    convergence_by_archetype: Value,
    rules_report: Option<&'a Value>,
}

/// `GET /api/solo?dataset=<key>` returning pre-serialized JSON `Bytes` cached in `LabdCache`
/// with exact DB/WAL, calibration overlay, and rules-report stat invalidation.
pub async fn load_solo_dataset_bytes_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    requested: Option<&str>,
) -> LabdResult<Bytes> {
    let found = resolve_solo_dbs_with_stamps(cfg);
    let chosen = requested
        .and_then(|req| found.iter().find(|(k, _, _, _, _)| *k == req))
        .or_else(|| found.first());
    let (ds_key, filename, chosen_path) = match chosen {
        Some(&(k, f, _, ref p, _)) => (k, f, Some(p.as_path())),
        None => (requested.unwrap_or("phase2"), "solo-phase2.sqlite", None),
    };

    let mp_base_opt = cache.cached_mp_default_bgg();
    let pre_key = probe_solo_response_key(cfg, &found, ds_key, mp_base_opt);
    if let Some(hit) = cache.get_solo_response_bytes(&pre_key) {
        return Ok(hit);
    }

    let available: Vec<&'static str> = found.iter().map(|(k, _, _, _, _)| *k).collect();
    let labels: Map<String, Value> = found
        .iter()
        .map(|&(k, _, l, _, _)| (k.to_owned(), Value::from(l)))
        .collect();

    let bayes_status_path = resolve_bayes_status_path(cfg, &found, ds_key);
    let (rules_report, overlay, db_snap_res, bayes_status) = tokio::join!(
        load_solo_rules_report_arc_cached(cfg, cache),
        load_solo_audience_overlay_cached(cfg, cache),
        async {
            match chosen_path {
                Some(p) => Ok(Some(load_solo_dataset_db_snap(p, cache).await?)),
                None => Ok::<_, crate::error::LabdError>(None),
            }
        },
        async {
            match bayes_status_path.as_deref() {
                Some(p) => cache
                    .json_files
                    .get_or_load_path(p, read_json_value_blocking)
                    .await
                    .map(|(v, _)| v),
                None => None,
            }
        }
    );
    let db_snap = db_snap_res?;
    let (convergence, had_wave_error) =
        load_convergence_by_archetype(&found, &overlay.wave_best_bgg, cache).await;

    let ds_key_owned = ds_key.to_owned();
    let (base_mp_bgg, base_mp_source) = match mp_base_opt {
        Some(v) => (v, "mp-snapshot"),
        None => (DEFAULT_BASE_MP_BGG, "studio-baseline"),
    };
    let bytes = tokio::task::spawn_blocking(move || -> LabdResult<Bytes> {
        let mut configs_owned = db_snap
            .as_ref()
            .map_or_else(Vec::new, |s| s.configs.clone());
        let empty_jsons = HashMap::new();
        let jsons = db_snap.as_ref().map_or(&empty_jsons, |s| &s.config_jsons);
        let (live_shared_box_summary, live_portfolio) = attach_live_solo_audience(
            &mut configs_owned,
            jsons,
            base_mp_bgg,
            base_mp_source,
            DEFAULT_SOLO_VOTER_SHARE,
        );
        // Large Bayes datasets serve live 1-knob neighbors on demand via `POST /api/solo/tuner`
        // (`tunerAxes`) for Wave-6 mapped configs; keep exact inline swaps ONLY for tuner-unsupported
        // configs (controls / unmapped schemas) so large Bayes payloads drop ~30 MB of unused JSON
        // with zero fallback regression.
        let single_knob_swaps_by_config =
            if should_omit_inline_swaps(&ds_key_owned, configs_owned.len()) {
                match collect_tuner_unsupported_config_ids(&configs_owned, jsons) {
                    Some(unsupported_ids) => compute_single_knob_swaps_by_config_filtered(
                        &configs_owned,
                        jsons,
                        Some(&unsupported_ids),
                    ),
                    None => compute_single_knob_swaps_by_config(&configs_owned, jsons),
                }
            } else {
                compute_single_knob_swaps_by_config(&configs_owned, jsons)
            };
        let ablations = db_snap.as_ref().map_or(&[][..], |s| s.ablations.as_slice());
        let wire = SoloDatasetWire {
            ready: !configs_owned.is_empty(),
            dataset: &ds_key_owned,
            available_datasets: &available,
            dataset_labels: labels,
            source_file: filename,
            updated_at: db_snap.as_ref().and_then(|s| s.updated_at.as_deref()),
            run: db_snap.as_ref().and_then(|s| s.run.as_ref()),
            configs: &configs_owned,
            ablations,
            audience_study_label: overlay.study_label.as_deref(),
            audience_by_archetype: &overlay.by_archetype,
            audience_by_variant: &overlay.by_variant,
            audience_calibration: &overlay.calibration,
            live_shared_box_summary: live_shared_box_summary.as_ref(),
            live_portfolio: live_portfolio.as_ref(),
            single_knob_swaps_by_config,
            tier_diagnostics_deferred: db_snap.as_ref().is_some_and(|s| s.tier_diag_deferred),
            bayes_status: bayes_status.as_deref().filter(|v| v.is_object()),
            convergence_by_archetype: convergence,
            rules_report: rules_report.as_deref(),
        };
        Ok(Bytes::from(serde_json::to_vec(&wire)?))
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("solo serialize task failed: {e}")))??;

    if !had_wave_error {
        let post_found = resolve_solo_dbs_with_stamps(cfg);
        let post_key = probe_solo_response_key(cfg, &post_found, ds_key, mp_base_opt);
        if post_key == pre_key {
            cache.set_solo_response_bytes(post_key, bytes.clone());
        }
    }
    Ok(bytes)
}

/// `GET /api/solo?dataset=<key>` backed by `PoolCache`, `StatFileCache`, and per-wave caching.
pub async fn load_solo_dataset_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    requested: Option<&str>,
) -> LabdResult<Value> {
    let bytes = load_solo_dataset_bytes_cached(cfg, cache, requested).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// `GET /api/solo?dataset=<key>` (standalone uncached helper for unit tests).
pub async fn load_solo_dataset(cfg: &LabdConfig, requested: Option<&str>) -> LabdResult<Value> {
    load_solo_dataset_cached(cfg, &LabdCache::new(), requested).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omits_inline_swaps_only_for_large_bayes_datasets() {
        assert!(!should_omit_inline_swaps(
            "bayes-wave65",
            BAYES_INLINE_SWAPS_MAX_CONFIGS
        ));
        assert!(should_omit_inline_swaps(
            "bayes-wave65",
            BAYES_INLINE_SWAPS_MAX_CONFIGS + 1
        ));
        assert!(should_omit_inline_swaps("bayes", 5_000));
        assert!(!should_omit_inline_swaps("wave5-final", 5_000));
    }
}
