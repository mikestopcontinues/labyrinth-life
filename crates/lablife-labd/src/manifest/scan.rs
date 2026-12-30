//! Directory scanning, audience filename groups, and helper predicates for manifest discovery
//! and `liveSync` screen fingerprints.

use crate::config::{
    FileStatEntry, LabdConfig, list_json_files, safe_resolve, stat_sqlite_with_wal,
};
use serde_json::Value;
use std::collections::HashSet;

pub const MP_SQLITE_FILENAME: &str = "mp-sweep.sqlite";

pub(crate) const IGNORED_AUDIENCE_FILES: &[&str] = &[
    "user-role-selections-live.json",
    "user-role-selections-live.bak.json",
    "human-role-ratings.bak.json",
    "queued-role-gen-request.json",
    "queued-role-gen-status.json",
];

pub(crate) const ROLE_STUDIO_FILES: &[&str] = &[
    "all-120-roles-deck-audit.json",
    "role-writers-room-32.json",
    "deck-set-gradient-study.json",
    "working-baseline-v1-audit.json",
    "bgg-external-published-decks-backtest.json",
    "longitudinal-5game-fatigue-study.json",
    "role-card-ranking-calibration-study.json",
    "role-category-calibration-study.json",
];

pub(crate) const ROLE_RATE_FILES: &[&str] = &[
    "human-role-calibration-pool.json",
    "human-role-ratings.json",
];

pub(crate) const ICON_STUDIO_FILES: &[&str] = &[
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

pub(crate) const CONVERGENCE_AUDIENCE_FILES: &[&str] = &[
    "bgg-confidence-calibration-study.json",
    "human-2rater-ppi-calibration-study.json",
    "icon-system-audit.json",
    "visual-legibility-audit.json",
    "card-micro-rounding-study.json",
];

pub(crate) const OVERVIEW_AUDIENCE_FILES: &[&str] = &[
    "bgg-cqr-runtime-model.json",
    "bgg-confidence-calibration-study.json",
    "bgg-cohorts.json",
    "avatar-cohorts.json",
    "role-category-calibration-study.json",
    "all-120-roles-deck-audit.json",
    "working-baseline-v1-audit.json",
    "human-role-calibration-pool.json",
    "human-role-ratings.json",
    "icon-permutation-study.json",
    "human-2rater-ppi-calibration-study.json",
    "icon-system-audit.json",
    "visual-legibility-audit.json",
    "card-micro-rounding-study.json",
];

pub(crate) struct ScannedManifestDirs {
    pub root_files: Vec<FileStatEntry>,
    pub audience_files: Vec<(&'static str, FileStatEntry)>,
    pub page_files: Vec<FileStatEntry>,
    pub ablation_files: Vec<FileStatEntry>,
    pub sqlite_stat: Option<(u64, u64, String)>,
}

pub(crate) fn stat_part(prefix: &str, f: &FileStatEntry) -> String {
    format!("{prefix}{}:{}:{}", f.name, f.size, f.mtime_ms)
}

pub(crate) fn resolve_report_section(page: &Value) -> &'static str {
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

pub(crate) fn join_or_empty(parts: &[String]) -> String {
    if parts.is_empty() {
        "empty".to_owned()
    } else {
        parts.join("|")
    }
}

pub(crate) fn scan_manifest_dirs(cfg: &LabdConfig) -> ScannedManifestDirs {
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
    let repo_aud_dir = cfg.repo_audience_dir();
    if repo_aud_dir != drop_aud_dir && repo_aud_dir != cfg.audience_dir {
        audience_files.extend(
            list_json_files(&repo_aud_dir)
                .into_iter()
                .filter(|f| {
                    !ignored.contains(f.name.as_str()) && !f.name.ends_with(".metadata.json")
                })
                .map(|f| ("ra/", f)),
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
