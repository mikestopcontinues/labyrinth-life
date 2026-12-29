#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod error;
mod graph_bridge;
pub mod models;
pub mod replay;
pub mod session;
pub mod solo;
pub mod wire;
pub mod wire_validate;

pub use error::{WasmError, WasmResult};
pub use graph_bridge::*;
pub use models::*;
pub use replay::{wasm_wire_replay_to_canonical_json, wire_replay_to_canonical_json};
pub use session::{WasmGameSession, create_session_from_request_json};
pub use solo::{
    DEFAULT_SOLO_MODEL_SLOT, WasmSoloSession, all_solo_preset_meta, build_solo_preset_config,
    choose_solo_hint_action_checked, load_solo_model_slot_inner, wasm_has_solo_model_slot,
    wasm_last_solo_weight_load_error, wasm_load_solo_model_slot, wasm_solo_mode_presets_json,
};

use crate::wire::{
    WireCardDef, WireDeckConfig, WireGameAction, WireGameEvent, WireGameState, WirePlayerConfig,
    WireRulesetConfig, core_state_to_wire, wire_deck_to_map_and_slice, wire_state_to_core,
};
use lablife_core::{
    DeckCard, DeckGenerationConfig, DeckSpec, ReplayValidationError, Seed,
    canonicalize_replay_json, compute_power_value_delta, compute_power_value_totals,
    compute_spec_hash, generate_deck,
};
use lablife_rules::engine::{apply_action, create_game, get_legal_actions, validate_invariants};
use lablife_rules::synthesize_turn_events;
use lablife_rules::types::{EngineError, GameAction, GameState, Power, default_canonical_deck};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use wasm_bindgen::prelude::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateGameRequest {
    pub(crate) seed: String,
    pub(crate) players: Vec<WirePlayerConfig>,
    pub(crate) target_points: i16,
    pub(crate) ruleset: WireRulesetConfig,
    pub(crate) deck: Option<Vec<WireCardDef>>,
    pub(crate) deck_config: Option<WireDeckConfig>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WireEngineError {
    #[cfg_attr(
        feature = "ts",
        ts(
            type = "\"INVALID_CONFIG\" | \"INVALID_PHASE\" | \"INVALID_ACTION\" | \"ILLEGAL_PLACEMENT\" | \"ILLEGAL_TARGET\" | \"GAME_OVER\""
        )
    )]
    pub code: &'static str,
    pub message: String,
}

#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum WireResult<T> {
    Ok { ok: bool, value: T },
    Err { ok: bool, error: WireEngineError },
}

pub(crate) fn map_engine_error(e: EngineError) -> WireEngineError {
    match e {
        EngineError::GameOver => WireEngineError {
            code: "GAME_OVER",
            message: "Game is already over.".to_string(),
        },
        EngineError::InvalidPhase(m) => WireEngineError {
            code: "INVALID_PHASE",
            message: m.to_string(),
        },
        EngineError::InvalidAction(m) => WireEngineError {
            code: "INVALID_ACTION",
            message: m.to_string(),
        },
        EngineError::IllegalPlacement(m) => WireEngineError {
            code: "ILLEGAL_PLACEMENT",
            message: m.to_string(),
        },
        EngineError::IllegalTarget(m) => WireEngineError {
            code: "ILLEGAL_TARGET",
            message: m.to_string(),
        },
        EngineError::InvalidConfig(m) => WireEngineError {
            code: "INVALID_CONFIG",
            message: m,
        },
    }
}

fn synthesize_events(
    prev: &WireGameState,
    prev_core: &GameState,
    next_core: &GameState,
    action: GameAction,
) -> Vec<WireGameEvent> {
    let mut events = prev.events.clone();
    let mut next_seq = events.last().map_or(1, |e| e.seq + 1);
    let player_names: Vec<String> = prev.players.iter().map(|p| p.name.clone()).collect();
    let role_names: HashMap<u16, String> = prev
        .cards_by_id
        .values()
        .map(|c| (c.id, c.role_name.clone()))
        .collect();
    let delta = synthesize_turn_events(
        prev_core,
        next_core,
        action,
        &player_names,
        &role_names,
        &mut next_seq,
    );
    events.extend(delta);
    events
}

#[derive(Serialize)]
#[serde(tag = "ok")]
enum WasmCanonicalizeReplayOutcome {
    #[serde(rename = "true")]
    Ok {
        value: lablife_core::CanonicalizedReplay,
    },
    #[serde(rename = "false")]
    Err { status: u16, error: String },
}

fn canonicalize_replay_json_inner(raw_json: &str) -> WasmResult<String> {
    let outcome = match canonicalize_replay_json(raw_json) {
        Ok(value) => WasmCanonicalizeReplayOutcome::Ok { value },
        Err(err) => {
            let status = match &err {
                ReplayValidationError::PayloadTooLarge { .. } => 413,
                ReplayValidationError::InvalidJson(_)
                | ReplayValidationError::InvalidSeed(_)
                | ReplayValidationError::InvalidRuleset(_)
                | ReplayValidationError::InvalidReplay(_) => 400,
                ReplayValidationError::Serialization(_) => 500,
            };
            WasmCanonicalizeReplayOutcome::Err {
                status,
                error: err.to_string(),
            }
        }
    };
    Ok(serde_json::to_string(&outcome)?)
}

#[wasm_bindgen]
pub fn wasm_canonicalize_replay_json(raw_json: &str) -> Result<String, JsValue> {
    canonicalize_replay_json_inner(raw_json).map_err(JsValue::from)
}

#[wasm_bindgen]
pub fn wasm_get_power_specs() -> Result<String, JsValue> {
    serde_json::to_string(&Power::all_specs())
        .map_err(WasmError::from)
        .map_err(JsValue::from)
}

fn compute_spec_hash_inner(spec_json: &str) -> WasmResult<String> {
    let spec: DeckSpec = serde_json::from_str(spec_json)?;
    Ok(compute_spec_hash(&spec))
}

#[wasm_bindgen]
pub fn wasm_compute_spec_hash(spec_json: &str) -> Result<String, JsValue> {
    compute_spec_hash_inner(spec_json).map_err(JsValue::from)
}

fn generate_deck_inner(spec_json: &str) -> WasmResult<String> {
    let spec: DeckSpec = serde_json::from_str(spec_json)?;
    let deck = generate_deck(&spec)?;
    let wire_cards: Vec<WireCardDef> = deck.cards.iter().map(WireCardDef::from).collect();
    let out = wire::WireGeneratedDeck {
        seed: deck.seed,
        spec_hash: deck.spec_hash,
        powers: deck.powers,
        config: WireDeckConfig {
            max_delta: deck.config.max_delta,
            max_tries: deck.config.max_tries,
            span_value: deck.config.span_value,
            exit_value: deck.config.exit_value,
        },
        cards: wire_cards,
        power_value_delta: deck.power_value_delta,
        source: "generated",
    };
    Ok(serde_json::to_string(&out)?)
}

#[wasm_bindgen]
pub fn wasm_generate_deck(spec_json: &str) -> Result<String, JsValue> {
    generate_deck_inner(spec_json).map_err(JsValue::from)
}

fn wire_cards_to_deck_cards(wire_cards: Vec<WireCardDef>) -> Vec<DeckCard> {
    wire_cards
        .into_iter()
        .map(|c| DeckCard {
            id: c.id,
            powers: c.powers,
            role_id: c.role_id.unwrap_or_default(),
            role_name: c.role_name.clone(),
            role_print_name: c.role_print_name.unwrap_or(c.role_name),
            tiles: c.tiles,
            role_spin: c.role_spin,
            value: 0.0,
        })
        .collect()
}

fn parse_deck_cards_and_config(
    cards_json: &str,
    config_json: &str,
) -> WasmResult<(Vec<DeckCard>, DeckGenerationConfig)> {
    let wire_cards: Vec<WireCardDef> = serde_json::from_str(cards_json)?;
    let cfg = if config_json.is_empty() {
        DeckGenerationConfig::default()
    } else {
        let cfg_wire: WireDeckConfig = serde_json::from_str(config_json)?;
        DeckGenerationConfig::from(&cfg_wire)
    };
    Ok((wire_cards_to_deck_cards(wire_cards), cfg))
}

#[wasm_bindgen]
pub fn wasm_compute_power_value_delta(cards_json: &str, config_json: &str) -> Result<f64, JsValue> {
    parse_deck_cards_and_config(cards_json, config_json)
        .map(|(deck_cards, cfg)| compute_power_value_delta(&deck_cards, &cfg))
        .map_err(JsValue::from)
}

fn compute_power_value_totals_inner(cards_json: &str, config_json: &str) -> WasmResult<String> {
    let (deck_cards, cfg) = parse_deck_cards_and_config(cards_json, config_json)?;
    let totals = compute_power_value_totals(&deck_cards, &cfg);
    Ok(serde_json::to_string(&totals)?)
}

#[wasm_bindgen]
pub fn wasm_compute_power_value_totals(
    cards_json: &str,
    config_json: &str,
) -> Result<String, JsValue> {
    compute_power_value_totals_inner(cards_json, config_json).map_err(JsValue::from)
}

pub fn create_game_json_inner(options_json: &str) -> WasmResult<String> {
    let req: CreateGameRequest = serde_json::from_str(options_json)?;
    let seed = Seed::new(req.seed).map_err(WasmError::Seed)?;
    if !(2..=6).contains(&req.players.len()) {
        return Err(WasmError::Validation(format!(
            "Player count must be between 2 and 6 (received {})",
            req.players.len()
        )));
    }

    let (cards_arr, cards_by_id) = if let Some(deck_vec) = req.deck {
        wire_deck_to_map_and_slice(deck_vec)?
    } else {
        let cfg = req
            .deck_config
            .as_ref()
            .map_or_default(DeckGenerationConfig::from);
        let (arr, _) = default_canonical_deck(seed.as_str(), cfg)?;
        let mut by_id = BTreeMap::new();
        for c in arr.iter() {
            by_id.insert(c.id.to_string(), WireCardDef::from(c));
        }
        (arr, by_id)
    };

    let core_rs = req.ruleset.to_core();
    let core = create_game(
        seed.as_str(),
        req.players.len(),
        req.target_points,
        core_rs,
        Some(cards_arr),
    )?;
    let player_meta: Vec<(String, String, String)> = req
        .players
        .iter()
        .map(|p| (p.name.clone(), p.control.clone(), p.color.clone()))
        .collect();
    let init_event = WireGameEvent {
        seq: 1,
        turn: 0,
        player_id: 0,
        kind: "game-start".to_string(),
        summary: format!(
            "Started {}-player game (target {} pts, ruleset: {}).",
            req.players.len(),
            req.target_points,
            req.ruleset.id
        ),
        power: None,
        fizzled: None,
        points_delta: None,
    };
    let wire_state = core_state_to_wire(
        &core,
        seed.into_inner(),
        req.ruleset,
        &player_meta,
        cards_by_id,
        vec![init_event],
    );
    Ok(serde_json::to_string(&wire_state)?)
}

#[wasm_bindgen]
pub fn wasm_create_game(options_json: &str) -> Result<String, JsValue> {
    create_game_json_inner(options_json).map_err(JsValue::from)
}

fn get_legal_actions_inner(state_json: &str, limit: u32) -> WasmResult<String> {
    let ws: WireGameState = serde_json::from_str(state_json)?;
    let core = wire_state_to_core(&ws)?;
    let lim = if limit == 0 {
        usize::MAX
    } else {
        limit as usize
    };
    let acts: Vec<WireGameAction> = get_legal_actions(&core, lim)
        .into_iter()
        .map(WireGameAction::from_core)
        .collect();
    Ok(serde_json::to_string(&acts)?)
}

#[wasm_bindgen]
pub fn wasm_get_legal_actions(state_json: &str, limit: u32) -> Result<String, JsValue> {
    get_legal_actions_inner(state_json, limit).map_err(JsValue::from)
}

pub(crate) fn invalid_action_err_json(message: String) -> WasmResult<String> {
    Ok(serde_json::to_string(&WireResult::<()>::Err {
        ok: false,
        error: WireEngineError {
            code: "INVALID_ACTION",
            message,
        },
    })?)
}

fn apply_action_inner(state_json: &str, action_json: &str) -> WasmResult<String> {
    let ws: WireGameState = serde_json::from_str(state_json)?;
    let wa: WireGameAction = match serde_json::from_str(action_json) {
        Ok(a) => a,
        Err(e) => return invalid_action_err_json(e.to_string()),
    };
    let core = wire_state_to_core(&ws)?;
    let core_action = match wa.to_core() {
        Ok(a) => a,
        Err(e) => return invalid_action_err_json(e.to_string()),
    };

    match apply_action(&core, core_action) {
        Ok(next_core) => {
            let events = synthesize_events(&ws, &core, &next_core, core_action);
            let player_meta: Vec<(String, String, String)> = ws
                .players
                .iter()
                .map(|p| (p.name.clone(), p.control.clone(), p.color.clone()))
                .collect();
            let next_wire = core_state_to_wire(
                &next_core,
                ws.seed,
                ws.ruleset,
                &player_meta,
                ws.cards_by_id,
                events,
            );
            Ok(serde_json::to_string(&WireResult::Ok {
                ok: true,
                value: next_wire,
            })?)
        }
        Err(e) => Ok(serde_json::to_string(&WireResult::<()>::Err {
            ok: false,
            error: map_engine_error(e),
        })?),
    }
}

#[wasm_bindgen]
pub fn wasm_apply_action(state_json: &str, action_json: &str) -> Result<String, JsValue> {
    apply_action_inner(state_json, action_json).map_err(JsValue::from)
}

fn validate_invariants_inner(state_json: &str) -> WasmResult<String> {
    let ws: WireGameState = serde_json::from_str(state_json)?;
    let core = wire_state_to_core(&ws)?;
    let v = validate_invariants(&core);
    Ok(serde_json::to_string(&v)?)
}

#[wasm_bindgen]
pub fn wasm_validate_invariants(state_json: &str) -> Result<String, JsValue> {
    validate_invariants_inner(state_json).map_err(JsValue::from)
}
