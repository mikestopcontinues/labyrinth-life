//! `wasm32` bindings invoked by the thin Cloudflare Workers entrypoint (`worker/index.ts`).

use crate::error::WorkerError;
use crate::replay::validate_replay_bytes;
use crate::room::{
    DEFAULT_ROOM_TARGET_POINTS, RoomEvent, RoomGameValidator, RoomMeta, parse_room_ruleset,
    validate_room_id,
};
use crate::router::{
    MAX_REPLAY_BYTES, build_canonical_deck_for_seed, canonical_spec_hash,
    canonical_spec_hash_for_seed, deck_etag, list_canonical_models_json, replay_etag,
    resolve_canonical_model_json,
};
use lablife_core::{DeckGenerationConfig, RULESET_SCHEMA_VERSION, RulesetSpec, Seed};
use lablife_rules::types::GameAction;
use serde_json::{Value, json};
use std::fmt::Write as _;
use wasm_bindgen::prelude::*;

fn to_js_err(err: impl Into<WorkerError>) -> JsValue {
    let err = err.into();
    let payload = json!({
        "status": err.status_code(),
        "error": err.to_string(),
    });
    JsValue::from_str(&payload.to_string())
}

#[wasm_bindgen]
#[must_use]
#[allow(clippy::missing_const_for_fn)]
pub fn worker_ruleset_schema_version() -> u32 {
    RULESET_SCHEMA_VERSION
}

#[wasm_bindgen]
#[must_use]
#[allow(clippy::missing_const_for_fn)]
pub fn worker_max_replay_bytes() -> usize {
    MAX_REPLAY_BYTES
}

#[wasm_bindgen]
#[must_use]
pub fn is_immutable_model_id(model_id: &str) -> bool {
    crate::router::is_immutable_model_id(model_id)
}

#[wasm_bindgen]
#[must_use]
pub fn default_deck_max_tries() -> usize {
    DeckGenerationConfig::default().max_tries
}

#[wasm_bindgen]
pub fn compute_canonical_spec_hash(seed_raw: &str) -> Result<String, JsValue> {
    canonical_spec_hash_for_seed(seed_raw)
        .map(str::to_owned)
        .map_err(to_js_err)
}

#[wasm_bindgen]
pub fn compute_deck_etag(seed_raw: &str) -> Result<String, JsValue> {
    let seed = Seed::new(seed_raw.trim())
        .map_err(|e| to_js_err(WorkerError::BadRequest(e.to_string())))?;
    let spec_hash = canonical_spec_hash().map_err(to_js_err)?;
    Ok(deck_etag(seed.as_str(), spec_hash))
}

#[wasm_bindgen]
#[must_use]
pub fn replay_etag_wasm(replay_id: &str) -> String {
    replay_etag(replay_id)
}

/// Zero-double-encoding output for generated decks: `powers_json` and `cards_json` are serialized
/// once in Rust and spliced directly into `response_json` so JS never parses/re-stringifies cards.
#[wasm_bindgen]
pub struct GeneratedDeckOutput {
    seed: String,
    spec_hash: String,
    powers_json: String,
    max_delta: f64,
    span_value: f64,
    exit_value: f64,
    power_value_delta: f64,
    cards_json: String,
    response_json: String,
}

#[wasm_bindgen]
impl GeneratedDeckOutput {
    #[wasm_bindgen(getter)]
    pub fn seed(&self) -> String {
        self.seed.clone()
    }

    #[wasm_bindgen(getter, js_name = specHash)]
    pub fn spec_hash(&self) -> String {
        self.spec_hash.clone()
    }

    #[wasm_bindgen(getter, js_name = maxDelta)]
    #[allow(clippy::missing_const_for_fn)]
    pub fn max_delta(&self) -> f64 {
        self.max_delta
    }

    #[wasm_bindgen(getter, js_name = spanValue)]
    #[allow(clippy::missing_const_for_fn)]
    pub fn span_value(&self) -> f64 {
        self.span_value
    }

    #[wasm_bindgen(getter, js_name = exitValue)]
    #[allow(clippy::missing_const_for_fn)]
    pub fn exit_value(&self) -> f64 {
        self.exit_value
    }

    #[wasm_bindgen(getter, js_name = powerValueDelta)]
    #[allow(clippy::missing_const_for_fn)]
    pub fn power_value_delta(&self) -> f64 {
        self.power_value_delta
    }

    #[wasm_bindgen(js_name = takePowersJson)]
    pub fn take_powers_json(&mut self) -> String {
        std::mem::take(&mut self.powers_json)
    }

    #[wasm_bindgen(js_name = takeCardsJson)]
    pub fn take_cards_json(&mut self) -> String {
        std::mem::take(&mut self.cards_json)
    }

    #[wasm_bindgen(js_name = takeResponseJson)]
    pub fn take_response_json(&mut self) -> String {
        std::mem::take(&mut self.response_json)
    }
}

#[wasm_bindgen]
pub fn generate_canonical_deck(seed_raw: &str) -> Result<GeneratedDeckOutput, JsValue> {
    let deck = build_canonical_deck_for_seed(seed_raw).map_err(to_js_err)?;
    let powers_json = serde_json::to_string(&deck.powers).map_err(to_js_err)?;
    let cards_json = serde_json::to_string(&deck.cards).map_err(to_js_err)?;
    let seed_json = serde_json::to_string(&deck.seed).map_err(to_js_err)?;
    let spec_hash_json = serde_json::to_string(&deck.spec_hash).map_err(to_js_err)?;
    let config_json = serde_json::to_string(&deck.config).map_err(to_js_err)?;
    let pvd_json = serde_json::to_string(&deck.power_value_delta).map_err(to_js_err)?;

    let mut response_json = String::with_capacity(cards_json.len() + powers_json.len() + 256);
    let _ = write!(
        response_json,
        r#"{{"seed":{seed_json},"specHash":{spec_hash_json},"powers":{powers_json},"config":{config_json},"cards":{cards_json},"powerValueDelta":{pvd_json},"source":"generated"}}"#
    );

    Ok(GeneratedDeckOutput {
        seed: deck.seed,
        spec_hash: deck.spec_hash,
        powers_json,
        max_delta: deck.config.max_delta,
        span_value: deck.config.span_value,
        exit_value: deck.config.exit_value,
        power_value_delta: deck.power_value_delta,
        cards_json,
        response_json,
    })
}

/// Zero-double-encoding output for validated replays: returns `canonical_json` directly without
/// wrapping and escaping it inside an outer JSON envelope.
#[wasm_bindgen]
pub struct ValidatedReplayOutput {
    id: String,
    seed: String,
    ruleset_schema_version: u32,
    player_count: u8,
    action_count: usize,
    canonical_json: String,
}

#[wasm_bindgen]
impl ValidatedReplayOutput {
    #[wasm_bindgen(getter)]
    pub fn id(&self) -> String {
        self.id.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn seed(&self) -> String {
        self.seed.clone()
    }

    #[wasm_bindgen(getter, js_name = rulesetSchemaVersion)]
    #[allow(clippy::missing_const_for_fn)]
    pub fn ruleset_schema_version(&self) -> u32 {
        self.ruleset_schema_version
    }

    #[wasm_bindgen(getter, js_name = playerCount)]
    #[allow(clippy::missing_const_for_fn)]
    pub fn player_count(&self) -> u8 {
        self.player_count
    }

    #[wasm_bindgen(getter, js_name = actionCount)]
    #[allow(clippy::missing_const_for_fn)]
    pub fn action_count(&self) -> usize {
        self.action_count
    }

    #[wasm_bindgen(js_name = takeCanonicalJson)]
    pub fn take_canonical_json(&mut self) -> String {
        std::mem::take(&mut self.canonical_json)
    }
}

#[wasm_bindgen]
pub fn validate_replay(raw_json: &str) -> Result<ValidatedReplayOutput, JsValue> {
    let summary = validate_replay_bytes(raw_json.as_bytes()).map_err(to_js_err)?;
    Ok(ValidatedReplayOutput {
        id: summary.id,
        seed: summary.seed,
        ruleset_schema_version: summary.ruleset_schema_version,
        player_count: summary.player_count,
        action_count: summary.action_count,
        canonical_json: summary.canonical_json,
    })
}

#[wasm_bindgen]
pub fn list_models_json() -> Result<String, JsValue> {
    list_canonical_models_json()
        .map(str::to_owned)
        .map_err(to_js_err)
}

#[wasm_bindgen]
pub fn resolve_model_entry_json(model_id: &str) -> Result<String, JsValue> {
    resolve_canonical_model_json(model_id)
        .map(str::to_owned)
        .map_err(to_js_err)
}

#[wasm_bindgen]
pub fn validate_room_id_wasm(room_id: &str) -> Result<String, JsValue> {
    validate_room_id(room_id)
        .map(str::to_owned)
        .map_err(to_js_err)
}

#[wasm_bindgen]
pub fn create_room_meta_json(
    room_id: &str,
    seed_raw: &str,
    max_players: u8,
    target_points: Option<i16>,
    ruleset_json: Option<String>,
) -> Result<String, JsValue> {
    let raw_ruleset: Option<Value> = match ruleset_json {
        Some(raw) => Some(serde_json::from_str(&raw).map_err(|e| {
            to_js_err(WorkerError::BadRequest(format!(
                "invalid ruleset JSON: {e}"
            )))
        })?),
        None => None,
    };
    let ruleset = parse_room_ruleset(raw_ruleset).map_err(to_js_err)?;
    let meta = RoomMeta::new_with_rules(
        room_id,
        seed_raw,
        max_players,
        target_points.unwrap_or(DEFAULT_ROOM_TARGET_POINTS),
        ruleset,
    )
    .map_err(to_js_err)?;
    serde_json::to_string(&meta.snapshot()).map_err(to_js_err)
}

#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn apply_room_meta_event_json(
    room_id: &str,
    seed: &str,
    max_players: u8,
    target_points: i16,
    ruleset_json: &str,
    seats_json: &str,
    action_seq: u64,
    event_json: &str,
) -> Result<String, JsValue> {
    let mut meta = RoomMeta::from_row(
        room_id,
        seed,
        max_players,
        target_points,
        ruleset_json,
        seats_json,
        action_seq,
    )
    .map_err(to_js_err)?;
    let event: RoomEvent = serde_json::from_str(event_json)
        .map_err(|e| to_js_err(WorkerError::BadRequest(format!("invalid room event: {e}"))))?;
    let mutation = meta.apply_seat_event(event).map_err(to_js_err)?;
    serde_json::to_string(&mutation).map_err(to_js_err)
}

/// Incremental `lablife-rules` validator held by a live `GameRoom` Durable Object isolate.
#[wasm_bindgen]
pub struct WasmRoomValidator {
    inner: RoomGameValidator,
}

#[wasm_bindgen]
impl WasmRoomValidator {
    #[wasm_bindgen(constructor)]
    pub fn new(
        seed: &str,
        max_players: u8,
        target_points: i16,
        ruleset_json: &str,
        committed_actions_json: &str,
    ) -> Result<Self, JsValue> {
        let ruleset: RulesetSpec = serde_json::from_str(ruleset_json).map_err(|e| {
            to_js_err(WorkerError::Storage(format!(
                "corrupt persisted room ruleset: {e}"
            )))
        })?;
        let actions: Vec<GameAction> =
            serde_json::from_str(committed_actions_json).map_err(|e| {
                to_js_err(WorkerError::Storage(format!(
                    "corrupt persisted room actions: {e}"
                )))
            })?;
        let inner = RoomGameValidator::new(seed, max_players, target_points, &ruleset, &actions)
            .map_err(to_js_err)?;
        Ok(Self { inner })
    }

    #[wasm_bindgen(getter, js_name = actionSeq)]
    #[allow(clippy::missing_const_for_fn)]
    pub fn action_seq(&self) -> u64 {
        self.inner.action_seq()
    }

    #[wasm_bindgen(js_name = actingSeat)]
    pub fn acting_seat(&self) -> Option<u8> {
        self.inner.acting_seat()
    }

    #[wasm_bindgen(js_name = legalActionsJson)]
    pub fn legal_actions_json(&self, limit: usize) -> Result<String, JsValue> {
        let legal = self.inner.legal_actions(limit);
        serde_json::to_string(&legal).map_err(to_js_err)
    }

    #[wasm_bindgen(js_name = stageSubmitActionJson)]
    #[allow(clippy::too_many_arguments)]
    pub fn stage_submit_action_json(
        &mut self,
        room_id: &str,
        seed: &str,
        max_players: u8,
        target_points: i16,
        ruleset_json: &str,
        seats_json: &str,
        action_seq: u64,
        event_json: &str,
    ) -> Result<String, JsValue> {
        let mut meta = RoomMeta::from_row(
            room_id,
            seed,
            max_players,
            target_points,
            ruleset_json,
            seats_json,
            action_seq,
        )
        .map_err(to_js_err)?;
        let event: RoomEvent = serde_json::from_str(event_json)
            .map_err(|e| to_js_err(WorkerError::BadRequest(format!("invalid room event: {e}"))))?;
        let RoomEvent::SubmitAction { seat_index, action } = event else {
            return Err(to_js_err(WorkerError::BadRequest(
                "expected submit-action event".to_owned(),
            )));
        };
        let mutation = self
            .inner
            .stage_submit_action(&mut meta, seat_index, action)
            .map_err(to_js_err)?;
        serde_json::to_string(&mutation).map_err(to_js_err)
    }

    #[wasm_bindgen(js_name = commitStaged)]
    pub fn commit_staged(&mut self) {
        self.inner.commit_staged();
    }

    #[wasm_bindgen(js_name = discardStaged)]
    pub fn discard_staged(&mut self) {
        self.inner.discard_staged();
    }
}

/// Stateless helper returning canonical legal `GameAction`s for a room's seed, ruleset, and
/// committed action log (used by clients and integration tests).
#[wasm_bindgen]
pub fn room_legal_actions_json(
    seed: &str,
    max_players: u8,
    target_points: Option<i16>,
    ruleset_json: Option<String>,
    committed_actions_json: &str,
    limit: usize,
) -> Result<String, JsValue> {
    let raw_ruleset: Option<Value> = match ruleset_json {
        Some(raw) => Some(serde_json::from_str(&raw).map_err(|e| {
            to_js_err(WorkerError::BadRequest(format!(
                "invalid ruleset JSON: {e}"
            )))
        })?),
        None => None,
    };
    let ruleset = parse_room_ruleset(raw_ruleset).map_err(to_js_err)?;
    let actions: Vec<GameAction> = serde_json::from_str(committed_actions_json).map_err(|e| {
        to_js_err(WorkerError::BadRequest(format!(
            "invalid committed actions JSON: {e}"
        )))
    })?;
    let validator = RoomGameValidator::new(
        seed,
        max_players,
        target_points.unwrap_or(DEFAULT_ROOM_TARGET_POINTS),
        &ruleset,
        &actions,
    )
    .map_err(to_js_err)?;
    serde_json::to_string(&validator.legal_actions(limit)).map_err(to_js_err)
}
