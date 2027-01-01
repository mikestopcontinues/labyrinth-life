//! Overview aggregator, discovery loops, and ablations endpoints matching `apps/lllab`
//! contracts verbatim (re-exporting sweep config & priority queue helpers from `sweep_api`).

use super::audience::{load_overview_audience_summary_cached, load_rater_overview_stats_cached};
use super::convergence::{
    ConvergenceSoloStamps, load_release_convergence_cached, probe_solo_stamps,
    resolve_effective_config_key,
};
pub use super::sweep::{
    PRIORITY_REQUESTS_FILENAME, enqueue_priority_batch, load_priority_requests,
    load_priority_requests_cached, load_sweep_data, load_sweep_data_cached, save_sweep_config,
};
use crate::cache::{FileStamp, LabdCache, OverviewCacheKey, read_json_value_blocking, stat_file};
use crate::config::{LabdConfig, format_bytes, read_json_with_stat, safe_resolve};
use crate::error::{LabdError, LabdResult};
use crate::manifest::{
    CONVERGENCE_AUDIENCE_FILES, FRONTIER_AUDIENCE_FILES, load_manifest, load_manifest_cached,
};
use crate::rules::load_rules_snapshot_arc_cached;
use crate::solo::SOLO_RULES_REPORT_FILENAME;
use axum::body::Bytes;
use lablife_audience::{BggCqrModelV3, ReleaseConvergenceReport};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

fn assemble_loops_data(
    cfg: &LabdConfig,
    manifest: &Value,
    loops_val: Option<&Value>,
    loops_mtime: Option<&str>,
) -> Value {
    let datasets: Vec<Value> = manifest
        .get("datasets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|mut d| {
            let sz_label = d
                .get("size")
                .and_then(Value::as_u64)
                .map_or_else(|| "—".to_owned(), format_bytes);
            if let Some(m) = d.as_object_mut() {
                m.insert("sizeLabel".to_owned(), json!(sz_label));
            }
            d
        })
        .collect();
    json!({
        "loops": loops_val,
        "loopsMtime": loops_mtime,
        "datasets": datasets,
        "dataDir": cfg.data_dir.display().to_string(),
    })
}

/// `GET /api/loops` backed by `LabdCache`.
pub async fn load_loops_data_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    has_cqr_model: bool,
) -> Value {
    let loops_path = safe_resolve(&cfg.data_dir, "loops.json");
    let (manifest, loops_hit) =
        tokio::join!(load_manifest_cached(cfg, cache, has_cqr_model), async {
            match loops_path.as_deref() {
                Some(p) => {
                    cache
                        .json_files
                        .get_or_load_path(p, read_json_value_blocking)
                        .await
                }
                None => None,
            }
        });
    assemble_loops_data(
        cfg,
        &manifest,
        loops_hit.as_ref().map(|(v, _)| v.as_ref()),
        loops_hit.as_ref().map(|(_, iso)| iso.as_str()),
    )
}

/// `GET /api/loops`
#[must_use]
pub fn load_loops_data(cfg: &LabdConfig, has_cqr_model: bool) -> Value {
    let manifest = load_manifest(cfg, has_cqr_model);
    let loops_hit = safe_resolve(&cfg.data_dir, "loops.json").and_then(|p| read_json_with_stat(&p));
    assemble_loops_data(
        cfg,
        &manifest,
        loops_hit.as_ref().map(|(v, _, _)| v),
        loops_hit.as_ref().map(|(_, _, iso)| iso.as_str()),
    )
}

/// `GET /api/ablations` backed by `StatFileCache` (avoids synchronous disk reads on Tokio workers).
pub async fn load_ablations_data_cached(cfg: &LabdConfig, cache: &LabdCache) -> Value {
    let empty = || json!({ "ready": false, "updatedAt": null, "index": [], "experiments": [] });
    let Some(ab_dir) = safe_resolve(&cfg.data_dir, "ablations") else {
        return empty();
    };
    let Some(idx_path) = safe_resolve(&ab_dir, "index.json") else {
        return empty();
    };
    let Some((index_doc, _)) = cache
        .json_files
        .get_or_load_path(&idx_path, read_json_value_blocking)
        .await
    else {
        return empty();
    };
    let index_entries = index_doc
        .get("experiments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut experiments = Vec::with_capacity(index_entries.len());
    for entry in &index_entries {
        if let Some(file) = entry.get("file").and_then(Value::as_str)
            && let Some(exp_path) = safe_resolve(&ab_dir, file)
            && let Some((exp, _)) = cache
                .json_files
                .get_or_load_path(&exp_path, read_json_value_blocking)
                .await
        {
            experiments.push((*exp).clone());
        }
    }
    json!({
        "ready": !experiments.is_empty(),
        "updatedAt": index_doc.get("updatedAt").cloned(),
        "index": index_entries,
        "experiments": experiments,
    })
}

/// `GET /api/ablations`
#[must_use]
pub fn load_ablations_data(cfg: &LabdConfig) -> Value {
    let Some(ab_dir) = safe_resolve(&cfg.data_dir, "ablations") else {
        return json!({ "ready": false, "updatedAt": null, "index": [], "experiments": [] });
    };
    let Some(idx_path) = safe_resolve(&ab_dir, "index.json") else {
        return json!({ "ready": false, "updatedAt": null, "index": [], "experiments": [] });
    };
    let Some((index_doc, _, _)) = read_json_with_stat(&idx_path) else {
        return json!({ "ready": false, "updatedAt": null, "index": [], "experiments": [] });
    };
    let index_entries = index_doc
        .get("experiments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut experiments = Vec::new();
    for entry in &index_entries {
        if let Some(file) = entry.get("file").and_then(Value::as_str)
            && let Some(exp_path) = safe_resolve(&ab_dir, file)
            && let Some((exp, _, _)) = read_json_with_stat(&exp_path)
        {
            experiments.push(exp);
        }
    }
    json!({
        "ready": !experiments.is_empty(),
        "updatedAt": index_doc.get("updatedAt").cloned(),
        "index": index_entries,
        "experiments": experiments,
    })
}

const OVERVIEW_AUDIENCE_CANDIDATES: [&str; 5] = [
    "all-120-roles-deck-audit.json",
    "working-baseline-v1-audit.json",
    "user-role-selections-live.json",
    "icon-permutation-study.json",
    "human-role-calibration-pool.json",
];

fn probe_overview_pages(cfg: &LabdConfig) -> Vec<(String, FileStamp)> {
    let pages_dir = cfg.data_dir.join("pages");
    let Ok(rd) = std::fs::read_dir(&pages_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".metadata.json")
            || !Path::new(&name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        {
            continue;
        }
        if let Some((stamp, _)) = stat_file(&entry.path()) {
            out.push((name, stamp));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn has_any_frontier_audience_file(cfg: &LabdConfig) -> bool {
    let drop_aud = cfg.data_dir.join("audience");
    let repo_aud = cfg.repo_audience_dir();
    let check_aud_dir = cfg.audience_dir != drop_aud;
    let check_repo_dir = repo_aud != drop_aud && repo_aud != cfg.audience_dir;
    for &name in FRONTIER_AUDIENCE_FILES {
        if safe_resolve(&drop_aud, name).is_some_and(|p| stat_file(&p).is_some()) {
            return true;
        }
        if check_aud_dir
            && safe_resolve(&cfg.audience_dir, name).is_some_and(|p| stat_file(&p).is_some())
        {
            return true;
        }
        if check_repo_dir && safe_resolve(&repo_aud, name).is_some_and(|p| stat_file(&p).is_some())
        {
            return true;
        }
    }
    false
}

fn probe_overview_cache_key(
    cfg: &LabdConfig,
    rules_snap_id: u64,
    has_cqr_model: bool,
    effective_config_key: Option<&str>,
    solo_stamps: &ConvergenceSoloStamps,
) -> OverviewCacheKey {
    let mut seen_aud = HashSet::new();
    let mut audience_stamps = Vec::new();
    for name in OVERVIEW_AUDIENCE_CANDIDATES
        .iter()
        .chain(CONVERGENCE_AUDIENCE_FILES.iter())
    {
        for (_, path) in cfg.audience_candidate_paths(name) {
            if seen_aud.insert(path.clone())
                && let Some((stamp, _)) = stat_file(&path)
            {
                audience_stamps.push((path, stamp));
            }
        }
    }
    OverviewCacheKey {
        rules_snap_id,
        has_cqr_model,
        effective_config_key: effective_config_key.map(str::to_owned),
        priority_stamp: stat_file(&cfg.priority_requests_path()).map(|(st, _)| st),
        sweep_config_stamp: stat_file(&cfg.sweep_config_path()).map(|(st, _)| st),
        sweep_status_stamp: safe_resolve(&cfg.data_dir, "sweep-status.json")
            .and_then(|p| stat_file(&p))
            .map(|(st, _)| st),
        manifest_stamp: safe_resolve(&cfg.data_dir, "manifest.json")
            .and_then(|p| stat_file(&p))
            .map(|(st, _)| st),
        solo_rules_report_stamp: safe_resolve(&cfg.data_dir, SOLO_RULES_REPORT_FILENAME)
            .and_then(|p| stat_file(&p))
            .map(|(st, _)| st),
        solo_confirm_stamp: solo_stamps.confirm_summary.clone(),
        solo_per_seed_stamp: solo_stamps.confirm_per_seed.clone(),
        solo_bayes_status_stamp: solo_stamps.bayes_status.clone(),
        page_stamps: probe_overview_pages(cfg),
        ratings_stamp: stat_file(&cfg.ratings_store_path()).map(|(st, _)| st),
        base_roles_stamp: super::deck_tiles::stat_canonical_tile_loops(cfg).map(|(_, st)| st),
        audience_stamps,
        has_frontier_audience_file: has_cqr_model || has_any_frontier_audience_file(cfg),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OverviewWire<'a> {
    ruleset: &'a Value,
    sweep: Value,
    audience: Value,
    rater: Value,
    reports: Value,
    canonical_tile_loops: Option<&'a super::deck_tiles::CanonicalTileLoops>,
    convergence_config_key: Option<String>,
    release_convergence: Option<ReleaseConvergenceReport>,
}

/// `GET /api/overview?configKey=<key>` returning pre-serialized JSON `Bytes` cached in
/// `LabdCache`, keyed strictly by the finite set of known snapshot candidates.
pub async fn load_overview_bytes_for_key_arc_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    cqr_model: Option<Arc<BggCqrModelV3>>,
    requested_config_key: Option<&str>,
) -> LabdResult<Bytes> {
    let has_cqr = cqr_model.is_some();
    let rules_snap = load_rules_snapshot_arc_cached(cfg, cache, cqr_model).await?;
    let effective_key =
        resolve_effective_config_key(&rules_snap.overview_ruleset, requested_config_key);
    let solo_stamps = probe_solo_stamps(cfg);
    let pre_key = probe_overview_cache_key(
        cfg,
        rules_snap.snap_id,
        has_cqr,
        effective_key,
        &solo_stamps,
    );
    if let Some(hit) = cache.get_overview_bytes(&pre_key) {
        return Ok(hit);
    }

    let (prio_reqs, sweep, audience, rater, manifest) = tokio::join!(
        load_priority_requests_cached(cfg, cache),
        load_sweep_data_cached(cfg, cache),
        load_overview_audience_summary_cached(cfg, cache),
        load_rater_overview_stats_cached(cfg, cache),
        load_manifest_cached(cfg, cache, has_cqr),
    );
    let release_convergence = load_release_convergence_cached(
        cfg,
        cache,
        &rules_snap.overview_ruleset,
        effective_key,
        &rater,
        &solo_stamps,
    )
    .await;
    let prio_count = prio_reqs.len();

    let pages = manifest
        .get("pages")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let rules_count = pages
        .iter()
        .filter(|p| p.get("section").and_then(Value::as_str) == Some("rules"))
        .count();
    let audience_count = pages
        .iter()
        .filter(|p| p.get("section").and_then(Value::as_str) == Some("audience"))
        .count();

    let sweep_slice = json!({
        "config": sweep.get("config"),
        "status": sweep.get("status"),
        "pendingPriorityCount": prio_count,
    });
    let reports = json!({
        "rulesCount": rules_count,
        "audienceCount": audience_count,
    });
    let rules_snap_ser = Arc::clone(&rules_snap);
    let convergence_config_key = effective_key.map(str::to_owned);
    let tile_loops = super::deck_tiles::load_canonical_tile_loops_async(cfg).await;
    let bytes = tokio::task::spawn_blocking(move || -> LabdResult<Bytes> {
        let wire = OverviewWire {
            ruleset: &rules_snap_ser.overview_ruleset,
            sweep: sweep_slice,
            audience,
            rater,
            reports,
            canonical_tile_loops: tile_loops.as_deref(),
            convergence_config_key,
            release_convergence,
        };
        Ok(Bytes::from(serde_json::to_vec(&wire)?))
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("overview serialize task failed: {e}")))??;

    if rules_snap.cacheable {
        let post_solo_stamps = probe_solo_stamps(cfg);
        let post_key = probe_overview_cache_key(
            cfg,
            rules_snap.snap_id,
            has_cqr,
            effective_key,
            &post_solo_stamps,
        );
        if post_key == pre_key {
            cache.set_overview_bytes(post_key, bytes.clone());
        }
    }
    Ok(bytes)
}

/// `GET /api/overview` (default champion key) returning cached JSON `Bytes`.
pub async fn load_overview_bytes_arc_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    cqr_model: Option<Arc<BggCqrModelV3>>,
) -> LabdResult<Bytes> {
    load_overview_bytes_for_key_arc_cached(cfg, cache, cqr_model, None).await
}

/// `GET /api/overview` returning zero-clone serialized JSON `Bytes` backed by `LabdCache`.
pub async fn load_overview_bytes_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Bytes> {
    load_overview_bytes_arc_cached(cfg, cache, cqr_model.cloned().map(Arc::new)).await
}

/// `GET /api/overview?configKey=<key>` returning parsed JSON for tests and callers.
pub async fn load_overview_data_for_key_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    cqr_model: Option<&BggCqrModelV3>,
    requested_config_key: Option<&str>,
) -> LabdResult<Value> {
    let bytes = load_overview_bytes_for_key_arc_cached(
        cfg,
        cache,
        cqr_model.cloned().map(Arc::new),
        requested_config_key,
    )
    .await?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// `GET /api/overview` backed by cached `RulesSnapshot`, `IconIndex`, and `StatFileCache`.
pub async fn load_overview_data_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    let bytes = load_overview_bytes_cached(cfg, cache, cqr_model).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// `GET /api/overview`
pub async fn load_overview_data(
    cfg: &LabdConfig,
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    load_overview_data_cached(cfg, &LabdCache::new(), cqr_model).await
}
