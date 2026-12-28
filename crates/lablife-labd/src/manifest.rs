//! Manifest & dynamic report-page discovery with per-screen change fingerprints for `liveSync`.

use crate::cache::{LabdCache, read_json_value_blocking};
use crate::config::{
    FileStatEntry, LabdConfig, list_json_files, read_json_with_stat, safe_resolve,
    stat_sqlite_with_wal,
};
use crate::solo::{
    SOLO_RULES_REPORT_FILENAME, get_solo_fingerprint, load_solo_rules_report,
    load_solo_rules_report_cached,
};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

pub const MP_SQLITE_FILENAME: &str = "mp-sweep.sqlite";

const IGNORED_AUDIENCE_FILES: &[&str] = &[
    "user-role-selections-live.json",
    "user-role-selections-live.bak.json",
    "human-role-ratings.bak.json",
    "queued-role-gen-request.json",
    "queued-role-gen-status.json",
];

const ROLE_STUDIO_FILES: &[&str] = &[
    "all-120-roles-deck-audit.json",
    "role-writers-room-32.json",
    "deck-set-gradient-study.json",
    "working-baseline-v1-audit.json",
    "bgg-external-published-decks-backtest.json",
    "longitudinal-5game-fatigue-study.json",
    "role-card-ranking-calibration-study.json",
    "role-category-calibration-study.json",
];

const ROLE_RATE_FILES: &[&str] = &[
    "human-role-calibration-pool.json",
    "human-role-ratings.json",
];

const ICON_STUDIO_FILES: &[&str] = &[
    "icon-permutation-study.json",
    "icon-system-audit.json",
    "visual-legibility-audit.json",
];

pub(crate) const FRONTIER_AUDIENCE_FILES: &[&str] = &[
    "bgg-cqr-runtime-model.json",
    "bgg-confidence-calibration-study.json",
    "bgg-cohorts.json",
    "avatar-cohorts.json",
    "role-category-calibration-study.json",
];

const OVERVIEW_AUDIENCE_FILES: &[&str] = &[
    "bgg-cqr-runtime-model.json",
    "all-120-roles-deck-audit.json",
    "working-baseline-v1-audit.json",
    "human-role-calibration-pool.json",
    "human-role-ratings.json",
    "icon-permutation-study.json",
];

fn stat_part(prefix: &str, f: &FileStatEntry) -> String {
    format!("{prefix}{}:{}:{}", f.name, f.size, f.mtime_ms)
}

fn resolve_report_section(page: &Value) -> &'static str {
    if let Some(sec) = page.get("section").and_then(Value::as_str)
        && matches!(sec, "rules" | "audience")
    {
        return if sec == "audience" {
            "audience"
        } else {
            "rules"
        };
    }
    if page.get("owner").and_then(Value::as_str) == Some("audience") {
        return "audience";
    }
    if let Some(slug) = page.get("slug").and_then(Value::as_str)
        && (slug.starts_with("audience-") || slug.starts_with("role-") || slug.starts_with("icon-"))
    {
        return "audience";
    }
    "rules"
}

fn join_or_empty(parts: &[String]) -> String {
    if parts.is_empty() {
        "empty".to_owned()
    } else {
        parts.join("|")
    }
}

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

struct ScannedManifestDirs {
    root_files: Vec<FileStatEntry>,
    audience_files: Vec<(&'static str, FileStatEntry)>,
    page_files: Vec<FileStatEntry>,
    ablation_files: Vec<FileStatEntry>,
    sqlite_stat: Option<(u64, u64, String)>,
}

struct ManifestPreloaded {
    dirs: ScannedManifestDirs,
    manifest_doc: Option<Arc<Value>>,
    page_specs: Vec<(String, Arc<Value>)>,
    solo_report: Option<Value>,
}

fn scan_manifest_dirs(cfg: &LabdConfig) -> ScannedManifestDirs {
    let dir = &cfg.data_dir;
    let ignored: HashSet<&str> = IGNORED_AUDIENCE_FILES.iter().copied().collect();
    let root_files: Vec<FileStatEntry> = list_json_files(dir)
        .into_iter()
        .filter(|f| !f.name.ends_with(".metadata.json"))
        .collect();
    let drop_aud_dir = dir.join("audience");
    let mut audience_files: Vec<(&'static str, FileStatEntry)> = list_json_files(&drop_aud_dir)
        .into_iter()
        .filter(|f| !ignored.contains(f.name.as_str()) && !f.name.ends_with(".metadata.json"))
        .map(|f| ("a/", f))
        .collect();
    if cfg.audience_dir != drop_aud_dir {
        audience_files.extend(
            list_json_files(&cfg.audience_dir)
                .into_iter()
                .filter(|f| {
                    !ignored.contains(f.name.as_str()) && !f.name.ends_with(".metadata.json")
                })
                .map(|f| ("ad/", f)),
        );
    }
    let page_files: Vec<FileStatEntry> = list_json_files(&dir.join("pages"))
        .into_iter()
        .filter(|f| !f.name.ends_with(".metadata.json"))
        .collect();
    let ablation_files: Vec<FileStatEntry> = list_json_files(&dir.join("ablations"))
        .into_iter()
        .filter(|f| !f.name.ends_with(".metadata.json"))
        .collect();
    let sqlite_stat = safe_resolve(dir, MP_SQLITE_FILENAME).and_then(|p| stat_sqlite_with_wal(&p));
    ScannedManifestDirs {
        root_files,
        audience_files,
        page_files,
        ablation_files,
        sqlite_stat,
    }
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
    let roles_parts = pick_aud(ROLE_STUDIO_FILES);
    let role_rate_parts = pick_aud(ROLE_RATE_FILES);
    let icons_parts = pick_aud(ICON_STUDIO_FILES);
    let mut manifest_parts = pick_root(&["manifest.json", SOLO_RULES_REPORT_FILENAME]);
    manifest_parts.extend(page_files.iter().map(|f| stat_part("p/", f)));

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
            "solo": get_solo_fingerprint(cfg),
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
    let dir = &cfg.data_dir;
    let dirs = scan_manifest_dirs(cfg);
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
    assemble_manifest(
        cfg,
        has_cqr_model,
        ManifestPreloaded {
            dirs,
            manifest_doc,
            page_specs,
            solo_report,
        },
    )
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
