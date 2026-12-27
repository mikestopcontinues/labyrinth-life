use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ManifestError {
    #[error("failed to parse model manifest TOML: {0}")]
    Parse(#[from] toml::de::Error),

    #[error("unsupported manifest schema_version {found} (expected {expected})")]
    UnsupportedVersion { found: u32, expected: u32 },

    #[error("model '{id}' missing valid 64-char hex sha256: '{sha256}'")]
    InvalidSha256 { id: String, sha256: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModelPillar {
    Player,
    Evaluator,
    Surrogate,
    Jury,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModelStatus {
    Active,
    Fixture,
    Deprecated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelEntry {
    pub pillar: ModelPillar,
    pub family: String,
    pub format: String,
    pub status: ModelStatus,
    pub path: String,
    pub sha256: String,
    #[serde(default)]
    pub r2_url: Option<String>,
    #[serde(default)]
    pub feature_spec_hash: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

/// Typed representation of `data/models/manifest.toml` (single source of truth for artifacts).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelManifest {
    pub schema_version: u32,
    pub models: BTreeMap<String, ModelEntry>,
}

impl ModelManifest {
    pub const CURRENT_VERSION: u32 = 1;

    pub fn from_toml_str(src: &str) -> Result<Self, ManifestError> {
        let parsed: Self = toml::from_str(src)?;
        if parsed.schema_version != Self::CURRENT_VERSION {
            return Err(ManifestError::UnsupportedVersion {
                found: parsed.schema_version,
                expected: Self::CURRENT_VERSION,
            });
        }
        for (id, entry) in &parsed.models {
            let valid_hex = entry.sha256.len() == 64
                && entry.sha256.bytes().all(|b| b.is_ascii_hexdigit());
            if !valid_hex {
                return Err(ManifestError::InvalidSha256 {
                    id: id.clone(),
                    sha256: entry.sha256.clone(),
                });
            }
        }
        Ok(parsed)
    }

    pub fn get(&self, id: &str) -> Option<&ModelEntry> {
        self.models.get(id)
    }
}
