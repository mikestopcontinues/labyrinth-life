use crate::wire::{wire_cards_to_slice, WireGameAction};
use crate::{choose_ai_action_checked, CreateGameRequest, DEFAULT_MODEL_SLOT};
use lablife_core::{hash_seed, DeckGenerationConfig};
use lablife_rules::types::{default_canonical_deck, GameAction};
use lablife_rules::GameSession;
use std::collections::{BTreeMap, HashMap};
use wasm_bindgen::prelude::*;

/// Pure-Rust builder backing `WasmGameSession::new` (shared with native host tests).
pub fn create_session_from_request_json(request_json: &str) -> Result<GameSession, String> {
    let req: CreateGameRequest =
        serde_json::from_str(request_json).map_err(|e| e.to_string())?;
    let player_names: Vec<String> = req.players.iter().map(|p| p.name.clone()).collect();
    let mut role_names = HashMap::new();
    let prebuilt_deck = if let Some(ref raw_deck) = req.deck {
        let mut by_id = BTreeMap::new();
        for c in raw_deck {
            role_names.insert(c.id, c.role_name.clone());
            by_id.insert(c.id.to_string(), c.clone());
        }
        Some(wire_cards_to_slice(&by_id)?)
    } else if let Some(ref deck_cfg) = req.deck_config {
        let cfg = DeckGenerationConfig::from(deck_cfg);
        let (arr, _) = default_canonical_deck(&req.seed, cfg)?;
        Some(arr)
    } else {
        None
    };
    GameSession::new(
        req.seed,
        player_names,
        req.target_points,
        req.ruleset.to_core(),
        prebuilt_deck,
        role_names,
    )
    .map_err(|e| e.to_string())
}

/// Stateful WASM handle over `lablife_rules::GameSession` eliminating per-click full-state JSON
/// marshaling and exposing 1-click schema-versioned `GameReplay` export/import.
#[wasm_bindgen]
pub struct WasmGameSession {
    inner: GameSession,
}

#[wasm_bindgen]
impl WasmGameSession {
    #[wasm_bindgen(constructor)]
    pub fn new(request_json: &str) -> Result<Self, JsValue> {
        let inner =
            create_session_from_request_json(request_json).map_err(|e| JsValue::from_str(&e))?;
        Ok(Self { inner })
    }

    pub fn from_replay_json(replay_json: &str) -> Result<Self, JsValue> {
        let replay: lablife_core::GameReplay<GameAction> =
            serde_json::from_str(replay_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let inner = GameSession::replay_from(&replay, None, None)
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        Ok(Self { inner })
    }

    pub fn apply_action_json(&mut self, action_json: &str) -> Result<String, JsValue> {
        let wire_act: WireGameAction =
            serde_json::from_str(action_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let core_act = wire_act.to_core().map_err(|e| JsValue::from_str(&e))?;
        let delta = self
            .inner
            .apply(core_act)
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        serde_json::to_string(&delta).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn legal_actions_json(&self, max_actions: usize) -> Result<String, JsValue> {
        let acts: Vec<WireGameAction> = self
            .inner
            .legal_actions(max_actions)
            .into_iter()
            .map(WireGameAction::from_core)
            .collect();
        serde_json::to_string(&acts).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn events_json(&self) -> Result<String, JsValue> {
        serde_json::to_string(self.inner.events()).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn to_replay_json(&self) -> Result<String, JsValue> {
        let replay = self
            .inner
            .to_replay()
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        serde_json::to_string(&replay).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn is_game_over(&self) -> bool {
        self.inner.is_game_over()
    }

    #[allow(clippy::needless_pass_by_value)]
    pub fn choose_ai_action_json(
        &self,
        difficulty: &str,
        rng_seed: &str,
        alphazero_sims: u32,
        model_slot: Option<String>,
    ) -> Result<String, JsValue> {
        let mut rng_state = hash_seed(rng_seed);
        let slot = model_slot.as_deref().unwrap_or(DEFAULT_MODEL_SLOT);
        let act = choose_ai_action_checked(
            self.inner.state(),
            difficulty,
            &mut rng_state,
            alphazero_sims,
            slot,
        )
        .map_err(JsValue::from_str)?;
        serde_json::to_string(&WireGameAction::from_core(act))
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }
}
