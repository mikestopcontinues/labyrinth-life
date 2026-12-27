//! `wasm32` bindings invoked by the thin Cloudflare Workers entrypoint (`worker/index.ts`).

use crate::error::WorkerError;
use crate::room::{GameRoomState, RoomEvent, validate_room_id};
use crate::router::{
    MAX_REPLAY_BYTES, build_canonical_deck_for_seed, canonical_deck_spec, list_canonical_models,
    resolve_canonical_model, validate_replay_payload,
};
use lablife_core::{RULESET_SCHEMA_VERSION, compute_spec_hash};
use serde_json::json;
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
pub fn compute_canonical_spec_hash(seed_raw: &str) -> Result<String, JsValue> {
    let spec = canonical_deck_spec(seed_raw).map_err(to_js_err)?;
    Ok(compute_spec_hash(&spec))
}

#[wasm_bindgen]
pub fn generate_canonical_deck_json(seed_raw: &str) -> Result<String, JsValue> {
    let deck = build_canonical_deck_for_seed(seed_raw).map_err(to_js_err)?;
    let mut val = serde_json::to_value(&deck).map_err(to_js_err)?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert("source".to_owned(), json!("generated"));
    }
    serde_json::to_string(&val).map_err(to_js_err)
}

#[wasm_bindgen]
pub fn validate_replay_json(raw_json: &str) -> Result<String, JsValue> {
    let (id, replay, canonical_json) =
        validate_replay_payload(raw_json.as_bytes()).map_err(to_js_err)?;
    serde_json::to_string(&json!({
        "id": id,
        "rulesetSchemaVersion": replay.ruleset_schema_version,
        "actionCount": replay.actions.len(),
        "seed": replay.seed.as_str(),
        "playerCount": replay.player_count,
        "canonicalJson": canonical_json,
    }))
    .map_err(to_js_err)
}

#[wasm_bindgen]
pub fn list_models_json() -> Result<String, JsValue> {
    let models = list_canonical_models().map_err(to_js_err)?;
    serde_json::to_string(&json!({ "models": models })).map_err(to_js_err)
}

#[wasm_bindgen]
pub fn resolve_model_entry_json(model_id: &str) -> Result<String, JsValue> {
    let entry = resolve_canonical_model(model_id).map_err(to_js_err)?;
    serde_json::to_string(&entry).map_err(to_js_err)
}

#[wasm_bindgen]
pub fn validate_room_id_wasm(room_id: &str) -> Result<String, JsValue> {
    validate_room_id(room_id)
        .map(str::to_owned)
        .map_err(to_js_err)
}

#[wasm_bindgen]
pub fn create_room_state_json(
    room_id: &str,
    seed_raw: &str,
    max_players: u8,
) -> Result<String, JsValue> {
    let state = GameRoomState::new(room_id, seed_raw, max_players).map_err(to_js_err)?;
    let state_json = state.to_json().map_err(to_js_err)?;
    let snapshot = state.snapshot();
    serde_json::to_string(&json!({
        "stateJson": state_json,
        "snapshot": snapshot,
    }))
    .map_err(to_js_err)
}

#[wasm_bindgen]
pub fn apply_room_event_json(state_json: &str, event_json: &str) -> Result<String, JsValue> {
    let mut state = GameRoomState::from_json(state_json).map_err(to_js_err)?;
    let event: RoomEvent = serde_json::from_str(event_json)
        .map_err(|e| to_js_err(WorkerError::BadRequest(format!("invalid room event: {e}"))))?;
    let snapshot = state.apply(event).map_err(to_js_err)?;
    let next_state_json = state.to_json().map_err(to_js_err)?;
    serde_json::to_string(&json!({
        "stateJson": next_state_json,
        "snapshot": snapshot,
    }))
    .map_err(to_js_err)
}

#[wasm_bindgen]
pub fn snapshot_room_state_json(state_json: &str) -> Result<String, JsValue> {
    let state = GameRoomState::from_json(state_json).map_err(to_js_err)?;
    serde_json::to_string(&state.snapshot()).map_err(to_js_err)
}
