pub mod models;
pub mod presets;
mod view;
pub mod wire;
mod wire_action;

pub use models::{
    DEFAULT_SOLO_MODEL_SLOT, choose_solo_hint_action_checked, load_solo_model_slot_inner,
    wasm_has_solo_model_slot, wasm_last_solo_weight_load_error, wasm_load_solo_model_slot,
};
pub use presets::{
    ALL_SOLO_PRESET_IDS, SOLO_PRESET_PATRON_TOUR, SOLO_PRESET_PATRON_TOUR_DUAL_LENS,
    SOLO_PRESET_SHADOW_HUNT, SOLO_PRESET_SHADOW_HUNT_CLEAN, SOLO_PRESET_THE_OTHER_YOU,
    SOLO_PRESET_THE_OTHER_YOU_CROSS_TWIN, SOLO_PRESET_USURPERS_WAKE,
    SOLO_PRESET_USURPERS_WAKE_CLEAN, WireSoloPresetMeta, all_solo_preset_meta, build_solo_deck,
    build_solo_deck_with_roles, build_solo_preset_config, detect_solo_preset_id,
};
pub use wire::{
    WireSoloAction, WireSoloActor, WireSoloAfterMove, WireSoloDefeatReason, WireSoloEvent,
    WireSoloHunterPawn, WireSoloModeState, WireSoloMoveKind, WireSoloOutcome, WireSoloPhase,
    WireSoloState, core_solo_state_to_wire,
};

use self::view::{
    append_solo_wire_event_json, build_solo_wire_events_cache,
    serialize_solo_state_with_cached_events,
};
use crate::error::{WasmError, WasmResult};
use crate::wire::WireCardDef;
use crate::{WireEngineError, WireResult, invalid_action_err_json};
use lablife_core::{MAX_REPLAY_BYTES, ReplayValidationError, Seed};
use lablife_rules::types::CardDef;
use lablife_solo::error::SoloError;
use lablife_solo::{SoloReplay, SoloSession, assert_solo_invariants};
use std::collections::BTreeMap;
use std::sync::Arc;
use wasm_bindgen::prelude::*;

fn map_solo_error(e: SoloError) -> WireEngineError {
    match e {
        SoloError::GameOver => WireEngineError {
            code: "GAME_OVER",
            message: "Solo game is already over.".to_owned(),
        },
        SoloError::InvalidPhase(msg) => WireEngineError {
            code: "INVALID_PHASE",
            message: msg.to_owned(),
        },
        SoloError::InvalidConfig(msg) => WireEngineError {
            code: "INVALID_CONFIG",
            message: msg,
        },
        SoloError::InvalidSeed(msg) => WireEngineError {
            code: "INVALID_CONFIG",
            message: msg.to_owned(),
        },
        SoloError::SetupPoolExhausted { .. }
        | SoloError::InvalidSetupPosition(_)
        | SoloError::CardNotInHand
        | SoloError::PowerNotLive
        | SoloError::UnexpectedResolvePowerAction { .. }
        | SoloError::IllegalAction { .. }
        | SoloError::InvalidReplay(_) => WireEngineError {
            code: "INVALID_ACTION",
            message: e.to_string(),
        },
    }
}

fn make_solo_init_event(preset_id: &str, config_label: &str) -> WireSoloEvent {
    WireSoloEvent {
        seq: 1,
        turn: 0,
        actor: WireSoloActor::Primary,
        kind: "game-start".to_owned(),
        summary: format!("Started solo mode '{preset_id}' ({config_label})."),
        power: None,
        fizzled: None,
        points_delta: None,
    }
}

/// Returns JSON metadata for all 8 playable solo presets (4 `v7` baselines + 4 `wave1` winners).
#[wasm_bindgen]
pub fn wasm_solo_mode_presets_json() -> Result<String, JsValue> {
    all_solo_preset_meta()
        .and_then(|meta| Ok(serde_json::to_string(&meta)?))
        .map_err(JsValue::from)
}

/// Stateful WASM handle over `lablife_solo::SoloSession` providing strict legality validation,
/// deterministic event synthesis, rewind, replay export/import, invariant checking, and optional
/// neural/heuristic hint actions across all 8 playable 1P solo presets (`v7` + `wave1`).
#[wasm_bindgen]
pub struct WasmSoloSession {
    inner: SoloSession,
    preset_id: String,
    prebuilt_deck: Arc<[CardDef]>,
    cards_by_id: BTreeMap<String, WireCardDef>,
    init_event: WireSoloEvent,
    wire_events: Vec<WireSoloEvent>,
    wire_events_json: String,
}

impl WasmSoloSession {
    pub fn from_preset_inner(seed_raw: &str, preset_id: &str) -> WasmResult<Self> {
        Self::from_preset_with_deck_inner(seed_raw, preset_id, None)
    }

    pub fn from_preset_with_deck_inner(
        seed_raw: &str,
        preset_id: &str,
        deck_json: Option<&str>,
    ) -> WasmResult<Self> {
        let seed = Seed::new(seed_raw).map_err(WasmError::Seed)?;
        let config = build_solo_preset_config(preset_id)?;
        let (prebuilt_deck, cards_by_id) = build_solo_deck_with_roles(seed.as_str(), deck_json)?;
        let init_event = make_solo_init_event(preset_id, &config.label);
        let inner = SoloSession::new(seed.as_str(), config, Arc::clone(&prebuilt_deck))?;
        let (wire_events, wire_events_json) =
            build_solo_wire_events_cache(&init_event, inner.events())?;
        Ok(Self {
            inner,
            preset_id: preset_id.to_owned(),
            prebuilt_deck,
            cards_by_id,
            init_event,
            wire_events,
            wire_events_json,
        })
    }

    pub fn from_replay_json_inner(replay_json: &str) -> WasmResult<Self> {
        Self::from_replay_with_deck_inner(replay_json, None)
    }

    pub fn from_replay_with_deck_inner(
        replay_json: &str,
        deck_json: Option<&str>,
    ) -> WasmResult<Self> {
        if replay_json.len() > MAX_REPLAY_BYTES {
            return Err(WasmError::ReplayValidation(
                ReplayValidationError::PayloadTooLarge {
                    max_bytes: MAX_REPLAY_BYTES,
                    actual_bytes: replay_json.len(),
                },
            ));
        }
        let replay: SoloReplay = serde_json::from_str(replay_json)?;
        replay.validate()?;
        let (prebuilt_deck, cards_by_id) =
            build_solo_deck_with_roles(replay.seed.as_str(), deck_json)?;
        let preset_id = detect_solo_preset_id(&replay.config);
        let init_event = make_solo_init_event(&preset_id, &replay.config.label);
        let inner = SoloSession::replay_from(&replay, Arc::clone(&prebuilt_deck))?;
        let (wire_events, wire_events_json) =
            build_solo_wire_events_cache(&init_event, inner.events())?;
        Ok(Self {
            inner,
            preset_id,
            prebuilt_deck,
            cards_by_id,
            init_event,
            wire_events,
            wire_events_json,
        })
    }

    pub fn state_json_inner(&self, include_cards: bool) -> WasmResult<String> {
        let empty_cards = BTreeMap::new();
        let cards_ref = if include_cards {
            &self.cards_by_id
        } else {
            &empty_cards
        };
        serialize_solo_state_with_cached_events(
            self.inner.state(),
            &self.preset_id,
            self.inner.seed().as_str(),
            cards_ref,
            &self.wire_events,
            &self.wire_events_json,
            self.inner.action_log().len(),
            false,
        )
    }

    pub fn legal_actions_json_inner(&self, max_actions: usize) -> WasmResult<String> {
        let limit = if max_actions == 0 {
            usize::MAX
        } else {
            max_actions
        };
        let acts: Vec<WireSoloAction> = self
            .inner
            .legal_actions(limit)
            .into_iter()
            .map(WireSoloAction::from_core)
            .collect();
        Ok(serde_json::to_string(&acts)?)
    }

    pub fn apply_action_inner(&mut self, action_json: &str) -> WasmResult<String> {
        let wire_act: WireSoloAction = serde_json::from_str(action_json)?;
        let core_act = wire_act.to_core()?;
        let delta = self.inner.apply(core_act)?;
        let mut shifted_events = Vec::with_capacity(delta.events.len());
        for ev in &delta.events {
            let mut shifted = WireSoloEvent::from(ev);
            shifted.seq += 1;
            append_solo_wire_event_json(&mut self.wire_events_json, &shifted)?;
            self.wire_events.push(shifted.clone());
            shifted_events.push(shifted);
        }
        Ok(serde_json::to_string(&WireSoloTurnDeltaWire {
            events: shifted_events,
            is_game_over: delta.is_game_over,
        })?)
    }

    pub fn apply_action_and_state_inner(
        &mut self,
        action_json: &str,
        include_cards: bool,
    ) -> WasmResult<String> {
        let wire_act: WireSoloAction = match serde_json::from_str(action_json) {
            Ok(a) => a,
            Err(e) => return invalid_action_err_json(e.to_string()),
        };
        let core_act = match wire_act.to_core() {
            Ok(a) => a,
            Err(e) => return invalid_action_err_json(e.to_string()),
        };
        match self.inner.apply(core_act) {
            Ok(delta) => {
                for ev in &delta.events {
                    let mut shifted = WireSoloEvent::from(ev);
                    shifted.seq += 1;
                    append_solo_wire_event_json(&mut self.wire_events_json, &shifted)?;
                    self.wire_events.push(shifted);
                }
                let empty_cards = BTreeMap::new();
                let cards_ref = if include_cards {
                    &self.cards_by_id
                } else {
                    &empty_cards
                };
                serialize_solo_state_with_cached_events(
                    self.inner.state(),
                    &self.preset_id,
                    self.inner.seed().as_str(),
                    cards_ref,
                    &self.wire_events,
                    &self.wire_events_json,
                    self.inner.action_log().len(),
                    true,
                )
            }
            Err(e) => Ok(serde_json::to_string(&WireResult::<()>::Err {
                ok: false,
                error: map_solo_error(e),
            })?),
        }
    }

    pub fn rewind_to_inner(
        &mut self,
        action_count: usize,
        include_cards: bool,
    ) -> WasmResult<String> {
        let current_count = self.inner.action_log().len();
        if action_count > current_count {
            return Err(WasmError::Validation(format!(
                "Cannot rewind solo session to action_count {action_count}: only {current_count} recorded actions."
            )));
        }
        if action_count < current_count {
            let mut rebuilt = SoloSession::new(
                self.inner.seed().as_str(),
                self.inner.config().clone(),
                Arc::clone(&self.prebuilt_deck),
            )?;
            for &act in &self.inner.action_log()[..action_count] {
                rebuilt.apply(act)?;
            }
            self.inner = rebuilt;
            let (wire_events, wire_events_json) =
                build_solo_wire_events_cache(&self.init_event, self.inner.events())?;
            self.wire_events = wire_events;
            self.wire_events_json = wire_events_json;
        }
        self.state_json_inner(include_cards)
    }

    pub fn to_replay_json_inner(&self) -> WasmResult<String> {
        let replay = self.inner.to_replay()?;
        Ok(serde_json::to_string(&replay)?)
    }

    pub fn events_json_inner(&self) -> WasmResult<String> {
        let mut out = String::with_capacity(self.wire_events_json.len() + 2);
        out.push('[');
        out.push_str(&self.wire_events_json);
        out.push(']');
        Ok(out)
    }

    pub fn validate_invariants_json_inner(&self) -> WasmResult<String> {
        let violations = assert_solo_invariants(self.inner.state());
        Ok(serde_json::to_string(&violations)?)
    }

    pub fn choose_hint_action_json_inner(
        &self,
        difficulty: &str,
        rng_seed: &str,
        sims: u32,
        model_slot: Option<&str>,
    ) -> WasmResult<String> {
        let slot = model_slot.unwrap_or(DEFAULT_SOLO_MODEL_SLOT);
        let act =
            choose_solo_hint_action_checked(self.inner.state(), difficulty, rng_seed, sims, slot)?;
        Ok(serde_json::to_string(&WireSoloAction::from_core(act))?)
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct WireSoloTurnDeltaWire {
    events: Vec<WireSoloEvent>,
    is_game_over: bool,
}

#[wasm_bindgen]
impl WasmSoloSession {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::needless_pass_by_value)]
    pub fn new(seed: &str, preset_id: &str, deck_json: Option<String>) -> Result<Self, JsValue> {
        Self::from_preset_with_deck_inner(seed, preset_id, deck_json.as_deref())
            .map_err(JsValue::from)
    }

    #[allow(clippy::needless_pass_by_value)]
    pub fn from_replay_json(replay_json: &str, deck_json: Option<String>) -> Result<Self, JsValue> {
        Self::from_replay_with_deck_inner(replay_json, deck_json.as_deref()).map_err(JsValue::from)
    }

    pub fn state_json(&self, include_cards: bool) -> Result<String, JsValue> {
        self.state_json_inner(include_cards).map_err(JsValue::from)
    }

    pub fn legal_actions_json(&self, max_actions: usize) -> Result<String, JsValue> {
        self.legal_actions_json_inner(max_actions)
            .map_err(JsValue::from)
    }

    pub fn apply_action_json(&mut self, action_json: &str) -> Result<String, JsValue> {
        self.apply_action_inner(action_json).map_err(JsValue::from)
    }

    pub fn apply_action_and_state_json(
        &mut self,
        action_json: &str,
        include_cards: bool,
    ) -> Result<String, JsValue> {
        self.apply_action_and_state_inner(action_json, include_cards)
            .map_err(JsValue::from)
    }

    pub fn rewind_to(
        &mut self,
        action_count: usize,
        include_cards: bool,
    ) -> Result<String, JsValue> {
        self.rewind_to_inner(action_count, include_cards)
            .map_err(JsValue::from)
    }

    pub fn action_count(&self) -> usize {
        self.inner.action_log().len()
    }

    pub fn events_json(&self) -> Result<String, JsValue> {
        self.events_json_inner().map_err(JsValue::from)
    }

    pub fn to_replay_json(&self) -> Result<String, JsValue> {
        self.to_replay_json_inner().map_err(JsValue::from)
    }

    pub fn is_game_over(&self) -> bool {
        self.inner.is_game_over()
    }

    pub fn validate_invariants_json(&self) -> Result<String, JsValue> {
        self.validate_invariants_json_inner().map_err(JsValue::from)
    }

    #[allow(clippy::needless_pass_by_value)]
    pub fn choose_hint_action_json(
        &self,
        difficulty: &str,
        rng_seed: &str,
        sims: u32,
        model_slot: Option<String>,
    ) -> Result<String, JsValue> {
        self.choose_hint_action_json_inner(difficulty, rng_seed, sims, model_slot.as_deref())
            .map_err(JsValue::from)
    }
}
