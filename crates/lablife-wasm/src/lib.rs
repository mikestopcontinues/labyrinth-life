#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

mod graph_bridge;
pub mod replay;
pub mod session;
pub mod wire;
pub mod wire_validate;

pub use graph_bridge::*;
pub use replay::{wasm_wire_replay_to_canonical_json, wire_replay_to_canonical_json};
pub use session::{WasmGameSession, create_session_from_request_json};

use crate::wire::{
    WireCardDef, WireDeckConfig, WireGameAction, WireGameEvent, WireGameState, WirePlayerConfig,
    WireRulesetConfig, core_state_to_wire, wire_deck_to_map_and_slice, wire_state_to_core,
};
use lablife_ai::fast_net::{FastNet, MpRuleCache};
use lablife_ai::heuristic::{AiDifficulty, choose_ai_action};
use lablife_ai::mcts::{AlphaZeroTier, CachedFastNet, run_mcts_with_cached_net};
use lablife_ai::simulate::run_simulation_with_policy;
use lablife_core::{
    DeckCard, DeckGenerationConfig, DeckSpec, ReplayValidationError, Seed,
    canonicalize_replay_json, compute_power_value_delta, compute_power_value_totals,
    compute_spec_hash, generate_deck, hash_seed,
};
use lablife_rules::engine::{apply_action, create_game, get_legal_actions, validate_invariants};
use lablife_rules::synthesize_turn_events;
use lablife_rules::types::{
    CardDef, EngineError, GameAction, GamePhase, GameState, Power, default_canonical_deck,
};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use wasm_bindgen::prelude::*;

pub(crate) const DEFAULT_MODEL_SLOT: &str = "default";

struct LoadedModel {
    net: FastNet,
    rule_cache: Option<MpRuleCache>,
}

thread_local! {
    static MODEL_SLOTS: RefCell<HashMap<String, LoadedModel>> = RefCell::new(HashMap::new());
    static LAST_WEIGHT_LOAD_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy)]
enum ParsedDifficulty {
    AlphaZero(AlphaZeroTier),
    Heuristic(AiDifficulty),
}

fn parse_difficulty(difficulty: &str) -> Result<ParsedDifficulty, &'static str> {
    if let Some(tier) = AlphaZeroTier::from_difficulty_str(difficulty) {
        return Ok(ParsedDifficulty::AlphaZero(tier));
    }
    match difficulty {
        "easy" => Ok(ParsedDifficulty::Heuristic(AiDifficulty::Easy)),
        "medium" => Ok(ParsedDifficulty::Heuristic(AiDifficulty::Medium)),
        "hard" => Ok(ParsedDifficulty::Heuristic(AiDifficulty::Hard)),
        _ => Err("Unknown AI difficulty."),
    }
}

pub fn choose_ai_action_checked(
    state: &GameState,
    difficulty: &str,
    rng_state: &mut u32,
    alphazero_sims: u32,
    slot: &str,
) -> Result<GameAction, &'static str> {
    let parsed = parse_difficulty(difficulty)?;
    if matches!(state.phase, GamePhase::GameOver { .. }) {
        return Err("Cannot choose AI action: game is already over.");
    }
    if get_legal_actions(state, 1).is_empty() {
        return Err("Cannot choose AI action: no legal actions available.");
    }
    Ok(choose_action_for_parsed(
        state,
        parsed,
        rng_state,
        alphazero_sims,
        slot,
    ))
}

fn choose_action_for_parsed(
    state: &GameState,
    difficulty: ParsedDifficulty,
    rng_state: &mut u32,
    alphazero_sims: u32,
    slot: &str,
) -> GameAction {
    match difficulty {
        ParsedDifficulty::AlphaZero(tier) => {
            let mut mcts_cfg = tier.mcts_config();
            if alphazero_sims > 0 {
                mcts_cfg.simulations = alphazero_sims as usize;
            }
            MODEL_SLOTS.with(|cell| {
                let mut borrow = cell.borrow_mut();
                if let Some(loaded) = borrow.get_mut(slot) {
                    let eval = CachedFastNet::with_optional_rule_cache(
                        &loaded.net,
                        loaded.rule_cache.take(),
                    );
                    let chosen = run_mcts_with_cached_net(state, &eval, &mcts_cfg, rng_state, None)
                        .chosen_action;
                    loaded.rule_cache = eval.into_rule_cache();
                    chosen
                } else {
                    choose_ai_action(state, AiDifficulty::Hard, rng_state)
                }
            })
        }
        ParsedDifficulty::Heuristic(diff) => choose_ai_action(state, diff, rng_state),
    }
}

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
pub(crate) struct WireEngineError {
    pub(crate) code: &'static str,
    pub(crate) message: String,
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

#[wasm_bindgen]
pub fn wasm_canonicalize_replay_json(raw_json: &str) -> Result<String, JsValue> {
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
    serde_json::to_string(&outcome).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn wasm_get_power_specs() -> Result<String, JsValue> {
    serde_json::to_string(&Power::all_specs()).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn wasm_compute_spec_hash(spec_json: &str) -> Result<String, JsValue> {
    let spec: DeckSpec =
        serde_json::from_str(spec_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(compute_spec_hash(&spec))
}

#[wasm_bindgen]
pub fn wasm_generate_deck(spec_json: &str) -> Result<String, JsValue> {
    let spec: DeckSpec =
        serde_json::from_str(spec_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let deck = generate_deck(&spec).map_err(|e| JsValue::from_str(&e.to_string()))?;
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
    serde_json::to_string(&out).map_err(|e| JsValue::from_str(&e.to_string()))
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
) -> Result<(Vec<DeckCard>, DeckGenerationConfig), JsValue> {
    let wire_cards: Vec<WireCardDef> =
        serde_json::from_str(cards_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let cfg = if config_json.is_empty() {
        DeckGenerationConfig::default()
    } else {
        let cfg_wire: WireDeckConfig =
            serde_json::from_str(config_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        DeckGenerationConfig::from(&cfg_wire)
    };
    Ok((wire_cards_to_deck_cards(wire_cards), cfg))
}

#[wasm_bindgen]
pub fn wasm_compute_power_value_delta(cards_json: &str, config_json: &str) -> Result<f64, JsValue> {
    let (deck_cards, cfg) = parse_deck_cards_and_config(cards_json, config_json)?;
    Ok(compute_power_value_delta(&deck_cards, &cfg))
}

#[wasm_bindgen]
pub fn wasm_compute_power_value_totals(
    cards_json: &str,
    config_json: &str,
) -> Result<String, JsValue> {
    let (deck_cards, cfg) = parse_deck_cards_and_config(cards_json, config_json)?;
    let totals = compute_power_value_totals(&deck_cards, &cfg);
    serde_json::to_string(&totals).map_err(|e| JsValue::from_str(&e.to_string()))
}

pub fn create_game_json_inner(options_json: &str) -> Result<String, String> {
    let req: CreateGameRequest = serde_json::from_str(options_json).map_err(|e| e.to_string())?;
    let seed = Seed::new(req.seed).map_err(str::to_owned)?;
    if !(2..=6).contains(&req.players.len()) {
        return Err(format!(
            "Player count must be between 2 and 6 (received {})",
            req.players.len()
        ));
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
    )
    .map_err(|e| e.to_string())?;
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
    serde_json::to_string(&wire_state).map_err(|e| e.to_string())
}

#[wasm_bindgen]
pub fn wasm_create_game(options_json: &str) -> Result<String, JsValue> {
    create_game_json_inner(options_json).map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn wasm_get_legal_actions(state_json: &str, limit: u32) -> Result<String, JsValue> {
    let ws: WireGameState =
        serde_json::from_str(state_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let core = wire_state_to_core(&ws).map_err(|e| JsValue::from_str(&e))?;
    let lim = if limit == 0 {
        usize::MAX
    } else {
        limit as usize
    };
    let acts: Vec<WireGameAction> = get_legal_actions(&core, lim)
        .into_iter()
        .map(WireGameAction::from_core)
        .collect();
    serde_json::to_string(&acts).map_err(|e| JsValue::from_str(&e.to_string()))
}

pub(crate) fn invalid_action_err_json(message: String) -> Result<String, String> {
    serde_json::to_string(&WireResult::<()>::Err {
        ok: false,
        error: WireEngineError {
            code: "INVALID_ACTION",
            message,
        },
    })
    .map_err(|err| err.to_string())
}

#[wasm_bindgen]
pub fn wasm_apply_action(state_json: &str, action_json: &str) -> Result<String, JsValue> {
    let ws: WireGameState =
        serde_json::from_str(state_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let wa: WireGameAction = match serde_json::from_str(action_json) {
        Ok(a) => a,
        Err(e) => {
            return invalid_action_err_json(e.to_string()).map_err(|err| JsValue::from_str(&err));
        }
    };
    let core = wire_state_to_core(&ws).map_err(|e| JsValue::from_str(&e))?;
    let core_action = match wa.to_core() {
        Ok(a) => a,
        Err(e) => return invalid_action_err_json(e).map_err(|err| JsValue::from_str(&err)),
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
            serde_json::to_string(&WireResult::Ok {
                ok: true,
                value: next_wire,
            })
            .map_err(|e| JsValue::from_str(&e.to_string()))
        }
        Err(e) => serde_json::to_string(&WireResult::<()>::Err {
            ok: false,
            error: map_engine_error(e),
        })
        .map_err(|e| JsValue::from_str(&e.to_string())),
    }
}

#[wasm_bindgen]
pub fn wasm_validate_invariants(state_json: &str) -> Result<String, JsValue> {
    let ws: WireGameState =
        serde_json::from_str(state_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let core = wire_state_to_core(&ws).map_err(|e| JsValue::from_str(&e))?;
    let v = validate_invariants(&core);
    serde_json::to_string(&v).map_err(|e| JsValue::from_str(&e.to_string()))
}

pub fn load_model_slot_inner(slot: &str, bytes: &[u8]) -> Result<(), String> {
    match FastNet::from_bytes(bytes) {
        Ok(net) => {
            MODEL_SLOTS.with(|cell| {
                cell.borrow_mut().insert(
                    slot.to_string(),
                    LoadedModel {
                        net,
                        rule_cache: None,
                    },
                );
            });
            LAST_WEIGHT_LOAD_ERROR.with(|cell| *cell.borrow_mut() = None);
            Ok(())
        }
        Err(err) => {
            let msg = err.to_string();
            LAST_WEIGHT_LOAD_ERROR.with(|cell| *cell.borrow_mut() = Some(msg.clone()));
            Err(msg)
        }
    }
}

#[wasm_bindgen]
pub fn wasm_load_model_slot(slot: &str, bytes: &[u8]) -> Result<(), JsValue> {
    load_model_slot_inner(slot, bytes).map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn wasm_has_model_slot(slot: &str) -> bool {
    MODEL_SLOTS.with(|cell| cell.borrow().contains_key(slot))
}

#[wasm_bindgen]
pub fn wasm_last_weight_load_error() -> Option<String> {
    LAST_WEIGHT_LOAD_ERROR.with(|cell| cell.borrow().clone())
}

#[doc(hidden)]
pub fn model_slot_has_rule_cache(slot: &str) -> bool {
    MODEL_SLOTS.with(|cell| {
        cell.borrow()
            .get(slot)
            .is_some_and(|loaded| loaded.rule_cache.is_some())
    })
}

#[wasm_bindgen]
pub fn wasm_load_alphazero_weights(bytes: &[u8]) -> Result<(), JsValue> {
    wasm_load_model_slot(DEFAULT_MODEL_SLOT, bytes)
}

#[wasm_bindgen]
pub fn wasm_has_alphazero_weights() -> bool {
    wasm_has_model_slot(DEFAULT_MODEL_SLOT)
}

#[wasm_bindgen]
pub fn wasm_choose_ai_action(
    state_json: &str,
    difficulty: &str,
    rng_seed: &str,
    alphazero_sims: u32,
) -> Result<String, JsValue> {
    let ws: WireGameState =
        serde_json::from_str(state_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let core = wire_state_to_core(&ws).map_err(|e| JsValue::from_str(&e))?;
    let mut rng_state = hash_seed(rng_seed);
    let act = choose_ai_action_checked(
        &core,
        difficulty,
        &mut rng_state,
        alphazero_sims,
        DEFAULT_MODEL_SLOT,
    )
    .map_err(JsValue::from_str)?;

    serde_json::to_string(&WireGameAction::from_core(act))
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SimulationRequest {
    games: usize,
    difficulties: Vec<String>,
    ruleset: WireRulesetConfig,
    target_points: i16,
    seed_prefix: String,
    max_steps_per_game: usize,
    check_invariants: bool,
    prebuilt_decks: Option<Vec<Vec<WireCardDef>>>,
    alphazero_sims: Option<u32>,
}

pub fn run_simulation_json_inner(options_json: &str) -> Result<String, String> {
    let req: SimulationRequest = serde_json::from_str(options_json).map_err(|e| e.to_string())?;
    if req.difficulties.is_empty() {
        return Err("Simulation difficulties must not be empty.".to_owned());
    }
    let diffs: Vec<ParsedDifficulty> = req
        .difficulties
        .iter()
        .map(|d| parse_difficulty(d.as_str()).map_err(str::to_owned))
        .collect::<Result<_, _>>()?;
    let core_rs = req.ruleset.to_core();
    let decks_vec: Option<Vec<Arc<[CardDef]>>> = if let Some(raw_decks) = req.prebuilt_decks {
        let mut out = Vec::with_capacity(raw_decks.len());
        for d in raw_decks {
            let (arr, _) = wire_deck_to_map_and_slice(d)?;
            out.push(arr);
        }
        Some(out)
    } else {
        None
    };

    let sims = req.alphazero_sims.unwrap_or(48) as usize;

    let report = run_simulation_with_policy(
        &req.ruleset.id,
        &req.seed_prefix,
        req.games,
        diffs.len(),
        req.target_points,
        &core_rs,
        decks_vec.as_deref(),
        req.max_steps_per_game,
        req.check_invariants,
        |state, actor, rng| {
            let d =
                diffs[lablife_rules::engine::team_id(state, actor as u8) as usize % diffs.len()];
            let override_sims = req.alphazero_sims.map_or(0, |_| sims as u32);
            choose_action_for_parsed(state, d, rng, override_sims, DEFAULT_MODEL_SLOT)
        },
    )
    .map_err(|e| e.to_string())?;

    serde_json::to_string(&report).map_err(|e| e.to_string())
}

#[wasm_bindgen]
pub fn wasm_run_simulation(options_json: &str) -> Result<String, JsValue> {
    run_simulation_json_inner(options_json).map_err(|e| JsValue::from_str(&e))
}
