//! Icon Studio & Overview icon summary endpoints backed by stat-validated `CachedIconIndex`.

use super::audience::{load_audience_file, load_audience_file_cached, pick_fields};
use super::deck_tiles::{CanonicalTileLoops, load_canonical_tile_loops};
use crate::cache::LabdCache;
use crate::config::LabdConfig;
use axum::body::Bytes;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

fn project_icon_candidate(raw: &Value) -> Option<Value> {
    let obj = raw.as_object()?;
    let out = pick_fields(
        obj,
        &[
            "id",
            "power",
            "title",
            "svgPathD",
            "totalScore100",
            "rankWithinPower",
            "balancedSvgPathD",
        ],
    );
    out.get("id")?;
    Some(Value::Object(out))
}

/// Parsed, indexed, and pre-projected `icon-permutation-study.json` cached in `LabdCache`.
pub struct CachedIconIndex {
    pub generated_at: Option<Value>,
    pub total_candidates: Option<Value>,
    pub candidates_per_power: Option<Value>,
    pub mike_working_selection: Option<Value>,
    pub ranked_sets: Option<Value>,
    pub by_power: HashMap<String, Vec<Value>>,
    pub by_power_json: HashMap<String, Bytes>,
    pub set_referenced: Vec<Value>,
    pub overview_summary: Value,
}

fn build_cached_icon_index(perm: &Value) -> CachedIconIndex {
    let mut by_power: HashMap<String, Vec<Value>> = HashMap::new();
    let mut by_id: HashMap<String, Value> = HashMap::new();

    if let Some(cands) = perm.get("candidates").and_then(Value::as_array) {
        for raw in cands {
            if let Some(proj) = project_icon_candidate(raw) {
                if let Some(id) = proj.get("id").and_then(Value::as_str) {
                    by_id.insert(id.to_owned(), proj.clone());
                }
                if let Some(p) = proj.get("power").and_then(Value::as_str) {
                    by_power.entry(p.to_owned()).or_default().push(proj);
                }
            }
        }
    }

    let mut ref_ids = HashSet::new();
    if let Some(sel) = perm.get("mikeWorkingSelection").and_then(Value::as_object) {
        for v in sel.values().filter_map(Value::as_str) {
            ref_ids.insert(v.to_owned());
        }
    }
    if let Some(sets) = perm.get("rankedSets").and_then(Value::as_array) {
        for s in sets {
            if let Some(ibp) = s.get("iconsByPower").and_then(Value::as_object) {
                for v in ibp.values().filter_map(Value::as_str) {
                    ref_ids.insert(v.to_owned());
                }
            }
        }
    }
    let set_referenced: Vec<Value> = ref_ids
        .into_iter()
        .filter_map(|id| by_id.get(&id).cloned())
        .collect();

    let by_power_json: HashMap<String, Bytes> = by_power
        .iter()
        .filter_map(|(power, cands)| {
            let payload = json!({ "power": power, "candidates": cands });
            serde_json::to_vec(&payload)
                .ok()
                .map(|v| (power.clone(), Bytes::from(v)))
        })
        .collect();

    let total_candidates = perm.get("totalCandidates").cloned();
    let mike_working_selection = perm.get("mikeWorkingSelection").cloned();
    let ranked_sets = perm.get("rankedSets").cloned();
    let overview_summary = json!({
        "totalCandidates": total_candidates,
        "mikeWorkingSelection": mike_working_selection,
        "rankedSets": ranked_sets,
        "setReferenced": set_referenced,
    });

    CachedIconIndex {
        generated_at: perm.get("generatedAt").cloned(),
        total_candidates,
        candidates_per_power: perm.get("candidatesPerPower").cloned(),
        mike_working_selection,
        ranked_sets,
        by_power,
        by_power_json,
        set_referenced,
        overview_summary,
    }
}

fn parse_icon_index_blocking(path: &Path) -> Option<CachedIconIndex> {
    let text = std::fs::read_to_string(path).ok()?;
    let perm: Value = serde_json::from_str(&text).ok()?;
    Some(build_cached_icon_index(&perm))
}

async fn load_icon_index_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
) -> Option<(Arc<CachedIconIndex>, String)> {
    let candidates = cfg.audience_candidate_paths("icon-permutation-study.json");
    let (idx, _, mtime) = cache
        .icon_index
        .get_or_load_candidates(
            "icon-permutation-study.json",
            &candidates,
            parse_icon_index_blocking,
        )
        .await?;
    Some((idx, mtime))
}

fn assemble_icon_studio(
    idx: &CachedIconIndex,
    mtime: &str,
    initial_power: Option<&str>,
    icon_studies: &Value,
    canonical_tile_loops: Option<&CanonicalTileLoops>,
) -> Value {
    let active_power = initial_power
        .filter(|p| idx.by_power.contains_key(*p))
        .or_else(|| idx.by_power.contains_key("lust").then_some("lust"))
        .or_else(|| idx.by_power.keys().next().map(String::as_str))
        .unwrap_or("lust")
        .to_owned();

    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    let power_cands = idx
        .by_power
        .get(&active_power)
        .map_or(&[][..], Vec::as_slice);
    for c in idx.set_referenced.iter().chain(power_cands.iter()) {
        if let Some(id) = c.get("id").and_then(Value::as_str)
            && seen.insert(id.to_owned())
        {
            candidates.push(c.clone());
        }
    }

    json!({
        "permutations": {
            "generatedAt": idx.generated_at,
            "totalCandidates": idx.total_candidates,
            "candidatesPerPower": idx.candidates_per_power,
            "mikeWorkingSelection": idx.mike_working_selection,
            "rankedSets": idx.ranked_sets,
            "loadedPowers": [active_power],
            "candidates": candidates,
        },
        "permutationsMtime": mtime,
        "iconStudies": icon_studies,
        "canonicalTileLoops": canonical_tile_loops,
    })
}

/// `GET /api/icons/studio` (cached via `LabdCache` + `spawn_blocking` cold parse).
pub async fn load_icon_studio_data_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    initial_power: Option<&str>,
) -> Value {
    let icon_audit = load_audience_file_cached(cfg, cache, "icon-system-audit.json")
        .await
        .map(|(v, _, _)| (*v).clone());
    let legibility = load_audience_file_cached(cfg, cache, "visual-legibility-audit.json")
        .await
        .map(|(v, _, _)| (*v).clone());
    let icon_studies = json!({
        "iconAudit": icon_audit,
        "legibilityAudit": legibility,
    });
    let tile_loops = super::deck_tiles::load_canonical_tile_loops_async(cfg).await;

    let Some((idx, mtime)) = load_icon_index_cached(cfg, cache).await else {
        return json!({
            "permutations": null,
            "permutationsMtime": null,
            "iconStudies": icon_studies,
            "canonicalTileLoops": tile_loops.as_deref(),
        });
    };
    assemble_icon_studio(
        &idx,
        &mtime,
        initial_power,
        &icon_studies,
        tile_loops.as_deref(),
    )
}

/// `GET /api/icons/candidates/:power` (returns pre-serialized JSON `Bytes` on cache hit).
pub async fn load_icon_candidates_bytes_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    power: &str,
) -> Bytes {
    if let Some((idx, _)) = load_icon_index_cached(cfg, cache).await
        && let Some(bytes) = idx.by_power_json.get(power)
    {
        return bytes.clone();
    }
    let empty = json!({ "power": power, "candidates": [] });
    Bytes::from(serde_json::to_vec(&empty).unwrap_or_else(|_| b"{}".to_vec()))
}

/// Cached icon summary slice embedded inside `load_overview_audience_summary_cached`.
pub async fn load_overview_icon_summary_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
) -> Option<Value> {
    load_icon_index_cached(cfg, cache)
        .await
        .map(|(idx, _)| idx.overview_summary.clone())
}

/// Synchronous uncached `GET /api/icons/studio` helper.
#[must_use]
pub fn load_icon_studio_data(cfg: &LabdConfig, initial_power: Option<&str>) -> Value {
    let icon_audit = load_audience_file(cfg, "icon-system-audit.json").map(|(v, _, _)| v);
    let legibility = load_audience_file(cfg, "visual-legibility-audit.json").map(|(v, _, _)| v);
    let icon_studies = json!({
        "iconAudit": icon_audit,
        "legibilityAudit": legibility,
    });
    let tile_loops = load_canonical_tile_loops(cfg);
    let Some((perm, _, mtime)) = load_audience_file(cfg, "icon-permutation-study.json") else {
        return json!({
            "permutations": null,
            "permutationsMtime": null,
            "iconStudies": icon_studies,
            "canonicalTileLoops": tile_loops.as_deref(),
        });
    };
    let idx = build_cached_icon_index(&perm);
    assemble_icon_studio(
        &idx,
        &mtime,
        initial_power,
        &icon_studies,
        tile_loops.as_deref(),
    )
}

/// Synchronous uncached `GET /api/icons/candidates/:power` helper.
#[must_use]
pub fn load_icon_candidates_for_power(cfg: &LabdConfig, power: &str) -> Value {
    let candidates = load_audience_file(cfg, "icon-permutation-study.json")
        .and_then(|(perm, _, _)| build_cached_icon_index(&perm).by_power.remove(power))
        .unwrap_or_default();
    json!({
        "power": power,
        "candidates": candidates,
    })
}

/// Synchronous uncached icon summary slice embedded inside `load_overview_audience_summary`.
#[must_use]
pub fn load_overview_icon_summary(cfg: &LabdConfig) -> Option<Value> {
    load_audience_file(cfg, "icon-permutation-study.json")
        .map(|(perm, _, _)| build_cached_icon_index(&perm).overview_summary)
}
