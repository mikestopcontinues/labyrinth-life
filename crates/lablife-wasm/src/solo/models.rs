use crate::error::{WasmError, WasmResult};
use lablife_core::hash_seed_64;
use lablife_solo::engine::get_legal_actions;
use lablife_solo::types::{SoloAction, SoloPhase, SoloState, SplitMix64};
use lablife_solo_ai::{
    SoloAgentConfig, SoloAgentTier, SoloFastNet, SoloFastWorkspace, SoloGumbelConfig,
    SoloRuleCache, choose_action_with_policy, encode_solo_rule_features,
    run_solo_gumbel_mcts_with_cache,
};
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

pub const DEFAULT_SOLO_MODEL_SLOT: &str = "solo.alphazero.active";

struct LoadedSoloModel {
    net: SoloFastNet,
    rule_cache: Option<(String, SoloRuleCache)>,
    workspace: Box<SoloFastWorkspace>,
}

thread_local! {
    static SOLO_MODEL_SLOTS: RefCell<HashMap<String, LoadedSoloModel>> = RefCell::new(HashMap::new());
    static LAST_SOLO_WEIGHT_LOAD_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn load_solo_model_slot_inner(slot: &str, bytes: &[u8]) -> WasmResult<()> {
    match SoloFastNet::from_bytes(bytes) {
        Ok(net) => {
            let model = LoadedSoloModel {
                net,
                rule_cache: None,
                workspace: Box::new(SoloFastWorkspace::new()),
            };
            SOLO_MODEL_SLOTS.with(|cell| {
                cell.borrow_mut().insert(slot.to_owned(), model);
            });
            LAST_SOLO_WEIGHT_LOAD_ERROR.with(|cell| *cell.borrow_mut() = None);
            Ok(())
        }
        Err(err) => {
            LAST_SOLO_WEIGHT_LOAD_ERROR.with(|cell| *cell.borrow_mut() = Some(err.to_string()));
            Err(WasmError::SoloWeights(err))
        }
    }
}

#[wasm_bindgen]
pub fn wasm_load_solo_model_slot(slot: &str, bytes: &[u8]) -> Result<(), JsValue> {
    load_solo_model_slot_inner(slot, bytes).map_err(JsValue::from)
}

#[wasm_bindgen]
pub fn wasm_has_solo_model_slot(slot: &str) -> bool {
    SOLO_MODEL_SLOTS.with(|cell| cell.borrow().contains_key(slot))
}

#[wasm_bindgen]
pub fn wasm_last_solo_weight_load_error() -> Option<String> {
    LAST_SOLO_WEIGHT_LOAD_ERROR.with(|cell| cell.borrow().clone())
}

#[derive(Clone, Copy)]
enum SoloHintMode {
    Neural { policy_only: bool },
    Heuristic(SoloAgentTier),
}

fn parse_solo_hint_mode(difficulty: &str) -> WasmResult<SoloHintMode> {
    match difficulty {
        "az" | "alphazero" => Ok(SoloHintMode::Neural { policy_only: false }),
        "pol" | "policy" => Ok(SoloHintMode::Neural { policy_only: true }),
        "greedy" => Ok(SoloHintMode::Heuristic(SoloAgentTier::Greedy)),
        "ismcts32" | "club" => Ok(SoloHintMode::Heuristic(SoloAgentTier::Ismcts32)),
        "ismcts128" | "expert" => Ok(SoloHintMode::Heuristic(SoloAgentTier::Ismcts128)),
        "random" => Ok(SoloHintMode::Heuristic(SoloAgentTier::Random)),
        other => Err(WasmError::InvalidDifficulty(format!(
            "Unknown solo AI difficulty: {other}"
        ))),
    }
}

/// Selects a validated legal hint/autoplay action for a live `SoloState`.
///
/// When neural tiers (`"az"`, `"alphazero"`, `"pol"`, `"policy"`) are requested and `slot` holds
/// a loaded `SoloFastNet` (`LLNN`), runs `run_solo_gumbel_mcts_with_cache`; otherwise falls back
/// cleanly to `Greedy` for `"pol"`/`"policy"` and `Ismcts32` for `"az"`/`"alphazero"`.
pub fn choose_solo_hint_action_checked(
    state: &SoloState,
    difficulty: &str,
    rng_seed: &str,
    sims: u32,
    slot: &str,
) -> WasmResult<SoloAction> {
    let mode = parse_solo_hint_mode(difficulty)?;
    if matches!(state.phase, SoloPhase::GameOver { .. }) {
        return Err(WasmError::AiUnavailable(
            "Cannot choose solo hint action: game is already over.",
        ));
    }
    if get_legal_actions(state, 1).is_empty() {
        return Err(WasmError::AiUnavailable(
            "Cannot choose solo hint action: no legal actions available.",
        ));
    }

    let mut rng = SplitMix64::new(hash_seed_64(rng_seed));
    match mode {
        SoloHintMode::Neural { policy_only } => {
            let eff_sims = if policy_only {
                0
            } else if sims == 0 {
                32
            } else {
                (sims as usize).min(128)
            };
            let cfg = if eff_sims == 0 {
                SoloGumbelConfig::policy_only()
            } else {
                SoloGumbelConfig::eval_az(eff_sims)
            };
            let neural_action = SOLO_MODEL_SLOTS.with(|cell| {
                let mut borrow = cell.borrow_mut();
                let loaded = borrow.get_mut(slot)?;
                let cfg_id = state.config.config_id();
                let cache = match &loaded.rule_cache {
                    Some((cached_id, c)) if cached_id == &cfg_id => c,
                    _ => {
                        let rf = encode_solo_rule_features(&state.config);
                        let built = loaded.net.prepare_rule_cache(&rf);
                        loaded.rule_cache = Some((cfg_id, built));
                        &loaded.rule_cache.as_ref()?.1
                    }
                };
                Some(
                    run_solo_gumbel_mcts_with_cache(
                        state,
                        &loaded.net,
                        cache,
                        loaded.workspace.as_mut(),
                        cfg,
                        &mut rng,
                    )
                    .action,
                )
            });
            if let Some(action) = neural_action {
                return Ok(action);
            }
            let fallback_tier = if policy_only {
                SoloAgentTier::Greedy
            } else {
                SoloAgentTier::Ismcts32
            };
            Ok(
                choose_action_with_policy(
                    state,
                    SoloAgentConfig::for_tier(fallback_tier),
                    &mut rng,
                )
                .action,
            )
        }
        SoloHintMode::Heuristic(tier) => {
            Ok(choose_action_with_policy(state, SoloAgentConfig::for_tier(tier), &mut rng).action)
        }
    }
}
