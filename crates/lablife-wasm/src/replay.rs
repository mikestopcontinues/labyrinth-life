use crate::wire::{WireGameAction, WireRulesetConfig};
use lablife_core::{GameReplay, MAX_REPLAY_BYTES, ReplayValidationError, RulesetSpec, Seed};
use lablife_rules::types::GameAction;
use serde::Deserialize;
use wasm_bindgen::prelude::*;

/// Playtest wire-format replay payload (`WireRulesetConfig` + `WireGameAction[]`).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireGameReplay {
    pub ruleset_schema_version: u32,
    pub seed: Seed,
    pub player_count: u8,
    pub target_points: i16,
    pub ruleset: WireRulesetConfig,
    pub actions: Vec<WireGameAction>,
}

/// Parses a Playtest wire replay JSON string into a validated canonical `GameReplay<GameAction>`
/// JSON string suitable for `WasmGameSession::from_replay_json` and `lablife-worker`.
pub fn wire_replay_to_canonical_json(raw_json: &str) -> Result<String, String> {
    if raw_json.len() > MAX_REPLAY_BYTES {
        return Err(ReplayValidationError::PayloadTooLarge {
            max_bytes: MAX_REPLAY_BYTES,
            actual_bytes: raw_json.len(),
        }
        .to_string());
    }
    let wire: WireGameReplay =
        serde_json::from_str(raw_json).map_err(|e| format!("invalid wire replay JSON: {e}"))?;
    let seed = Seed::new(wire.seed.into_inner()).map_err(str::to_owned)?;
    let spec =
        RulesetSpec::try_from_config(&wire.ruleset.to_core()).map_err(|e| e.to_string())?;
    let mut actions = Vec::with_capacity(wire.actions.len());
    for (idx, wa) in wire.actions.iter().enumerate() {
        let act = wa
            .to_core()
            .map_err(|e| format!("invalid action at index {idx}: {e}"))?;
        actions.push(act);
    }
    let replay = GameReplay::<GameAction> {
        ruleset_schema_version: wire.ruleset_schema_version,
        seed,
        player_count: wire.player_count,
        target_points: wire.target_points,
        ruleset: spec,
        actions,
    };
    replay.validate().map_err(|e| e.to_string())?;
    serde_json::to_string(&replay).map_err(|e| e.to_string())
}

#[wasm_bindgen]
pub fn wasm_wire_replay_to_canonical_json(raw_json: &str) -> Result<String, JsValue> {
    wire_replay_to_canonical_json(raw_json).map_err(|e| JsValue::from_str(&e))
}
