//! `wasm32` bindings invoked by the thin Cloudflare Workers entrypoint (`worker/index.mjs`).

use crate::router::{build_canonical_deck_for_seed, canonical_deck_spec, validate_replay_payload};
use lablife_core::{RULESET_SCHEMA_VERSION, compute_spec_hash};
use serde_json::json;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn worker_ruleset_schema_version() -> u32 {
    RULESET_SCHEMA_VERSION
}

#[wasm_bindgen]
pub fn compute_canonical_spec_hash(seed_raw: &str) -> Result<String, JsValue> {
    let spec = canonical_deck_spec(seed_raw).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(compute_spec_hash(&spec))
}

#[wasm_bindgen]
pub fn generate_canonical_deck_json(seed_raw: &str) -> Result<String, JsValue> {
    let deck =
        build_canonical_deck_for_seed(seed_raw).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let mut val = serde_json::to_value(&deck).map_err(|e| JsValue::from_str(&e.to_string()))?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert("source".to_owned(), json!("generated"));
    }
    serde_json::to_string(&val).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn validate_replay_json(raw_json: &str) -> Result<String, JsValue> {
    let (id, replay) = validate_replay_payload(raw_json.as_bytes())
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    serde_json::to_string(&json!({
        "id": id,
        "rulesetSchemaVersion": replay.ruleset_schema_version,
        "actionCount": replay.actions.len(),
        "seed": replay.seed.as_str(),
        "playerCount": replay.player_count,
    }))
    .map_err(|e| JsValue::from_str(&e.to_string()))
}
