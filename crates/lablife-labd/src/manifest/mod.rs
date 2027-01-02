//! Manifest & dynamic report-page discovery with per-screen change fingerprints for `liveSync`.

mod scan;

use crate::cache::{LabdCache, read_json_value_blocking};
use crate::config::{FileStatEntry, LabdConfig, read_json_with_stat, safe_resolve};
use crate::solo::{
    SOLO_RULES_REPORT_FILENAME, get_solo_fingerprint_with_auto_sync, load_solo_rules_report,
    load_solo_rules_report_cached,
};
pub use scan::MP_SQLITE_FILENAME;
pub(crate) use scan::{CONVERGENCE_AUDIENCE_FILES, FRONTIER_AUDIENCE_FILES};
use scan::{
    ICON_STUDIO_FILES, OVERVIEW_AUDIENCE_FILES, ROLE_RATE_FILES, ROLE_STUDIO_FILES,
    ScannedManifestDirs, join_or_empty, resolve_report_section, scan_manifest_dirs, stat_part,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

fn insert_page(
    pages_order: &mut Vec<String>,
    pages_map: &mut BTreeMap<String, Value>,
    slug: String,
    val: Value,
) {
    if !pages_map.contains_key(&slug) {
        pages_order.push(slug.clone());
    }
    pages_map.insert(slug, val);
}

struct ManifestPreloaded {
    dirs: ScannedManifestDirs,
    manifest_doc: Option<Arc<Value>>,
    page_specs: Vec<(String, Arc<Value>)>,
    solo_report: Option<Value>,
    auto_sync_fp: Option<String>,
}

fn assemble_manifest(cfg: &LabdConfig, has_cqr_model: bool, pre: ManifestPreloaded) -> Value {
    let dir = &cfg.data_dir;
    let ManifestPreloaded {
        dirs:
            ScannedManifestDirs {
                root_files,
                audience_files,
                page_files,
                ablation_files,
                sqlite_stat,
            },
        manifest_doc,
        page_specs,
        solo_report,
        auto_sync_fp,
    } = pre;

    let root_by_name: BTreeMap<&str, &FileStatEntry> =
        root_files.iter().map(|f| (f.name.as_str(), f)).collect();

    let mut datasets_map: BTreeMap<String, Value> = BTreeMap::new();
    if let Some(ref mdoc) = manifest_doc
        && let Some(arr) = mdoc.get("datasets").and_then(Value::as_array)
    {
        for item in arr {
            if let Some(file) = item.get("file").and_then(Value::as_str) {
                let mut obj = item.as_object().cloned().unwrap_or_default();
                let fi = root_by_name.get(file);
                obj.insert(
                    "size".to_owned(),
                    fi.map_or(Value::Null, |f| Value::from(f.size)),
                );
                let mtime = fi
                    .map(|f| Value::from(f.mtime_iso.clone()))
                    .or_else(|| item.get("updatedAt").cloned())
                    .unwrap_or(Value::Null);
                obj.insert("mtimeIso".to_owned(), mtime);
                datasets_map.insert(file.to_owned(), Value::Object(obj));
            }
        }
    }

    for fi in &root_files {
        if fi.name == "manifest.json" || datasets_map.contains_key(&fi.name) {
            continue;
        }
        let is_joint = fi.name == "v7-joint-rules-audience.json";
        let is_loops = fi.name == "loops.json";
        let stem = fi.name.trim_end_matches(".json");
        let title = if is_joint {
            "v7 Joint Rules × BGG Audience Matrix".to_owned()
        } else if is_loops {
            "Discovery Loops Chronicle".to_owned()
        } else {
            stem.replace('-', " ")
        };
        datasets_map.insert(
            fi.name.clone(),
            json!({
                "id": stem,
                "file": fi.name,
                "title": title,
                "owner": if is_joint || is_loops { "rules" } else { "peer" },
                "kind": if is_joint { "joint-matrix" } else if is_loops { "loops" } else { "dataset" },
                "description": if is_joint {
                    "3,385 exact CRN configs scored by AlphaZero v7 and BGG telemetryBridge."
                } else if is_loops {
                    "Loop-by-loop baseline discoveries and queued next hypotheses."
                } else {
                    "Auto-discovered JSON dataset in lablife data dir."
                },
                "size": fi.size,
                "mtimeIso": fi.mtime_iso,
            }),
        );
    }

    if let Some((size, _, ref mtime_iso)) = sqlite_stat
        && !datasets_map.contains_key(MP_SQLITE_FILENAME)
    {
        datasets_map.insert(
            MP_SQLITE_FILENAME.to_owned(),
            json!({
                "id": "mp-sweep-sqlite",
                "file": MP_SQLITE_FILENAME,
                "title": "Live Bayesian SQLite Store (WAL)",
                "owner": "rules",
                "kind": "joint-matrix",
                "description": "Live WAL SQLite store with measured configs, target curves, and ridge models.",
                "size": size,
                "mtimeIso": mtime_iso,
            }),
        );
    }

    let mut pages_order: Vec<String> = Vec::new();
    let mut pages_map: BTreeMap<String, Value> = BTreeMap::new();

    if let Some(ref mdoc) = manifest_doc
        && let Some(arr) = mdoc.get("pages").and_then(Value::as_array)
    {
        for p in arr {
            if p.get("supersededBy").and_then(Value::as_str).is_some() {
                continue;
            }
            if let Some(slug) = p.get("slug").and_then(Value::as_str) {
                let mut obj = p.as_object().cloned().unwrap_or_default();
                obj.insert("section".to_owned(), Value::from(resolve_report_section(p)));
                insert_page(
                    &mut pages_order,
                    &mut pages_map,
                    slug.to_owned(),
                    Value::Object(obj),
                );
            }
        }
    }

    for (pf_name, spec) in page_specs {
        let slug_key = pf_name.trim_end_matches(".json").to_owned();
        if pages_map.contains_key(&slug_key)
            || spec.get("supersededBy").and_then(Value::as_str).is_some()
        {
            continue;
        }
        let slug = spec
            .get("slug")
            .and_then(Value::as_str)
            .unwrap_or(&slug_key)
            .to_owned();
        let mut obj = Map::new();
        obj.insert("slug".to_owned(), Value::from(slug.clone()));
        obj.insert(
            "title".to_owned(),
            spec.get("title")
                .cloned()
                .unwrap_or_else(|| Value::from(slug.clone())),
        );
        obj.insert(
            "section".to_owned(),
            Value::from(resolve_report_section(&spec)),
        );
        if let Some(sub) = spec.get("subsection") {
            obj.insert("subsection".to_owned(), sub.clone());
        }
        if let Some(owner) = spec.get("owner") {
            obj.insert("owner".to_owned(), owner.clone());
        }
        if let Some(summary) = spec.get("summary").or_else(|| spec.get("lead")) {
            obj.insert("summary".to_owned(), summary.clone());
        }
        if let Some(generated_at) = spec.get("generatedAt").or_else(|| spec.get("updatedAt")) {
            obj.insert("generatedAt".to_owned(), generated_at.clone());
        }
        obj.insert(
            "specFile".to_owned(),
            Value::from(format!("pages/{pf_name}")),
        );
        insert_page(&mut pages_order, &mut pages_map, slug, Value::Object(obj));
    }

    let has_cal = has_cqr_model
        || audience_files
            .iter()
            .any(|(_, f)| FRONTIER_AUDIENCE_FILES.contains(&f.name.as_str()));
    if has_cal && !pages_map.contains_key("audience-calibration") {
        insert_page(
            &mut pages_order,
            &mut pages_map,
            "audience-calibration".to_owned(),
            json!({
                "slug": "audience-calibration",
                "title": "Audience Calibration & Market Comparables",
                "section": "rules",
                "owner": "audience",
            }),
        );
    }

    if let Some(solo_report) = solo_report
        && !pages_map.contains_key("solo-rules")
    {
        let title = solo_report
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Solo Rules Report");
        let mut obj = json!({
            "slug": "solo-rules",
            "title": title,
            "section": "rules",
            "owner": "rules",
        });
        if let Some(upd) = solo_report
            .get("updatedAt")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            && let Some(m) = obj.as_object_mut()
        {
            m.insert("generatedAt".to_owned(), Value::from(upd));
        }
        insert_page(
            &mut pages_order,
            &mut pages_map,
            "solo-rules".to_owned(),
            obj,
        );
    }

    let sqlite_part = sqlite_stat
        .as_ref()
        .map(|(sz, ms, _)| format!("{MP_SQLITE_FILENAME}:{sz}:{ms}"));

    let pick_root = |names: &[&str]| -> Vec<String> {
        root_files
            .iter()
            .filter(|f| names.contains(&f.name.as_str()))
            .map(|f| stat_part("", f))
            .collect()
    };
    let pick_aud = |names: &[&str]| -> Vec<String> {
        audience_files
            .iter()
            .filter(|(_, f)| names.contains(&f.name.as_str()))
            .map(|(prefix, f)| stat_part(prefix, f))
            .collect()
    };

    let mut overview_parts = Vec::new();
    let mut rules_parts = Vec::new();
    let mut progress_parts = Vec::new();
    if let Some(ref sp) = sqlite_part {
        overview_parts.push(sp.clone());
        rules_parts.push(sp.clone());
        progress_parts.push(sp.clone());
    }
    overview_parts.extend(pick_root(&[
        "v7-joint-rules-audience.json",
        "sweep-status.json",
        "sweep-config.json",
        "priority-requests.json",
        "manifest.json",
        SOLO_RULES_REPORT_FILENAME,
    ]));
    overview_parts.extend(pick_aud(OVERVIEW_AUDIENCE_FILES));
    overview_parts.extend(page_files.iter().map(|f| stat_part("p/", f)));
    let solo_stamps = crate::api::convergence::probe_solo_stamps(cfg);
    let mut solo_conv_parts = Vec::new();
    let mut push_solo_stamp =
        |label: &str, opt: &Option<(std::path::PathBuf, crate::cache::FileStamp)>| {
            if let Some((path, st)) = opt {
                solo_conv_parts.push(format!(
                    "{label}:{}:{}:{}:{}:{}",
                    path.display(),
                    st.len,
                    st.inode.ino,
                    st.mtime_sec,
                    st.mtime_nsec
                ));
            }
        };
    push_solo_stamp("solo-confirm", &solo_stamps.confirm_summary);
    push_solo_stamp("solo-confirm-ps", &solo_stamps.confirm_per_seed);
    push_solo_stamp("solo-bayes", &solo_stamps.bayes_status);
    overview_parts.extend(solo_conv_parts.iter().cloned());

    rules_parts.extend(pick_root(&[
        "v7-joint-rules-audience.json",
        "sweep-status.json",
        "priority-requests.json",
    ]));
    rules_parts.extend(pick_aud(&["bgg-cqr-runtime-model.json"]));

    progress_parts.extend(pick_root(&[
        "loops.json",
        "sweep-status.json",
        "sweep-config.json",
    ]));

    let ablations_parts: Vec<String> = ablation_files.iter().map(|f| stat_part("ab/", f)).collect();
    let mut roles_parts = pick_aud(ROLE_STUDIO_FILES);
    let mut role_rate_parts = pick_aud(ROLE_RATE_FILES);
    let mut icons_parts = pick_aud(ICON_STUDIO_FILES);
    if let Some((path, st)) = crate::api::deck_tiles::stat_canonical_tile_loops(cfg) {
        let base_part = format!(
            "base-roles:{}:{}:{}:{}:{}",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("base.json"),
            st.len,
            st.inode.ino,
            st.mtime_sec,
            st.mtime_nsec
        );
        overview_parts.push(base_part.clone());
        roles_parts.push(base_part.clone());
        role_rate_parts.push(base_part.clone());
        icons_parts.push(base_part);
    }
    let mut manifest_parts = pick_root(&["manifest.json", SOLO_RULES_REPORT_FILENAME]);
    manifest_parts.extend(page_files.iter().map(|f| stat_part("p/", f)));
    manifest_parts.extend(pick_aud(FRONTIER_AUDIENCE_FILES));

    let mut all_fp = Vec::new();
    all_fp.extend(root_files.iter().map(|f| stat_part("", f)));
    if let Some(ref sp) = sqlite_part {
        all_fp.push(sp.clone());
    }
    all_fp.extend(
        audience_files
            .iter()
            .map(|(prefix, f)| stat_part(prefix, f)),
    );
    all_fp.extend(ablation_files.iter().map(|f| stat_part("ab/", f)));
    all_fp.extend(page_files.iter().map(|f| stat_part("p/", f)));
    all_fp.extend(solo_conv_parts);

    let mut mtimes: Vec<String> = Vec::new();
    mtimes.extend(root_files.iter().map(|f| f.mtime_iso.clone()));
    if let Some((_, _, ref iso)) = sqlite_stat {
        mtimes.push(iso.clone());
    }
    mtimes.extend(audience_files.iter().map(|(_, f)| f.mtime_iso.clone()));
    mtimes.extend(ablation_files.iter().map(|f| f.mtime_iso.clone()));
    mtimes.extend(page_files.iter().map(|f| f.mtime_iso.clone()));
    mtimes.sort();
    let latest_mtime = mtimes.pop();

    let updated_at = manifest_doc
        .as_ref()
        .and_then(|doc| {
            doc.get("updatedAt")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
        .or(latest_mtime);

    let pages: Vec<Value> = pages_order
        .into_iter()
        .filter_map(|slug| pages_map.remove(&slug))
        .collect();
    let datasets: Vec<Value> = datasets_map.into_values().collect();

    json!({
        "dataDir": dir.display().to_string(),
        "fingerprint": join_or_empty(&all_fp),
        "screens": {
            "overview": join_or_empty(&overview_parts),
            "rules": join_or_empty(&rules_parts),
            "progress": join_or_empty(&progress_parts),
            "ablations": join_or_empty(&ablations_parts),
            "solo": get_solo_fingerprint_with_auto_sync(cfg, auto_sync_fp.as_deref()),
            "roles": join_or_empty(&roles_parts),
            "roleRate": join_or_empty(&role_rate_parts),
            "icons": join_or_empty(&icons_parts),
            "manifest": join_or_empty(&manifest_parts),
        },
        "updatedAt": updated_at,
        "datasets": datasets,
        "pages": pages,
        "hasManifestFile": manifest_doc.is_some(),
    })
}

/// Builds `ResolvedManifest` backed by `LabdCache` (`manifest.json`, `pages/*.json`, and
/// `solo-rules-report.json` are stat-cached).
pub async fn load_manifest_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    has_cqr_model: bool,
) -> Value {
    load_manifest_cached_with_auto_sync(cfg, cache, has_cqr_model, None).await
}

/// Builds `ResolvedManifest` including coarse auto-sync health and `lastSyncedAt` in `screens.solo`.
pub async fn load_manifest_cached_with_auto_sync(
    cfg: &LabdConfig,
    cache: &LabdCache,
    has_cqr_model: bool,
    auto_sync_fp: Option<String>,
) -> Value {
    let cfg_scan = cfg.clone();
    let dirs = tokio::task::spawn_blocking(move || scan_manifest_dirs(&cfg_scan))
        .await
        .unwrap_or_else(|_| scan_manifest_dirs(cfg));
    let dir = &cfg.data_dir;
    let manifest_doc = match safe_resolve(dir, "manifest.json") {
        Some(p) => cache
            .json_files
            .get_or_load_path(&p, read_json_value_blocking)
            .await
            .map(|(v, _)| v),
        None => None,
    };
    let pages_dir = dir.join("pages");
    let mut page_specs = Vec::with_capacity(dirs.page_files.len());
    for pf in &dirs.page_files {
        if let Some(full) = safe_resolve(&pages_dir, &pf.name)
            && let Some((spec, _)) = cache
                .json_files
                .get_or_load_path(&full, read_json_value_blocking)
                .await
        {
            page_specs.push((pf.name.clone(), spec));
        }
    }
    let solo_report = load_solo_rules_report_cached(cfg, cache).await;
    let cfg_asm = cfg.clone();
    tokio::task::spawn_blocking(move || {
        assemble_manifest(
            &cfg_asm,
            has_cqr_model,
            ManifestPreloaded {
                dirs,
                manifest_doc,
                page_specs,
                solo_report,
                auto_sync_fp,
            },
        )
    })
    .await
    .unwrap_or_else(|_| json!({}))
}

/// Builds the exact `ResolvedManifest` JSON payload consumed by `GET /api/manifest` and `liveSync`.
#[must_use]
pub fn load_manifest(cfg: &LabdConfig, has_cqr_model: bool) -> Value {
    let dir = &cfg.data_dir;
    let dirs = scan_manifest_dirs(cfg);
    let manifest_doc = safe_resolve(dir, "manifest.json")
        .and_then(|p| read_json_with_stat(&p))
        .map(|(v, _, _)| Arc::new(v));
    let pages_dir = dir.join("pages");
    let page_specs = dirs
        .page_files
        .iter()
        .filter_map(|pf| {
            let full = safe_resolve(&pages_dir, &pf.name)?;
            let (spec, _, _) = read_json_with_stat(&full)?;
            Some((pf.name.clone(), Arc::new(spec)))
        })
        .collect();
    let solo_report = load_solo_rules_report(cfg);
    assemble_manifest(
        cfg,
        has_cqr_model,
        ManifestPreloaded {
            dirs,
            manifest_doc,
            page_specs,
            solo_report,
            auto_sync_fp: None,
        },
    )
}

/// Loads one dynamic report page JSON spec by URL slug (`^[a-z0-9-]+$`) using `LabdCache`.
pub async fn load_dynamic_page_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    slug: &str,
    has_cqr_model: bool,
) -> Option<Value> {
    if slug.is_empty() || !slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    let manifest = load_manifest_cached(cfg, cache, has_cqr_model).await;
    let rel_file = manifest
        .get("pages")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|p| p.get("slug").and_then(Value::as_str) == Some(slug))
                .and_then(|p| p.get("specFile").and_then(Value::as_str))
        })
        .map_or_else(|| format!("pages/{slug}.json"), ToOwned::to_owned);
    let full = safe_resolve(&cfg.data_dir, &rel_file)?;
    cache
        .json_files
        .get_or_load_path(&full, read_json_value_blocking)
        .await
        .map(|(v, _)| (*v).clone())
}

/// Loads one dynamic report page JSON spec by URL slug (`^[a-z0-9-]+$`).
#[must_use]
pub fn load_dynamic_page(cfg: &LabdConfig, slug: &str, has_cqr_model: bool) -> Option<Value> {
    if slug.is_empty() || !slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    let manifest = load_manifest(cfg, has_cqr_model);
    let rel_file = manifest
        .get("pages")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|p| p.get("slug").and_then(Value::as_str) == Some(slug))
                .and_then(|p| p.get("specFile").and_then(Value::as_str))
        })
        .map_or_else(|| format!("pages/{slug}.json"), ToOwned::to_owned);
    let full = safe_resolve(&cfg.data_dir, &rel_file)?;
    read_json_with_stat(&full).map(|(v, _, _)| v)
}
