use crate::error::{WasmError, WasmResult};
use crate::wire::{
    WireCardDef, WireGameAction, WireGameState, wire_deck_to_map_and_slice, wire_state_to_core,
};
use lablife_ai::fast_net::{FastNet, MpRuleCache};
use lablife_ai::heuristic::{AiDifficulty, choose_ai_action};
use lablife_ai::mcts::{AlphaZeroTier, CachedFastNet, run_mcts_with_cached_net};
use lablife_ai::simulate::run_simulation_with_policy;
use lablife_core::{RulesetSpec, hash_seed};
use lablife_rules::engine::get_legal_actions;
use lablife_rules::types::{CardDef, GameAction, GamePhase, GameState};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::HashMap;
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

fn parse_difficulty(difficulty: &str) -> WasmResult<ParsedDifficulty> {
    if let Some(tier) = AlphaZeroTier::from_difficulty_str(difficulty) {
        return Ok(ParsedDifficulty::AlphaZero(tier));
    }
    match difficulty {
        "easy" => Ok(ParsedDifficulty::Heuristic(AiDifficulty::Easy)),
        "medium" => Ok(ParsedDifficulty::Heuristic(AiDifficulty::Medium)),
        "hard" => Ok(ParsedDifficulty::Heuristic(AiDifficulty::Hard)),
        _ => Err(WasmError::InvalidDifficulty(format!(
            "Unknown AI difficulty: {difficulty}"
        ))),
    }
}

pub fn choose_ai_action_checked(
    state: &GameState,
    difficulty: &str,
    rng_state: &mut u32,
    alphazero_sims: u32,
    slot: &str,
) -> WasmResult<GameAction> {
    let parsed = parse_difficulty(difficulty)?;
    if matches!(state.phase, GamePhase::GameOver { .. }) {
        return Err(WasmError::AiUnavailable(
            "Cannot choose AI action: game is already over.",
        ));
    }
    if get_legal_actions(state, 1).is_empty() {
        return Err(WasmError::AiUnavailable(
            "Cannot choose AI action: no legal actions available.",
        ));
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
                mcts_cfg =
                    mcts_cfg.with_eval_budget(mcts_cfg.determinizations(), alphazero_sims as usize);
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

pub fn load_model_slot_inner(slot: &str, bytes: &[u8]) -> WasmResult<()> {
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
            LAST_WEIGHT_LOAD_ERROR.with(|cell| *cell.borrow_mut() = Some(err.to_string()));
            Err(WasmError::Weights(err))
        }
    }
}

#[wasm_bindgen]
pub fn wasm_load_model_slot(slot: &str, bytes: &[u8]) -> Result<(), JsValue> {
    load_model_slot_inner(slot, bytes).map_err(JsValue::from)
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

fn choose_ai_action_json_inner(
    state_json: &str,
    difficulty: &str,
    rng_seed: &str,
    alphazero_sims: u32,
) -> WasmResult<String> {
    let ws: WireGameState = serde_json::from_str(state_json)?;
    let core = wire_state_to_core(&ws)?;
    let mut rng_state = hash_seed(rng_seed);
    let act = choose_ai_action_checked(
        &core,
        difficulty,
        &mut rng_state,
        alphazero_sims,
        DEFAULT_MODEL_SLOT,
    )?;
    Ok(serde_json::to_string(&WireGameAction::from_core(act))?)
}

#[wasm_bindgen]
pub fn wasm_choose_ai_action(
    state_json: &str,
    difficulty: &str,
    rng_seed: &str,
    alphazero_sims: u32,
) -> Result<String, JsValue> {
    choose_ai_action_json_inner(state_json, difficulty, rng_seed, alphazero_sims)
        .map_err(JsValue::from)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SimulationRequest {
    games: usize,
    difficulties: Vec<String>,
    ruleset: RulesetSpec,
    #[serde(default)]
    ruleset_id: Option<String>,
    target_points: i16,
    seed_prefix: String,
    max_steps_per_game: usize,
    check_invariants: bool,
    prebuilt_decks: Option<Vec<Vec<WireCardDef>>>,
    alphazero_sims: Option<u32>,
}

pub fn run_simulation_json_inner(options_json: &str) -> WasmResult<String> {
    let req: SimulationRequest = serde_json::from_str(options_json)?;
    if req.difficulties.is_empty() {
        return Err(WasmError::Validation(
            "Simulation difficulties must not be empty.".to_owned(),
        ));
    }
    let diffs: Vec<ParsedDifficulty> = req
        .difficulties
        .iter()
        .map(|d| parse_difficulty(d.as_str()))
        .collect::<WasmResult<_>>()?;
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
    let spec_hash = req.ruleset.spec_hash();
    let ruleset_id = req
        .ruleset_id
        .as_deref()
        .unwrap_or_else(|| spec_hash.as_str());

    let report = run_simulation_with_policy(
        ruleset_id,
        &req.seed_prefix,
        req.games,
        diffs.len(),
        req.target_points,
        &req.ruleset,
        decks_vec.as_deref(),
        req.max_steps_per_game,
        req.check_invariants,
        |state, actor, rng| {
            let d = diffs[actor % diffs.len()];
            let override_sims = req.alphazero_sims.map_or(0, |_| sims as u32);
            choose_action_for_parsed(state, d, rng, override_sims, DEFAULT_MODEL_SLOT)
        },
    )?;

    Ok(serde_json::to_string(&report)?)
}

#[wasm_bindgen]
pub fn wasm_run_simulation(options_json: &str) -> Result<String, JsValue> {
    run_simulation_json_inner(options_json).map_err(JsValue::from)
}
