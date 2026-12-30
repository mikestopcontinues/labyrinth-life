//! Strict frozen JSON manifest schema for `lablife-solo-az confirm`.

use anyhow::{Context, Result};
use lablife_solo::config::SoloConfig;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub const CONFIRM_MANIFEST_SCHEMA_VERSION: u32 = 1;

/// Explicit statistical pairing mode required on every contrast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ContrastPairing {
    /// Same-archetype contrast sharing exact board deals and action RNG streams (`McNemar` + paired bootstrap).
    Paired,
    /// Independent cross-mode contrast with separate deal streams (two-proportion z-test + independent bootstrap).
    Unpaired,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ContrastSpec {
    pub base_id: String,
    pub candidate_id: String,
    pub pairing: ContrastPairing,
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

    let mut seen_ids = HashMap::with_capacity(manifest.entries.len());
    let mut seen_cids = HashSet::with_capacity(manifest.entries.len());
    for entry in &manifest.entries {
        if entry.id.trim().is_empty() {
            anyhow::bail!("manifest entry id must be non-empty");
        }
        if seen_ids
            .insert(entry.id.as_str(), entry.config.archetype.key())
            .is_some()
        {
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
        let Some(&base_arch) = seen_ids.get(c.base_id.as_str()) else {
            anyhow::bail!("contrast base_id `{}` not found in entries", c.base_id);
        };
        let Some(&cand_arch) = seen_ids.get(c.candidate_id.as_str()) else {
            anyhow::bail!(
                "contrast candidate_id `{}` not found in entries",
                c.candidate_id
            );
        };
        if c.base_id == c.candidate_id {
            anyhow::bail!("contrast `{}` compares entry to itself", c.base_id);
        }
        if c.pairing == ContrastPairing::Paired && base_arch != cand_arch {
            anyhow::bail!(
                "paired contrast `{}` ({base_arch}) vs `{}` ({cand_arch}) crosses archetypes; mark as `unpaired`",
                c.base_id,
                c.candidate_id
            );
        }
    }

    Ok(())
}

fn canonical_or_self(path: &Path) -> std::path::PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Validates `--games`, fresh non-overlapping `--seed-namespace`, and isolated `--out-dir`
/// (rejecting the default live data directory and any directory containing live `solo-bayes` files).
pub fn validate_confirm_args(args: &super::runner::ConfirmArgs) -> Result<()> {
    if args.games == 0 {
        anyhow::bail!("--games must be > 0");
    }
    let ns = args.seed_namespace.trim();
    if ns.is_empty() {
        anyhow::bail!("--seed-namespace must be non-empty");
    }
    for forbidden in ["solo-bayes-high", "solo-bayes-screen", "p15", "p2"] {
        if ns == forbidden || ns.starts_with(&format!("{forbidden}-")) {
            anyhow::bail!(
                "--seed-namespace `{ns}` overlaps historical/discovery namespace `{forbidden}`"
            );
        }
    }
    let out_str = args.out_dir.to_string_lossy();
    if out_str.ends_with("solo-bayes.sqlite") {
        anyhow::bail!("--out-dir must be an isolated directory, not solo-bayes.sqlite");
    }
    let default_data_dir = lablife_store::io::resolve_default_data_dir();
    if canonical_or_self(&args.out_dir) == canonical_or_self(&default_data_dir) {
        anyhow::bail!(
            "refusing to write confirm outputs into shared live data dir {}",
            default_data_dir.display()
        );
    }
    for sentinel in ["solo-bayes.sqlite", "solo-bayes-status.json"] {
        if args.out_dir.join(sentinel).exists() {
            anyhow::bail!(
                "refusing to write confirm outputs into directory containing live `{sentinel}`: {}",
                args.out_dir.display()
            );
        }
    }
    Ok(())
}
