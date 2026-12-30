//! Strict frozen JSON manifest schema for `lablife-solo-az confirm`.

use anyhow::{Context, Result};
use lablife_solo::config::SoloConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

pub const CONFIRM_MANIFEST_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ContrastSpec {
    pub base_id: String,
    pub candidate_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ConfirmManifestEntry {
    pub id: String,
    pub group: String,
    pub notes: String,
    pub config: SoloConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ConfirmManifest {
    pub schema_version: u32,
    pub manifest_id: String,
    pub description: String,
    #[serde(default)]
    pub primary_contrasts: Vec<ContrastSpec>,
    pub entries: Vec<ConfirmManifestEntry>,
}

/// Loads and strictly validates a frozen confirmation manifest from disk.
pub fn load_confirm_manifest(path: &Path) -> Result<(ConfirmManifest, String)> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("read confirm manifest {}", path.display()))?;
    let manifest: ConfirmManifest = serde_json::from_str(&raw)
        .with_context(|| format!("parse confirm manifest {}", path.display()))?;
    validate_confirm_manifest(&manifest)?;
    Ok((manifest, raw))
}

/// Validates schema version, non-empty unique IDs, distinct `config_id`s, zero control configs,
/// valid `SoloConfig` invariants, and valid contrast references.
pub fn validate_confirm_manifest(manifest: &ConfirmManifest) -> Result<()> {
    if manifest.schema_version != CONFIRM_MANIFEST_SCHEMA_VERSION {
        anyhow::bail!(
            "unsupported confirm manifest schema_version {}; expected {CONFIRM_MANIFEST_SCHEMA_VERSION}",
            manifest.schema_version
        );
    }
    if manifest.manifest_id.trim().is_empty() {
        anyhow::bail!("manifest_id must be non-empty");
    }
    if manifest.entries.is_empty() {
        anyhow::bail!("manifest must contain at least one entry");
    }

    let mut seen_ids = HashSet::with_capacity(manifest.entries.len());
    let mut seen_cids = HashSet::with_capacity(manifest.entries.len());
    for entry in &manifest.entries {
        if entry.id.trim().is_empty() {
            anyhow::bail!("manifest entry id must be non-empty");
        }
        if !seen_ids.insert(entry.id.as_str()) {
            anyhow::bail!("duplicate manifest entry id `{}`", entry.id);
        }
        if entry.group.trim().is_empty() {
            anyhow::bail!("manifest entry `{}` has empty group", entry.id);
        }
        if entry.config.is_control {
            anyhow::bail!(
                "manifest entry `{}` must not have is_control=true",
                entry.id
            );
        }
        entry
            .config
            .validate()
            .map_err(|e| anyhow::anyhow!("invalid SoloConfig in entry `{}`: {e}", entry.id))?;
        let cid = entry.config.config_id();
        if !seen_cids.insert(cid.clone()) {
            anyhow::bail!(
                "duplicate SoloConfig config_id `{cid}` at manifest entry `{}`",
                entry.id
            );
        }
    }

    for c in &manifest.primary_contrasts {
        if !seen_ids.contains(c.base_id.as_str()) {
            anyhow::bail!("contrast base_id `{}` not found in entries", c.base_id);
        }
        if !seen_ids.contains(c.candidate_id.as_str()) {
            anyhow::bail!(
                "contrast candidate_id `{}` not found in entries",
                c.candidate_id
            );
        }
        if c.base_id == c.candidate_id {
            anyhow::bail!("contrast `{}` compares entry to itself", c.base_id);
        }
    }

    Ok(())
}
