use crate::error::WorkerResult;
use lablife_core::{GameReplay, GeneratedDeck, ModelManifest};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Summary metadata row returned by `GET /api/decks`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredDeckSummary {
    pub seed: String,
    pub spec_hash: String,
    pub max_delta: f64,
    pub power_value_delta: f64,
    pub created_at: String,
}

/// Persisted replay payload returned by `GET /api/replays/:id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredReplayRecord {
    pub id: String,
    pub created_at: String,
    pub replay: GameReplay<Value>,
}

/// Binary model asset delivered from R2 with immutable cache semantics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelAsset {
    pub content_type: String,
    pub sha256: String,
    pub bytes: Vec<u8>,
}

/// Narrow storage boundary for D1-backed deterministic decks.
pub trait DeckStore {
    fn list_decks(&self) -> WorkerResult<Vec<StoredDeckSummary>>;
    fn get_deck(&self, seed: &str, spec_hash: &str) -> WorkerResult<Option<GeneratedDeck>>;
    fn put_deck(&mut self, deck: &GeneratedDeck, created_at: &str) -> WorkerResult<()>;
}

/// Narrow storage boundary for R2-backed neural/statistical model weights.
pub trait ModelStore {
    fn manifest(&self) -> Option<&ModelManifest>;
    fn has_model(&self, r2_key: &str) -> WorkerResult<bool> {
        Ok(self.get_model_bytes(r2_key)?.is_some())
    }
    fn get_model_bytes(&self, r2_key: &str) -> WorkerResult<Option<Vec<u8>>>;
}

/// Narrow storage boundary for D1/R2-backed match replays.
pub trait ReplayStore {
    fn get_replay(&self, id: &str) -> WorkerResult<Option<StoredReplayRecord>>;
    fn put_replay(&mut self, record: StoredReplayRecord) -> WorkerResult<()>;
}

/// Hermetic in-memory store backing native Rust tests and local verification.
#[derive(Debug, Default)]
pub struct InMemoryStore {
    pub decks: BTreeMap<(String, String), (GeneratedDeck, String)>,
    pub models: BTreeMap<String, Vec<u8>>,
    pub manifest: Option<ModelManifest>,
    pub replays: BTreeMap<String, StoredReplayRecord>,
}

impl InMemoryStore {
    #[must_use]
    pub fn with_manifest(manifest: ModelManifest) -> Self {
        Self {
            manifest: Some(manifest),
            ..Self::default()
        }
    }
}

impl DeckStore for InMemoryStore {
    fn list_decks(&self) -> WorkerResult<Vec<StoredDeckSummary>> {
        Ok(self
            .decks
            .values()
            .map(|(d, created_at)| StoredDeckSummary {
                seed: d.seed.clone(),
                spec_hash: d.spec_hash.clone(),
                max_delta: d.config.max_delta,
                power_value_delta: d.power_value_delta,
                created_at: created_at.clone(),
            })
            .collect())
    }

    fn get_deck(&self, seed: &str, spec_hash: &str) -> WorkerResult<Option<GeneratedDeck>> {
        Ok(self
            .decks
            .get(&(seed.to_owned(), spec_hash.to_owned()))
            .map(|(d, _)| d.clone()))
    }

    fn put_deck(&mut self, deck: &GeneratedDeck, created_at: &str) -> WorkerResult<()> {
        self.decks.insert(
            (deck.seed.clone(), deck.spec_hash.clone()),
            (deck.clone(), created_at.to_owned()),
        );
        Ok(())
    }
}

impl ModelStore for InMemoryStore {
    fn manifest(&self) -> Option<&ModelManifest> {
        self.manifest.as_ref()
    }

    fn has_model(&self, r2_key: &str) -> WorkerResult<bool> {
        Ok(self.models.contains_key(r2_key))
    }

    fn get_model_bytes(&self, r2_key: &str) -> WorkerResult<Option<Vec<u8>>> {
        Ok(self.models.get(r2_key).cloned())
    }
}

impl ReplayStore for InMemoryStore {
    fn get_replay(&self, id: &str) -> WorkerResult<Option<StoredReplayRecord>> {
        Ok(self.replays.get(id).cloned())
    }

    fn put_replay(&mut self, record: StoredReplayRecord) -> WorkerResult<()> {
        self.replays.insert(record.id.clone(), record);
        Ok(())
    }
}
