mod graph;

use crate::wire::{
    WireCardDef, WireGameAction, WireGameEvent, WireGameState, WirePlayerConfig, WireRulesetConfig,
    core_state_to_wire, empty_cards_map, serialize_wire_state_with_cached_events,
    wire_deck_to_map_and_slice,
};
use crate::{
    CreateGameRequest, DEFAULT_MODEL_SLOT, WireResult, choose_ai_action_checked,
    invalid_action_err_json, map_engine_error,
};
use lablife_core::{
    DeckGenerationConfig, MAX_REPLAY_BYTES, ReplayValidationError, Seed, hash_seed,
};
use lablife_rules::engine::{apply_action, get_legal_actions, validate_invariants};
use lablife_rules::types::{CardDef, GameAction, GameState, default_canonical_deck};
use lablife_rules::{GameSession, synthesize_turn_events};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use wasm_bindgen::prelude::*;

type PlayerMeta = (String, String, String);
type DeckCardsAndRoles = (
    Arc<[CardDef]>,
    BTreeMap<String, WireCardDef>,
    HashMap<u16, String>,
);

fn make_init_event(player_count: usize, target_points: i16, ruleset_id: &str) -> WireGameEvent {
    WireGameEvent {
        seq: 1,
        turn: 0,
        player_id: 0,
        kind: "game-start".to_string(),
        summary: format!(
            "Started {player_count}-player game (target {target_points} pts, ruleset: {ruleset_id})."
        ),
        power: None,
        fizzled: None,
        points_delta: None,
    }
}

fn cards_and_roles_from_wire(raw_deck: Vec<WireCardDef>) -> Result<DeckCardsAndRoles, String> {
    let (arr, by_id) = wire_deck_to_map_and_slice(raw_deck)?;
    let role_names: HashMap<u16, String> = by_id
        .values()
        .map(|c| (c.id, c.role_name.clone()))
        .collect();
    Ok((arr, by_id, role_names))
}

fn cards_and_roles_from_canonical(
    seed: &str,
    cfg: DeckGenerationConfig,
) -> Result<DeckCardsAndRoles, String> {
    let (arr, _) = default_canonical_deck(seed, cfg)?;
    let mut by_id = BTreeMap::new();
    let mut role_names = HashMap::with_capacity(arr.len());
    for c in arr.iter() {
        let wc = WireCardDef::from(c);
        role_names.insert(wc.id, wc.role_name.clone());
        by_id.insert(wc.id.to_string(), wc);
    }
    Ok((arr, by_id, role_names))
}

fn append_wire_event_to_json(buf: &mut String, ev: &WireGameEvent) -> Result<(), String> {
    if !buf.is_empty() {
        buf.push(',');
    }
    let encoded = serde_json::to_string(ev).map_err(|e| e.to_string())?;
    buf.push_str(&encoded);
    Ok(())
}

fn build_wire_events_cache(
    init_event: &WireGameEvent,
    core_events: &[WireGameEvent],
) -> Result<(Vec<WireGameEvent>, String), String> {
    let mut wire_events = Vec::with_capacity(core_events.len() + 1);
    let mut wire_events_json = String::with_capacity((core_events.len() + 1) * 120);
    wire_events.push(init_event.clone());
    append_wire_event_to_json(&mut wire_events_json, init_event)?;
    for ev in core_events {
        let mut shifted = ev.clone();
        shifted.seq += 1;
        append_wire_event_to_json(&mut wire_events_json, &shifted)?;
        wire_events.push(shifted);
    }
    Ok((wire_events, wire_events_json))
}

/// Pure-Rust builder backing `WasmGameSession::new` (shared with native host tests).
pub fn create_session_from_request_json(request_json: &str) -> Result<GameSession, String> {
    Ok(WasmGameSession::from_request_json_inner(request_json)?.inner)
}

/// Stateful WASM handle over `lablife_rules::GameSession` eliminating per-click full-state JSON
/// marshaling and exposing 1-click schema-versioned `GameReplay` export/import, non-mutating
/// previews, deterministic rewind, and zero-card-copy graph queries.
#[wasm_bindgen]
pub struct WasmGameSession {
    pub(super) inner: GameSession,
    seed: String,
    wire_ruleset: WireRulesetConfig,
    player_meta: Vec<PlayerMeta>,
    cards_by_id: BTreeMap<String, WireCardDef>,
    prebuilt_deck: Arc<[CardDef]>,
    role_names: HashMap<u16, String>,
    init_event: WireGameEvent,
    wire_events: Vec<WireGameEvent>,
    wire_events_json: String,
}

impl WasmGameSession {
    /// Pure-Rust constructor testable on native host targets without `JsValue`.
    pub fn from_request_json_inner(request_json: &str) -> Result<Self, String> {
        let req: CreateGameRequest =
            serde_json::from_str(request_json).map_err(|e| e.to_string())?;
        let seed = Seed::new(req.seed).map_err(str::to_owned)?;
        if !(2..=6).contains(&req.players.len()) {
            return Err(format!(
                "Player count must be between 2 and 6 (received {})",
                req.players.len()
            ));
        }
        let player_meta: Vec<PlayerMeta> = req
            .players
            .iter()
            .map(|p| (p.name.clone(), p.control.clone(), p.color.clone()))
            .collect();
        let player_names: Vec<String> = req.players.iter().map(|p| p.name.clone()).collect();
        let (prebuilt_deck, cards_by_id, role_names) = if let Some(raw_deck) = req.deck {
            cards_and_roles_from_wire(raw_deck)?
        } else {
            let cfg = req
                .deck_config
                .as_ref()
                .map_or_default(DeckGenerationConfig::from);
            cards_and_roles_from_canonical(seed.as_str(), cfg)?
        };
        let init_event = make_init_event(req.players.len(), req.target_points, &req.ruleset.id);
        let inner = GameSession::new(
            seed.as_str(),
            player_names,
            req.target_points,
            req.ruleset.to_core(),
            Some(Arc::clone(&prebuilt_deck)),
            role_names.clone(),
        )
        .map_err(|e| e.to_string())?;
        let (wire_events, wire_events_json) =
            build_wire_events_cache(&init_event, inner.events())?;
        Ok(Self {
            inner,
            seed: seed.into_inner(),
            wire_ruleset: req.ruleset,
            player_meta,
            cards_by_id,
            prebuilt_deck,
            role_names,
            init_event,
            wire_events,
            wire_events_json,
        })
    }

    /// Pure-Rust replay constructor testable on native host targets without `JsValue`.
    pub fn from_replay_with_options_inner(
        replay_json: &str,
        players_json: Option<&str>,
        deck_json: Option<&str>,
    ) -> Result<Self, String> {
        if replay_json.len() > MAX_REPLAY_BYTES {
            return Err(ReplayValidationError::PayloadTooLarge {
                max_bytes: MAX_REPLAY_BYTES,
                actual_bytes: replay_json.len(),
            }
            .to_string());
        }
        let replay: lablife_core::GameReplay<GameAction> =
            serde_json::from_str(replay_json).map_err(|e| e.to_string())?;
        replay.validate().map_err(|e| e.to_string())?;

        let player_meta: Vec<PlayerMeta> = if let Some(raw_players) = players_json {
            let wire_players: Vec<WirePlayerConfig> =
                serde_json::from_str(raw_players).map_err(|e| e.to_string())?;
            if wire_players.len() != usize::from(replay.player_count) {
                return Err(format!(
                    "Player metadata count ({}) does not match replay playerCount ({})",
                    wire_players.len(),
                    replay.player_count
                ));
            }
            wire_players
                .into_iter()
                .map(|p| (p.name, p.control, p.color))
                .collect()
        } else {
            (0..replay.player_count)
                .map(|i| {
                    (
                        format!("Player {}", i + 1),
                        "human".to_owned(),
                        "#888888".to_owned(),
                    )
                })
                .collect()
        };

        let (prebuilt_deck, cards_by_id, role_names) = if let Some(raw_deck) = deck_json {
            let wire_cards: Vec<WireCardDef> =
                serde_json::from_str(raw_deck).map_err(|e| e.to_string())?;
            cards_and_roles_from_wire(wire_cards)?
        } else {
            cards_and_roles_from_canonical(replay.seed.as_str(), DeckGenerationConfig::default())?
        };

        let core_ruleset = replay.ruleset.to_config();
        let target_map = BTreeMap::from([(replay.player_count.to_string(), replay.target_points)]);
        let wire_ruleset =
            WireRulesetConfig::from_core(&core_ruleset, "replay", "Replay", "", target_map);
        let init_event = make_init_event(
            usize::from(replay.player_count),
            replay.target_points,
            &wire_ruleset.id,
        );

        let logical_names: Vec<String> = player_meta.iter().map(|(n, _, _)| n.clone()).collect();
        let mut inner = GameSession::new(
            replay.seed.clone(),
            logical_names,
            replay.target_points,
            core_ruleset,
            Some(Arc::clone(&prebuilt_deck)),
            role_names.clone(),
        )
        .map_err(|e| e.to_string())?;
        for &action in &replay.actions {
            inner.apply(action).map_err(|e| e.to_string())?;
        }

        let (wire_events, wire_events_json) =
            build_wire_events_cache(&init_event, inner.events())?;
        Ok(Self {
            inner,
            seed: replay.seed.into_inner(),
            wire_ruleset,
            player_meta,
            cards_by_id,
            prebuilt_deck,
            role_names,
            init_event,
            wire_events,
            wire_events_json,
        })
    }

    fn push_core_events(&mut self, delta: &[WireGameEvent]) -> Result<(), String> {
        for ev in delta {
            let mut shifted = ev.clone();
            shifted.seq += 1;
            append_wire_event_to_json(&mut self.wire_events_json, &shifted)?;
            self.wire_events.push(shifted);
        }
        Ok(())
    }

    fn sync_wire_events(&mut self) -> Result<(), String> {
        let (wire_events, wire_events_json) =
            build_wire_events_cache(&self.init_event, self.inner.events())?;
        self.wire_events = wire_events;
        self.wire_events_json = wire_events_json;
        Ok(())
    }

    /// Borrowed view of the incrementally maintained `wire_events` log (starts with `init_event`
    /// followed by shifted `GameSession` events).
    pub fn cached_wire_events(&self) -> &[WireGameEvent] {
        &self.wire_events
    }

    /// Reference full-clone builder matching the canonical `WireGameState` representation
    /// (retained for exact parity verification in tests).
    pub fn build_wire_state_reference(&self, include_cards: bool) -> WireGameState {
        let mut events = Vec::with_capacity(self.inner.events().len() + 1);
        events.push(self.init_event.clone());
        for ev in self.inner.events() {
            let mut shifted = ev.clone();
            shifted.seq += 1;
            events.push(shifted);
        }
        let cards_by_id = if include_cards {
            self.cards_by_id.clone()
        } else {
            BTreeMap::new()
        };
        core_state_to_wire(
            self.inner.state(),
            self.seed.clone(),
            self.wire_ruleset.clone(),
            &self.player_meta,
            cards_by_id,
            events,
        )
    }

    fn serialize_state_for(
        &self,
        state: &GameState,
        extra_events: &[WireGameEvent],
        include_cards: bool,
        wrap_ok: bool,
    ) -> Result<String, String> {
        let cards = if include_cards {
            &self.cards_by_id
        } else {
            empty_cards_map()
        };
        serialize_wire_state_with_cached_events(
            state,
            &self.seed,
            &self.wire_ruleset,
            &self.player_meta,
            cards,
            &self.wire_events,
            &self.wire_events_json,
            extra_events,
            wrap_ok,
        )
    }

    pub fn state_json_inner(&self, include_cards: bool) -> Result<String, String> {
        self.serialize_state_for(self.inner.state(), &[], include_cards, false)
    }

    pub fn apply_action_and_state_inner(
        &mut self,
        action_json: &str,
        include_cards: bool,
    ) -> Result<String, String> {
        let wire_act: WireGameAction = match serde_json::from_str(action_json) {
            Ok(a) => a,
            Err(e) => return invalid_action_err_json(e.to_string()),
        };
        let core_act = match wire_act.to_core() {
            Ok(a) => a,
            Err(e) => return invalid_action_err_json(e),
        };
        match self.inner.apply(core_act) {
            Ok(delta) => {
                self.push_core_events(&delta.events)?;
                self.serialize_state_for(self.inner.state(), &[], include_cards, true)
            }
            Err(e) => serde_json::to_string(&WireResult::<()>::Err {
                ok: false,
                error: map_engine_error(e),
            })
            .map_err(|err| err.to_string()),
        }
    }

    pub fn preview_action_inner(
        &self,
        action_json: &str,
        include_cards: bool,
    ) -> Result<String, String> {
        let wire_act: WireGameAction = match serde_json::from_str(action_json) {
            Ok(a) => a,
            Err(e) => return invalid_action_err_json(e.to_string()),
        };
        let core_act = match wire_act.to_core() {
            Ok(a) => a,
            Err(e) => return invalid_action_err_json(e),
        };
        match apply_action(self.inner.state(), core_act) {
            Ok(next_core) => {
                let mut next_seq = self.wire_events.last().map_or(1, |e| e.seq + 1);
                let delta = synthesize_turn_events(
                    self.inner.state(),
                    &next_core,
                    core_act,
                    self.inner.player_names(),
                    &self.role_names,
                    &mut next_seq,
                );
                self.serialize_state_for(&next_core, &delta, include_cards, true)
            }
            Err(e) => serde_json::to_string(&WireResult::<()>::Err {
                ok: false,
                error: map_engine_error(e),
            })
            .map_err(|err| err.to_string()),
        }
    }

    pub fn preview_legal_actions_inner(
        &self,
        action_json: &str,
        max_actions: usize,
    ) -> Result<String, String> {
        let wire_act: WireGameAction =
            serde_json::from_str(action_json).map_err(|e| e.to_string())?;
        let core_act = wire_act.to_core()?;
        let next_core = apply_action(self.inner.state(), core_act).map_err(|e| e.to_string())?;
        let limit = if max_actions == 0 {
            usize::MAX
        } else {
            max_actions
        };
        let acts: Vec<WireGameAction> = get_legal_actions(&next_core, limit)
            .into_iter()
            .map(WireGameAction::from_core)
            .collect();
        serde_json::to_string(&acts).map_err(|e| e.to_string())
    }

    pub fn rewind_to_inner(
        &mut self,
        action_count: usize,
        include_cards: bool,
    ) -> Result<String, String> {
        let current_count = self.inner.action_log().len();
        if action_count > current_count {
            return Err(format!(
                "Cannot rewind to action_count {action_count}: session has only {current_count} recorded actions."
            ));
        }
        if action_count < current_count {
            let logical_names: Vec<String> =
                self.player_meta.iter().map(|(n, _, _)| n.clone()).collect();
            let mut rebuilt = GameSession::new(
                self.seed.clone(),
                logical_names,
                self.inner.state().target_points,
                self.wire_ruleset.to_core(),
                Some(Arc::clone(&self.prebuilt_deck)),
                self.role_names.clone(),
            )
            .map_err(|e| e.to_string())?;
            for &act in &self.inner.action_log()[..action_count] {
                rebuilt.apply(act).map_err(|e| e.to_string())?;
            }
            self.inner = rebuilt;
            self.sync_wire_events()?;
        }
        self.state_json_inner(include_cards)
    }

    pub fn apply_action_inner(&mut self, action_json: &str) -> Result<String, String> {
        let wire_act: WireGameAction =
            serde_json::from_str(action_json).map_err(|e| e.to_string())?;
        let core_act = wire_act.to_core()?;
        let delta = self.inner.apply(core_act).map_err(|e| e.to_string())?;
        self.push_core_events(&delta.events)?;
        serde_json::to_string(&delta).map_err(|e| e.to_string())
    }

    pub fn to_replay_json_inner(&self) -> Result<String, String> {
        let replay = self.inner.to_replay().map_err(|e| e.to_string())?;
        serde_json::to_string(&replay).map_err(|e| e.to_string())
    }

    pub fn legal_actions_json_inner(&self, max_actions: usize) -> Result<String, String> {
        let limit = if max_actions == 0 {
            usize::MAX
        } else {
            max_actions
        };
        let acts: Vec<WireGameAction> = self
            .inner
            .legal_actions(limit)
            .into_iter()
            .map(WireGameAction::from_core)
            .collect();
        serde_json::to_string(&acts).map_err(|e| e.to_string())
    }
}

#[wasm_bindgen]
impl WasmGameSession {
    #[wasm_bindgen(constructor)]
    pub fn new(request_json: &str) -> Result<Self, JsValue> {
        Self::from_request_json_inner(request_json).map_err(|e| JsValue::from_str(&e))
    }

    pub fn from_replay_json(replay_json: &str) -> Result<Self, JsValue> {
        Self::from_replay_with_options_inner(replay_json, None, None)
            .map_err(|e| JsValue::from_str(&e))
    }

    #[allow(clippy::needless_pass_by_value)]
    pub fn from_replay_with_options_json(
        replay_json: &str,
        players_json: Option<String>,
        deck_json: Option<String>,
    ) -> Result<Self, JsValue> {
        Self::from_replay_with_options_inner(
            replay_json,
            players_json.as_deref(),
            deck_json.as_deref(),
        )
        .map_err(|e| JsValue::from_str(&e))
    }

    pub fn state_json(&self, include_cards: bool) -> Result<String, JsValue> {
        self.state_json_inner(include_cards)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn apply_action_json(&mut self, action_json: &str) -> Result<String, JsValue> {
        self.apply_action_inner(action_json)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn apply_action_and_state_json(
        &mut self,
        action_json: &str,
        include_cards: bool,
    ) -> Result<String, JsValue> {
        self.apply_action_and_state_inner(action_json, include_cards)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn preview_action_json(
        &self,
        action_json: &str,
        include_cards: bool,
    ) -> Result<String, JsValue> {
        self.preview_action_inner(action_json, include_cards)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn preview_legal_actions_json(
        &self,
        action_json: &str,
        max_actions: usize,
    ) -> Result<String, JsValue> {
        self.preview_legal_actions_inner(action_json, max_actions)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn rewind_to(
        &mut self,
        action_count: usize,
        include_cards: bool,
    ) -> Result<String, JsValue> {
        self.rewind_to_inner(action_count, include_cards)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn action_count(&self) -> usize {
        self.inner.action_log().len()
    }

    pub fn legal_actions_json(&self, max_actions: usize) -> Result<String, JsValue> {
        self.legal_actions_json_inner(max_actions)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn events_json(&self) -> Result<String, JsValue> {
        serde_json::to_string(self.inner.events()).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn to_replay_json(&self) -> Result<String, JsValue> {
        self.to_replay_json_inner()
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn is_game_over(&self) -> bool {
        self.inner.is_game_over()
    }

    pub fn validate_invariants_json(&self) -> Result<String, JsValue> {
        let violations = validate_invariants(self.inner.state());
        serde_json::to_string(&violations).map_err(|e| JsValue::from_str(&e.to_string()))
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
