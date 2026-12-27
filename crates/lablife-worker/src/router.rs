use crate::error::{WorkerError, WorkerResult};
use crate::store::{DeckStore, ModelStore, ReplayStore, StoredReplayRecord};
use lablife_core::{
    DeckGenerationConfig, DeckSpec, GameReplay, GeneratedDeck, ModelManifest, ModelPillar,
    ModelStatus, Power, RULESET_SCHEMA_VERSION, RoleCandidate, RulesetSpec, Seed,
    WireRulesetConfig, compute_spec_hash, fnv1a_64_bytes, generate_deck,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const BASE_ROLES_JSON: &str = include_str!("../../../data/roles/base.json");
const MODEL_MANIFEST_TOML: &str = include_str!("../../../data/models/manifest.toml");

#[derive(Deserialize)]
struct BaseRolesFile {
    roles: Vec<RoleCandidate>,
}

/// Public metadata summary returned by `GET /api/models` and `resolve_canonical_model`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelManifestEntry {
    pub id: String,
    pub pillar: ModelPillar,
    pub family: String,
    pub format: String,
    pub status: ModelStatus,
    pub r2_key: String,
    pub sha256: String,
}

/// Parses the compile-time embedded `data/models/manifest.toml`.
pub fn canonical_model_manifest() -> WorkerResult<ModelManifest> {
    ModelManifest::from_toml_str(MODEL_MANIFEST_TOML)
        .map_err(|e| WorkerError::Storage(format!("invalid embedded model manifest: {e}")))
}

/// Lists all registered models from `data/models/manifest.toml`.
pub fn list_canonical_models() -> WorkerResult<Vec<ModelManifestEntry>> {
    let manifest = canonical_model_manifest()?;
    Ok(manifest
        .models
        .into_iter()
        .map(|(id, entry)| ModelManifestEntry {
            id,
            pillar: entry.pillar,
            family: entry.family,
            format: entry.format,
            status: entry.status,
            r2_key: entry.path,
            sha256: entry.sha256,
        })
        .collect())
}

/// Resolves a single model ID against `data/models/manifest.toml` (rejecting traversal/empty IDs).
pub fn resolve_canonical_model(model_id: &str) -> WorkerResult<ModelManifestEntry> {
    if model_id.is_empty() || model_id.contains('/') || model_id.contains("..") {
        return Err(WorkerError::BadRequest("invalid model id".to_owned()));
    }
    let manifest = canonical_model_manifest()?;
    let entry = manifest
        .get(model_id)
        .ok_or_else(|| WorkerError::NotFound(format!("unknown model '{model_id}'")))?;
    Ok(ModelManifestEntry {
        id: model_id.to_owned(),
        pillar: entry.pillar,
        family: entry.family.clone(),
        format: entry.format.clone(),
        status: entry.status,
        r2_key: entry.path.clone(),
        sha256: entry.sha256.clone(),
    })
}

/// Builds the canonical `DeckSpec` from `data/roles/base.json` and `Power::ALL`.
pub fn canonical_deck_spec(seed_raw: &str) -> WorkerResult<DeckSpec> {
    let seed = Seed::new(seed_raw).map_err(|e| WorkerError::BadRequest(e.to_string()))?;
    let parsed: BaseRolesFile = serde_json::from_str(BASE_ROLES_JSON)?;
    let powers: Vec<String> = Power::ALL.iter().map(|p| p.id().to_owned()).collect();
    Ok(DeckSpec {
        seed: seed.as_str().to_owned(),
        powers,
        role_pool: parsed.roles,
        config: DeckGenerationConfig::default(),
    })
}

fn deck_with_source(deck: &GeneratedDeck, source: &str) -> WorkerResult<Value> {
    let mut val = serde_json::to_value(deck)?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert("source".to_owned(), json!(source));
    }
    Ok(val)
}

/// Maximum accepted replay JSON body size (256 KiB).
pub const MAX_REPLAY_BYTES: usize = 256 * 1024;

/// Accepts either canonical nested `RulesetSpec` or Playtest's camelCase `WireRulesetConfig`,
/// normalizing and validating both into an algebraic `RulesetSpec`.
#[derive(Deserialize)]
#[serde(untagged)]
enum ReplayRulesetWire {
    Spec(RulesetSpec),
    WireConfig(Box<WireRulesetConfig>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IncomingGameReplay {
    ruleset_schema_version: u32,
    seed: Seed,
    player_count: u8,
    target_points: i16,
    ruleset: ReplayRulesetWire,
    actions: Vec<Value>,
}

/// Pure Sans-I/O HTTP request descriptor.
#[derive(Debug, Clone)]
pub struct WorkerRequest {
    pub method: String,
    pub path: String,
    pub body: Vec<u8>,
    pub now_iso: String,
}

/// Pure Sans-I/O HTTP response descriptor.
#[derive(Debug, Clone)]
pub struct WorkerResponse {
    pub status: u16,
    pub content_type: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl WorkerResponse {
    #[must_use]
    pub fn json(status: u16, value: &Value) -> Self {
        let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
        Self {
            status,
            content_type: "application/json; charset=utf-8".to_owned(),
            headers: BTreeMap::new(),
            body,
        }
    }

    #[must_use]
    pub fn from_error(err: &WorkerError) -> Self {
        Self::json(err.status_code(), &json!({ "error": err.to_string() }))
    }
}

/// Builds a deterministic canonical deck spec + generated deck for `seed`.
pub fn build_canonical_deck_for_seed(seed_raw: &str) -> WorkerResult<GeneratedDeck> {
    let spec = canonical_deck_spec(seed_raw)?;
    generate_deck(&spec).map_err(WorkerError::BadRequest)
}

/// Validates and canonicalizes a serialized `GameReplay` JSON payload (accepting either nested
/// `RulesetSpec` or Playtest `WireRulesetConfig`), returning `(id, canonical_replay, canonical_json)`.
pub fn validate_replay_payload(body: &[u8]) -> WorkerResult<(String, GameReplay<Value>, String)> {
    if body.len() > MAX_REPLAY_BYTES {
        return Err(WorkerError::PayloadTooLarge(format!(
            "replay exceeds {MAX_REPLAY_BYTES} bytes"
        )));
    }
    let incoming: IncomingGameReplay = serde_json::from_slice(body)
        .map_err(|e| WorkerError::BadRequest(format!("invalid GameReplay JSON: {e}")))?;
    let seed = Seed::new(incoming.seed.into_inner())
        .map_err(|e| WorkerError::BadRequest(e.to_string()))?;
    let ruleset = match incoming.ruleset {
        ReplayRulesetWire::Spec(spec) => RulesetSpec::try_from_config(&spec.to_config())
            .map_err(|e| WorkerError::BadRequest(e.to_string()))?,
        ReplayRulesetWire::WireConfig(wire) => RulesetSpec::try_from_config(&wire.to_core())
            .map_err(|e| WorkerError::BadRequest(e.to_string()))?,
    };
    let replay = GameReplay {
        ruleset_schema_version: incoming.ruleset_schema_version,
        seed,
        player_count: incoming.player_count,
        target_points: incoming.target_points,
        ruleset,
        actions: incoming.actions,
    };
    replay
        .validate()
        .map_err(|e| WorkerError::BadRequest(e.to_string()))?;
    let canonical_json = serde_json::to_string(&replay)?;
    let hash = fnv1a_64_bytes(canonical_json.as_bytes());
    let id = format!("rpl-{hash:016x}");
    Ok((id, replay, canonical_json))
}

fn dispatch<S>(req: &WorkerRequest, store: &mut S) -> WorkerResult<WorkerResponse>
where
    S: DeckStore + ModelStore + ReplayStore,
{
    let method = req.method.as_str();
    let path = req.path.trim_end_matches('/');

    if path == "/api/health" {
        if method != "GET" {
            return Err(WorkerError::MethodNotAllowed(method.to_owned()));
        }
        return Ok(WorkerResponse::json(
            200,
            &json!({
                "ok": true,
                "service": "lablife-worker",
                "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
            }),
        ));
    }

    if path == "/api/decks" {
        if method != "GET" {
            return Err(WorkerError::MethodNotAllowed(method.to_owned()));
        }
        let decks = store.list_decks()?;
        return Ok(WorkerResponse::json(200, &json!({ "decks": decks })));
    }

    if let Some(raw_seed) = path.strip_prefix("/api/decks/") {
        if method != "GET" {
            return Err(WorkerError::MethodNotAllowed(method.to_owned()));
        }
        let spec = canonical_deck_spec(raw_seed)?;
        let spec_hash = compute_spec_hash(&spec);
        if let Some(existing) = store.get_deck(&spec.seed, &spec_hash)? {
            return Ok(WorkerResponse::json(200, &deck_with_source(&existing, "store")?));
        }
        let generated = generate_deck(&spec).map_err(WorkerError::BadRequest)?;
        store.put_deck(&generated, &req.now_iso)?;
        return Ok(WorkerResponse::json(
            200,
            &deck_with_source(&generated, "generated")?,
        ));
    }

    if path == "/api/models" {
        if method != "GET" {
            return Err(WorkerError::MethodNotAllowed(method.to_owned()));
        }
        let models = list_canonical_models()?;
        return Ok(WorkerResponse::json(200, &json!({ "models": models })));
    }

    if let Some(model_id) = path.strip_prefix("/api/models/") {
        if method != "GET" {
            return Err(WorkerError::MethodNotAllowed(method.to_owned()));
        }
        if model_id.is_empty() || model_id.contains('/') || model_id.contains("..") {
            return Err(WorkerError::BadRequest("invalid model id".to_owned()));
        }
        let manifest = store
            .manifest()
            .ok_or_else(|| WorkerError::NotFound("model manifest not loaded".to_owned()))?;
        let entry = manifest
            .get(model_id)
            .ok_or_else(|| WorkerError::NotFound(format!("unknown model '{model_id}'")))?;
        let bytes = store
            .get_model_bytes(&entry.path)?
            .ok_or_else(|| WorkerError::NotFound(format!("model weights missing for '{model_id}'")))?;

        let mut headers = BTreeMap::new();
        headers.insert(
            "Cache-Control".to_owned(),
            "public, max-age=31536000, immutable".to_owned(),
        );
        headers.insert("ETag".to_owned(), format!("\"{}\"", entry.sha256));
        headers.insert("X-Model-Sha256".to_owned(), entry.sha256.clone());
        return Ok(WorkerResponse {
            status: 200,
            content_type: "application/octet-stream".to_owned(),
            headers,
            body: bytes,
        });
    }

    if path == "/api/replays" {
        if method != "POST" {
            return Err(WorkerError::MethodNotAllowed(method.to_owned()));
        }
        let (id, replay, _canonical_json) = validate_replay_payload(&req.body)?;
        let action_count = replay.actions.len();
        let schema_version = replay.ruleset_schema_version;
        store.put_replay(StoredReplayRecord {
            id: id.clone(),
            created_at: req.now_iso.clone(),
            replay,
        })?;
        return Ok(WorkerResponse::json(
            201,
            &json!({
                "id": id,
                "rulesetSchemaVersion": schema_version,
                "actionCount": action_count,
            }),
        ));
    }

    if let Some(replay_id) = path.strip_prefix("/api/replays/") {
        if method != "GET" {
            return Err(WorkerError::MethodNotAllowed(method.to_owned()));
        }
        if replay_id.is_empty() || replay_id.contains('/') || replay_id.contains("..") {
            return Err(WorkerError::BadRequest("invalid replay id".to_owned()));
        }
        let record = store
            .get_replay(replay_id)?
            .ok_or_else(|| WorkerError::NotFound(format!("replay '{replay_id}' not found")))?;
        return Ok(WorkerResponse::json(200, &serde_json::to_value(record)?));
    }

    Err(WorkerError::NotFound(format!(
        "route not found: {}",
        req.path
    )))
}

/// Top-level Sans-I/O request handler converting all typed errors into JSON HTTP responses.
pub fn handle_request<S>(req: &WorkerRequest, store: &mut S) -> WorkerResponse
where
    S: DeckStore + ModelStore + ReplayStore,
{
    match dispatch(req, store) {
        Ok(res) => res,
        Err(err) => WorkerResponse::from_error(&err),
    }
}
