use crate::error::{WorkerError, WorkerResult};
use crate::store::{DeckStore, ModelStore, ReplayStore, StoredReplayRecord};
use lablife_core::{
    compute_spec_hash, fnv1a_64_bytes, generate_deck, DeckCard, DeckGenerationConfig, DeckSpec,
    GameReplay, GeneratedDeck, ModelManifest, ModelPillar, ModelStatus, Power, RoleCandidate,
    RulesetSpec, Seed, WireRulesetConfig, RULESET_SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const BASE_ROLES_JSON: &str = include_str!("../../../data/roles/base.json");
const MODEL_MANIFEST_JSON: &str = include_str!(concat!(env!("OUT_DIR"), "/manifest.json"));

/// Immutable HTTP cache header for strictly content-addressed or version-pinned resources.
pub const IMMUTABLE_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
/// Revalidating HTTP cache header for non-versioned URLs backed by strong `ETag` (`304`).
pub const REVALIDATE_CACHE_CONTROL: &str = "public, max-age=0, must-revalidate";

/// Returns `true` only for explicitly version-pinned model IDs (e.g. `mp.alphazero.v12`),
/// requiring a non-empty prefix before `.v` and a positive non-zero version without leading
/// zeros, excluding mutable aliases such as `mp.alphazero.active` or `audience.cqr.mp`.
#[must_use]
pub fn is_immutable_model_id(model_id: &str) -> bool {
    let Some((prefix, suffix)) = model_id.rsplit_once(".v") else {
        return false;
    };
    if prefix.trim().is_empty() {
        return false;
    }
    let bytes = suffix.as_bytes();
    matches!(bytes.first(), Some(b'1'..=b'9')) && bytes.iter().all(u8::is_ascii_digit)
}

#[derive(Deserialize)]
struct BaseRolesFile {
    roles: Vec<RoleCandidate>,
}

struct DeckTemplateCache {
    powers: Vec<String>,
    role_pool: Vec<RoleCandidate>,
    config: DeckGenerationConfig,
    spec_hash: String,
}

struct ManifestCache {
    manifest: ModelManifest,
    entries: Vec<ModelManifestEntry>,
    by_id: BTreeMap<String, ModelManifestEntry>,
    models_list_json: String,
    entry_json_by_id: BTreeMap<String, String>,
}

static CANONICAL_DECK_TEMPLATE: OnceLock<Result<DeckTemplateCache, String>> = OnceLock::new();
static CANONICAL_MANIFEST_CACHE: OnceLock<Result<ManifestCache, String>> = OnceLock::new();

fn deck_template_cache() -> WorkerResult<&'static DeckTemplateCache> {
    let cached = CANONICAL_DECK_TEMPLATE.get_or_init(|| {
        let parsed: BaseRolesFile = serde_json::from_str(BASE_ROLES_JSON)
            .map_err(|e| format!("invalid embedded base roles JSON: {e}"))?;
        let powers: Vec<String> = Power::ALL.iter().map(|p| p.id().to_owned()).collect();
        let config = DeckGenerationConfig::default();
        let template_spec = DeckSpec {
            seed: String::new(),
            powers,
            role_pool: parsed.roles,
            config,
        };
        let spec_hash = compute_spec_hash(&template_spec);
        Ok(DeckTemplateCache {
            powers: template_spec.powers,
            role_pool: template_spec.role_pool,
            config: template_spec.config,
            spec_hash,
        })
    });
    cached
        .as_ref()
        .map_err(|msg| WorkerError::Storage(msg.clone()))
}

fn manifest_cache() -> WorkerResult<&'static ManifestCache> {
    let cached = CANONICAL_MANIFEST_CACHE.get_or_init(|| {
        let manifest = ModelManifest::from_json_str(MODEL_MANIFEST_JSON)
            .map_err(|e| format!("invalid embedded model manifest: {e}"))?;
        let mut entries = Vec::with_capacity(manifest.models.len());
        let mut by_id = BTreeMap::new();
        let mut entry_json_by_id = BTreeMap::new();
        for (id, entry) in &manifest.models {
            let summary = ModelManifestEntry {
                id: id.clone(),
                pillar: entry.pillar,
                family: entry.family.clone(),
                format: entry.format.clone(),
                status: entry.status,
                r2_key: entry.path.clone(),
                sha256: entry.sha256.clone(),
            };
            let entry_json = serde_json::to_string(&summary)
                .map_err(|e| format!("failed to serialize model entry '{id}': {e}"))?;
            entry_json_by_id.insert(id.clone(), entry_json);
            by_id.insert(id.clone(), summary.clone());
            entries.push(summary);
        }
        let models_list_json = serde_json::to_string(&json!({ "models": &entries }))
            .map_err(|e| format!("failed to serialize model manifest list: {e}"))?;
        Ok(ManifestCache {
            manifest,
            entries,
            by_id,
            models_list_json,
            entry_json_by_id,
        })
    });
    cached
        .as_ref()
        .map_err(|msg| WorkerError::Storage(msg.clone()))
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

/// Returns the cached compile-time embedded `data/models/manifest.toml`.
pub fn canonical_model_manifest() -> WorkerResult<&'static ModelManifest> {
    Ok(&manifest_cache()?.manifest)
}

/// Lists all registered models from `data/models/manifest.toml` (cached via `OnceLock`).
pub fn list_canonical_models() -> WorkerResult<&'static [ModelManifestEntry]> {
    Ok(manifest_cache()?.entries.as_slice())
}

/// Returns the pre-serialized `{"models":[...]}` JSON body for `GET /api/models`.
pub fn list_canonical_models_json() -> WorkerResult<&'static str> {
    Ok(manifest_cache()?.models_list_json.as_str())
}

fn validate_model_id(model_id: &str) -> WorkerResult<()> {
    if model_id.is_empty() || model_id.contains('/') || model_id.contains("..") {
        return Err(WorkerError::BadRequest("invalid model id".to_owned()));
    }
    Ok(())
}

/// Resolves a single model ID against cached `data/models/manifest.toml`.
pub fn resolve_canonical_model(model_id: &str) -> WorkerResult<&'static ModelManifestEntry> {
    validate_model_id(model_id)?;
    manifest_cache()?
        .by_id
        .get(model_id)
        .ok_or_else(|| WorkerError::NotFound(format!("unknown model '{model_id}'")))
}

/// Resolves a single model ID to its pre-serialized JSON summary (cached via `OnceLock`).
pub fn resolve_canonical_model_json(model_id: &str) -> WorkerResult<&'static str> {
    validate_model_id(model_id)?;
    manifest_cache()?
        .entry_json_by_id
        .get(model_id)
        .map(String::as_str)
        .ok_or_else(|| WorkerError::NotFound(format!("unknown model '{model_id}'")))
}

/// Returns the constant canonical `DeckSpec` hash (`OnceLock`-cached; seed-independent).
pub fn canonical_spec_hash() -> WorkerResult<&'static str> {
    Ok(deck_template_cache()?.spec_hash.as_str())
}

/// Validates `seed_raw` and returns the cached constant canonical `DeckSpec` hash in $O(1)$.
pub fn canonical_spec_hash_for_seed(seed_raw: &str) -> WorkerResult<&'static str> {
    let _seed = Seed::new(seed_raw.trim()).map_err(|e| WorkerError::BadRequest(e.to_string()))?;
    canonical_spec_hash()
}

/// Computes a deterministic strong HTTP `ETag` for a canonical deck `(seed, spec_hash)`.
#[must_use]
pub fn deck_etag(seed: &str, spec_hash: &str) -> String {
    let seed_hash = fnv1a_64_bytes(seed.trim().as_bytes());
    format!("\"deck-{spec_hash}-{seed_hash:016x}\"")
}

/// Validates and trims `seed_raw`, returning its deterministic canonical deck HTTP `ETag`.
pub fn canonical_deck_etag_for_seed(seed_raw: &str) -> WorkerResult<String> {
    let seed = Seed::new(seed_raw.trim()).map_err(|e| WorkerError::BadRequest(e.to_string()))?;
    let spec_hash = canonical_spec_hash()?;
    Ok(deck_etag(seed.as_str(), spec_hash))
}

/// Computes a strong HTTP `ETag` for an immutable content-addressed replay record.
#[must_use]
pub fn replay_etag(replay_id: &str) -> String {
    if !replay_id.is_empty()
        && replay_id
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
    {
        format!("\"{replay_id}\"")
    } else {
        format!("\"rpl-{:016x}\"", fnv1a_64_bytes(replay_id.as_bytes()))
    }
}

/// Result of evaluating an HTTP `If-None-Match` precondition against a strong `ETag`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IfNoneMatch {
    None,
    Wildcard,
    Match,
    NoMatch,
}

/// Evaluates RFC 9110 weak comparison for `If-None-Match`.
#[must_use]
pub fn evaluate_if_none_match(header: Option<&str>, etag: &str) -> IfNoneMatch {
    let Some(raw) = header.map(str::trim).filter(|s| !s.is_empty()) else {
        return IfNoneMatch::None;
    };
    if raw == "*" {
        return IfNoneMatch::Wildcard;
    }
    let target = etag.strip_prefix("W/").unwrap_or(etag);
    for candidate in raw.split(',') {
        let trimmed = candidate.trim();
        let norm = trimmed.strip_prefix("W/").unwrap_or(trimmed);
        if norm == target {
            return IfNoneMatch::Match;
        }
    }
    IfNoneMatch::NoMatch
}

/// Builds the canonical `DeckSpec` for `seed_raw` from the `OnceLock`-cached role template.
pub fn canonical_deck_spec(seed_raw: &str) -> WorkerResult<DeckSpec> {
    let seed = Seed::new(seed_raw.trim()).map_err(|e| WorkerError::BadRequest(e.to_string()))?;
    let template = deck_template_cache()?;
    Ok(DeckSpec {
        seed: seed.into_inner(),
        powers: template.powers.clone(),
        role_pool: template.role_pool.clone(),
        config: template.config,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeckResponseRef<'a> {
    seed: &'a str,
    spec_hash: &'a str,
    powers: &'a [String],
    config: &'a DeckGenerationConfig,
    cards: &'a [DeckCard],
    power_value_delta: f64,
    source: &'a str,
}

fn serialize_deck_with_source(deck: &GeneratedDeck, source: &str) -> WorkerResult<Vec<u8>> {
    let payload = DeckResponseRef {
        seed: &deck.seed,
        spec_hash: &deck.spec_hash,
        powers: &deck.powers,
        config: &deck.config,
        cards: &deck.cards,
        power_value_delta: deck.power_value_delta,
        source,
    };
    Ok(serde_json::to_vec(&payload)?)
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
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
    pub now_iso: String,
}

impl WorkerRequest {
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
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
        Self::raw_json(status, body, BTreeMap::new())
    }

    #[must_use]
    pub fn raw_json(status: u16, body: Vec<u8>, headers: BTreeMap<String, String>) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8".to_owned(),
            headers,
            body,
        }
    }

    #[must_use]
    pub fn not_modified(
        etag: String,
        cache_control: &str,
        mut headers: BTreeMap<String, String>,
    ) -> Self {
        headers.insert("Cache-Control".to_owned(), cache_control.to_owned());
        headers.insert("ETag".to_owned(), etag);
        Self {
            status: 304,
            content_type: String::new(),
            headers,
            body: Vec::new(),
        }
    }

    #[must_use]
    pub fn from_error(err: &WorkerError) -> Self {
        Self::json(err.status_code(), &json!({ "error": err.to_string() }))
    }
}

fn cache_headers(etag: String, cache_control: &str) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::new();
    headers.insert("Cache-Control".to_owned(), cache_control.to_owned());
    headers.insert("ETag".to_owned(), etag);
    headers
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
        let seed =
            Seed::new(raw_seed.trim()).map_err(|e| WorkerError::BadRequest(e.to_string()))?;
        let spec_hash = canonical_spec_hash()?;
        let etag = deck_etag(seed.as_str(), spec_hash);
        if matches!(
            evaluate_if_none_match(req.header("if-none-match"), &etag),
            IfNoneMatch::Match | IfNoneMatch::Wildcard
        ) {
            return Ok(WorkerResponse::not_modified(
                etag,
                REVALIDATE_CACHE_CONTROL,
                BTreeMap::new(),
            ));
        }
        if let Some(existing) = store.get_deck(seed.as_str(), spec_hash)? {
            return Ok(WorkerResponse::raw_json(
                200,
                serialize_deck_with_source(&existing, "store")?,
                cache_headers(etag, REVALIDATE_CACHE_CONTROL),
            ));
        }
        let spec = canonical_deck_spec(seed.as_str())?;
        let generated = generate_deck(&spec).map_err(WorkerError::BadRequest)?;
        store.put_deck(&generated, &req.now_iso)?;
        return Ok(WorkerResponse::raw_json(
            200,
            serialize_deck_with_source(&generated, "generated")?,
            cache_headers(etag, REVALIDATE_CACHE_CONTROL),
        ));
    }

    if path == "/api/models" {
        if method != "GET" {
            return Err(WorkerError::MethodNotAllowed(method.to_owned()));
        }
        let body = list_canonical_models_json()?.as_bytes().to_vec();
        return Ok(WorkerResponse::raw_json(200, body, BTreeMap::new()));
    }

    if let Some(model_id) = path.strip_prefix("/api/models/") {
        if method != "GET" {
            return Err(WorkerError::MethodNotAllowed(method.to_owned()));
        }
        validate_model_id(model_id)?;
        let manifest = store
            .manifest()
            .ok_or_else(|| WorkerError::NotFound("model manifest not loaded".to_owned()))?;
        let entry = manifest
            .get(model_id)
            .ok_or_else(|| WorkerError::NotFound(format!("unknown model '{model_id}'")))?;
        let etag = format!("\"{}\"", entry.sha256);
        let cache_control = if is_immutable_model_id(model_id) {
            IMMUTABLE_CACHE_CONTROL
        } else {
            REVALIDATE_CACHE_CONTROL
        };
        let bytes = store.get_model_bytes(&entry.path)?.ok_or_else(|| {
            WorkerError::NotFound(format!("model weights missing for '{model_id}'"))
        })?;
        if matches!(
            evaluate_if_none_match(req.header("if-none-match"), &etag),
            IfNoneMatch::Match | IfNoneMatch::Wildcard
        ) {
            let mut extra = BTreeMap::new();
            extra.insert("X-Model-Sha256".to_owned(), entry.sha256.clone());
            return Ok(WorkerResponse::not_modified(etag, cache_control, extra));
        }
        let mut headers = cache_headers(etag, cache_control);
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
        let etag = replay_etag(&record.id);
        if matches!(
            evaluate_if_none_match(req.header("if-none-match"), &etag),
            IfNoneMatch::Match | IfNoneMatch::Wildcard
        ) {
            return Ok(WorkerResponse::not_modified(
                etag,
                IMMUTABLE_CACHE_CONTROL,
                BTreeMap::new(),
            ));
        }
        return Ok(WorkerResponse::raw_json(
            200,
            serde_json::to_vec(&record)?,
            cache_headers(etag, IMMUTABLE_CACHE_CONTROL),
        ));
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
