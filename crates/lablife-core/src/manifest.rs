use crate::id::ModelId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ManifestError {
    #[cfg(feature = "manifest")]
    #[error("failed to parse model manifest TOML: {0}")]
    Parse(#[from] toml::de::Error),

    #[error("failed to parse model manifest JSON: {0}")]
    ParseJson(#[from] serde_json::Error),

    #[error("unsupported manifest schema_version {found} (expected {expected})")]
    UnsupportedVersion { found: u32, expected: u32 },

    #[error("model '{id}' missing valid 64-char hex sha256: '{sha256}'")]
    InvalidSha256 { id: ModelId, sha256: String },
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

#[derive(Deserialize)]
struct RawModelManifest {
    schema_version: u32,
    models: BTreeMap<ModelId, ModelEntry>,
}

impl TryFrom<RawModelManifest> for ModelManifest {
    type Error = ManifestError;

    fn try_from(raw: RawModelManifest) -> Result<Self, Self::Error> {
        let manifest = Self {
            schema_version: raw.schema_version,
            models: raw.models,
        };
        manifest.validate()?;
        Ok(manifest)
    }
}

/// Typed representation of `data/models/manifest.toml` (single source of truth for artifacts).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawModelManifest")]
pub struct ModelManifest {
    pub schema_version: u32,
    pub models: BTreeMap<ModelId, ModelEntry>,
}

impl ModelManifest {
    pub const CURRENT_VERSION: u32 = 1;

    /// Validates `schema_version` and 64-char hex SHA-256 digests on every entry.
    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.schema_version != Self::CURRENT_VERSION {
            return Err(ManifestError::UnsupportedVersion {
                found: self.schema_version,
                expected: Self::CURRENT_VERSION,
            });
        }
        for (id, entry) in &self.models {
            let valid_hex =
                entry.sha256.len() == 64 && entry.sha256.bytes().all(|b| b.is_ascii_hexdigit());
            if !valid_hex {
                return Err(ManifestError::InvalidSha256 {
                    id: id.clone(),
                    sha256: entry.sha256.clone(),
                });
            }
        }
        Ok(())
    }

    #[cfg(feature = "manifest")]
    pub fn from_toml_str(src: &str) -> Result<Self, ManifestError> {
        let raw: RawModelManifest = toml::from_str(src)?;
        Self::try_from(raw)
    }

    pub fn from_json_str(src: &str) -> Result<Self, ManifestError> {
        let raw: RawModelManifest = serde_json::from_str(src)?;
        Self::try_from(raw)
    }

    pub fn get(&self, id: &str) -> Option<&ModelEntry> {
        self.models.get(id)
    }

    pub fn get_id(&self, id: &ModelId) -> Option<&ModelEntry> {
        self.models.get(id)
    }
}
