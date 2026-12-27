#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod wire;

use crate::wire::{
    coord_key, core_state_to_wire, parse_coord_key, wire_board_to_core, wire_cards_to_slice,
    wire_state_to_core, WireCardDef, WireDeckConfig, WireExplorerState, WireGameAction,
    WireGameEvent, WireGameState, WirePlacedCard, WirePlayerConfig, WireRulesetConfig, WireTilePos,
};
use lablife_ai::fast_net::FastNet;
use lablife_ai::heuristic::{choose_ai_action, AiDifficulty};
use lablife_ai::mcts::{run_mcts, AlphaZeroTier};
use lablife_ai::simulate::run_simulation_with_policy;
use lablife_core::{
    compute_power_value_delta, compute_power_value_totals, compute_spec_hash, generate_deck,
    hash_seed, DeckCard, DeckGenerationConfig, DeckSpec, Portal,
};
use lablife_rules::engine::{
    apply_action, create_game, get_legal_actions, validate_invariants,
};
use lablife_rules::{GameSession, synthesize_turn_events};
use lablife_rules::graph::{
    get_all_board_tiles, get_card_tiles, get_path_connected_neighbors, get_stealth_shortcuts,
    is_board_connectivity_valid, step_explorer, StepOutcome,
};
use lablife_rules::types::{
    default_canonical_deck, CardDef, ConnectivityMode, EngineError, GameAction, GameState, Power,
};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use wasm_bindgen::prelude::*;

const DEFAULT_MODEL_SLOT: &str = "default";

thread_local! {
    static MODEL_SLOTS: RefCell<HashMap<String, FastNet>> = RefCell::new(HashMap::new());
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
        let req: CreateGameRequest =
            serde_json::from_str(request_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let player_names: Vec<String> = req.players.iter().map(|p| p.name.clone()).collect();
        let mut role_names = HashMap::new();
        let prebuilt_deck = if let Some(ref raw_deck) = req.deck {
            let mut by_id = BTreeMap::new();
            for c in raw_deck {
                role_names.insert(c.id, c.role_name.clone());
                by_id.insert(c.id.to_string(), c.clone());
            }
            Some(wire_cards_to_slice(&by_id).map_err(|e| JsValue::from_str(&e))?)
        } else {
            None
        };
        let inner = GameSession::new(
            req.seed,
            player_names,
            req.target_points,
            req.ruleset.to_core(),
            prebuilt_deck,
            role_names,
        )
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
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
        let act = choose_action_for_state(
            self.inner.state(),
            difficulty,
            &mut rng_state,
            alphazero_sims,
            slot,
        );
        serde_json::to_string(&WireGameAction::from_core(act))
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

fn choose_action_for_state(
    state: &GameState,
    difficulty: &str,
    rng_state: &mut u32,
    alphazero_sims: u32,
    slot: &str,
) -> GameAction {
    if let Some(tier) = AlphaZeroTier::from_difficulty_str(difficulty) {
        let mut mcts_cfg = tier.mcts_config();
        if alphazero_sims > 0 {
            mcts_cfg.simulations = alphazero_sims as usize;
        }
        MODEL_SLOTS.with(|cell| {
            let borrow = cell.borrow();
            if let Some(net) = borrow.get(slot) {
                run_mcts(state, net, &mcts_cfg, rng_state).chosen_action
            } else {
                choose_ai_action(state, AiDifficulty::Hard, rng_state)
            }
        })
    } else {
        let diff = match difficulty {
            "easy" => AiDifficulty::Easy,
            "hard" => AiDifficulty::Hard,
            _ => AiDifficulty::Medium,
        };
        choose_ai_action(state, diff, rng_state)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateGameRequest {
    seed: String,
    players: Vec<WirePlayerConfig>,
    target_points: i16,
    ruleset: WireRulesetConfig,
    deck: Option<Vec<WireCardDef>>,
    deck_config: Option<WireDeckConfig>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WireEngineError {
    code: &'static str,
    message: String,
}

#[derive(Serialize)]
#[serde(untagged)]
enum WireResult<T> {
    Ok { ok: bool, value: T },
    Err { ok: bool, error: WireEngineError },
}

fn map_engine_error(e: EngineError) -> WireEngineError {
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
    events.extend(delta.into_iter().map(|ev| WireGameEvent {
        seq: ev.seq,
        turn: ev.turn,
        player_id: ev.player_id,
        kind: ev.kind,
        summary: ev.summary,
        power: ev.power,
        fizzled: ev.fizzled,
        points_delta: ev.points_delta,
    }));
    events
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
    let deck = generate_deck(&spec).map_err(|e| JsValue::from_str(&e))?;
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

#[wasm_bindgen]
pub fn wasm_compute_power_value_delta(cards_json: &str, config_json: &str) -> Result<f64, JsValue> {
    let wire_cards: Vec<WireCardDef> =
        serde_json::from_str(cards_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let cfg = if config_json.is_empty() {
        DeckGenerationConfig::default()
    } else {
        let cfg_wire: WireDeckConfig =
            serde_json::from_str(config_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        DeckGenerationConfig::from(&cfg_wire)
    };
    let deck_cards = wire_cards_to_deck_cards(wire_cards);
    Ok(compute_power_value_delta(&deck_cards, &cfg))
}

#[wasm_bindgen]
pub fn wasm_compute_power_value_totals(cards_json: &str, config_json: &str) -> Result<String, JsValue> {
    let wire_cards: Vec<WireCardDef> =
        serde_json::from_str(cards_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let cfg = if config_json.is_empty() {
        DeckGenerationConfig::default()
    } else {
        let cfg_wire: WireDeckConfig =
            serde_json::from_str(config_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        DeckGenerationConfig::from(&cfg_wire)
    };
    let deck_cards = wire_cards_to_deck_cards(wire_cards);
    let totals = compute_power_value_totals(&deck_cards, &cfg);
    serde_json::to_string(&totals).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn wasm_create_game(options_json: &str) -> Result<String, JsValue> {
    let req: CreateGameRequest =
        serde_json::from_str(options_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    if !(2..=6).contains(&req.players.len()) {
        return Err(JsValue::from_str(&format!(
            "Player count must be between 2 and 6 (received {})",
            req.players.len()
        )));
    }

    let (cards_arr, cards_by_id) = if let Some(deck_vec) = req.deck {
        let mut by_id = BTreeMap::new();
        for c in deck_vec {
            by_id.insert(c.id.to_string(), c);
        }
        let arr = wire_cards_to_slice(&by_id).map_err(|e| JsValue::from_str(&e))?;
        (arr, by_id)
    } else {
        let cfg = req
            .deck_config
            .as_ref()
            .map_or_default(DeckGenerationConfig::from);
        let (arr, _) =
            default_canonical_deck(&req.seed, cfg).map_err(|e| JsValue::from_str(&e))?;
        let mut by_id = BTreeMap::new();
        for c in arr.iter() {
            by_id.insert(c.id.to_string(), WireCardDef::from(c));
        }
        (arr, by_id)
    };

    let core_rs = req.ruleset.to_core();
    let core = create_game(
        &req.seed,
        req.players.len(),
        req.target_points,
        core_rs,
        Some(cards_arr),
    )
    .map_err(|e| JsValue::from_str(&e.to_string()))?;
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
        req.seed,
        req.ruleset,
        &player_meta,
        cards_by_id,
        vec![init_event],
    );
    serde_json::to_string(&wire_state).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn wasm_get_legal_actions(state_json: &str, limit: u32) -> Result<String, JsValue> {
    let ws: WireGameState =
        serde_json::from_str(state_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let core = wire_state_to_core(&ws).map_err(|e| JsValue::from_str(&e))?;
    let lim = if limit == 0 { usize::MAX } else { limit as usize };
    let acts: Vec<WireGameAction> = get_legal_actions(&core, lim)
        .into_iter()
        .map(WireGameAction::from_core)
        .collect();
    serde_json::to_string(&acts).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn wasm_apply_action(state_json: &str, action_json: &str) -> Result<String, JsValue> {
    let ws: WireGameState =
        serde_json::from_str(state_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let wa: WireGameAction = match serde_json::from_str(action_json) {
        Ok(a) => a,
        Err(e) => {
            return serde_json::to_string(&WireResult::<()>::Err {
                ok: false,
                error: WireEngineError {
                    code: "INVALID_ACTION",
                    message: e.to_string(),
                },
            })
            .map_err(|err| JsValue::from_str(&err.to_string()));
        }
    };
    let core = wire_state_to_core(&ws).map_err(|e| JsValue::from_str(&e))?;
    let core_action = match wa.to_core() {
        Ok(a) => a,
        Err(e) => {
            return serde_json::to_string(&WireResult::<()>::Err {
                ok: false,
                error: WireEngineError {
                    code: "INVALID_ACTION",
                    message: e,
                },
            })
            .map_err(|err| JsValue::from_str(&err.to_string()));
        }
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

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
enum WireStepOutcome {
    #[serde(rename_all = "camelCase")]
    Move {
        next: WireExplorerState,
        entered_card_key: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Choice {
        options: Vec<WireStepOption>,
    },
    DeadEnd,
    Void,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WireStepOption {
    branch: Portal,
    next: WireExplorerState,
    entered_card_key: Option<String>,
}

fn parse_playmat_spec(
    playmat_radius: i32,
    playmat_rim_mode: Option<&str>,
) -> Result<Option<lablife_rules::types::PlaymatSpec>, JsValue> {
    if playmat_radius < 0 {
        return Ok(None);
    }
    let rim_mode = match playmat_rim_mode {
        None | Some("" | "full18-loops") => lablife_rules::types::PlaymatRimMode::Full18Loops,
        Some("half9-loops") => lablife_rules::types::PlaymatRimMode::Half9Loops,
        Some("six-loops") => lablife_rules::types::PlaymatRimMode::SixLoops,
        Some(other) => {
            return Err(JsValue::from_str(&format!(
                "unknown playmatRimMode: {other}"
            )));
        }
    };
    Ok(Some(lablife_rules::types::PlaymatSpec {
        radius: playmat_radius as i16,
        rim_mode,
    }))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
pub fn wasm_step_explorer(
    board_json: &str,
    cards_json: &str,
    explorer_json: &str,
    playmat_radius: i32,
    playmat_rim_mode: Option<String>,
) -> Result<String, JsValue> {
    let wb: BTreeMap<String, WirePlacedCard> =
        serde_json::from_str(board_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let wc: BTreeMap<String, WireCardDef> =
        serde_json::from_str(cards_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let we: WireExplorerState =
        serde_json::from_str(explorer_json).map_err(|e| JsValue::from_str(&e.to_string()))?;

    let board = wire_board_to_core(&wb).map_err(|e| JsValue::from_str(&e))?;
    let cards = wire_cards_to_slice(&wc).map_err(|e| JsValue::from_str(&e))?;
    let ex = we.to_core().map_err(|e| JsValue::from_str(&e))?;
    let pm = parse_playmat_spec(playmat_radius, playmat_rim_mode.as_deref())?;

    let out = match step_explorer(&board, &cards, ex, pm) {
        StepOutcome::Move {
            next,
            entered_coord,
        } => WireStepOutcome::Move {
            next: WireExplorerState::from_core(next),
            entered_card_key: entered_coord.map(coord_key),
        },
        StepOutcome::Choice { options } => WireStepOutcome::Choice {
            options: options
                .into_iter()
                .map(|o| WireStepOption {
                    branch: o.branch,
                    next: WireExplorerState::from_core(o.next),
                    entered_card_key: o.entered_coord.map(coord_key),
                })
                .collect(),
        },
        StepOutcome::DeadEnd => WireStepOutcome::DeadEnd,
        StepOutcome::Void => WireStepOutcome::Void,
    };
    serde_json::to_string(&out).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WireStealthDest {
    dest: WireTilePos,
    entered_card_keys: Vec<String>,
}

#[wasm_bindgen]
pub fn wasm_get_stealth_shortcuts(
    board_json: &str,
    cards_json: &str,
    pos_json: &str,
    allow_revisit_card: bool,
) -> Result<String, JsValue> {
    let wb: BTreeMap<String, WirePlacedCard> =
        serde_json::from_str(board_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let wc: BTreeMap<String, WireCardDef> =
        serde_json::from_str(cards_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let wp: WireTilePos =
        serde_json::from_str(pos_json).map_err(|e| JsValue::from_str(&e.to_string()))?;

    let board = wire_board_to_core(&wb).map_err(|e| JsValue::from_str(&e))?;
    let cards = wire_cards_to_slice(&wc).map_err(|e| JsValue::from_str(&e))?;
    let pos = wp.to_core().map_err(|e| JsValue::from_str(&e))?;

    let res: Vec<WireStealthDest> = get_stealth_shortcuts(&board, &cards, pos, allow_revisit_card)
        .into_iter()
        .map(|s| WireStealthDest {
            dest: WireTilePos::from_core(s.dest),
            entered_card_keys: s.entered_coords.into_iter().map(coord_key).collect(),
        })
        .collect();
    serde_json::to_string(&res).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn wasm_get_all_board_tiles(board_json: &str, cards_json: &str) -> Result<String, JsValue> {
    let wb: BTreeMap<String, WirePlacedCard> =
        serde_json::from_str(board_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let wc: BTreeMap<String, WireCardDef> =
        serde_json::from_str(cards_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let board = wire_board_to_core(&wb).map_err(|e| JsValue::from_str(&e))?;
    let cards = wire_cards_to_slice(&wc).map_err(|e| JsValue::from_str(&e))?;
    let tiles: Vec<WireTilePos> = get_all_board_tiles(&board, &cards)
        .into_iter()
        .map(WireTilePos::from_core)
        .collect();
    serde_json::to_string(&tiles).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn wasm_get_card_tiles(placed_json: &str, cards_json: &str) -> Result<String, JsValue> {
    let wp: WirePlacedCard =
        serde_json::from_str(placed_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let wc: BTreeMap<String, WireCardDef> =
        serde_json::from_str(cards_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let cards = wire_cards_to_slice(&wc).map_err(|e| JsValue::from_str(&e))?;
    let tiles: Vec<WireTilePos> = get_card_tiles(&wp.to_core(), &cards)
        .into_iter()
        .map(WireTilePos::from_core)
        .collect();
    serde_json::to_string(&tiles).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
pub fn wasm_get_path_connected_neighbors(
    board_json: &str,
    cards_json: &str,
    key: &str,
    playmat_radius: i32,
    playmat_rim_mode: Option<String>,
) -> Result<String, JsValue> {
    let wb: BTreeMap<String, WirePlacedCard> =
        serde_json::from_str(board_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let wc: BTreeMap<String, WireCardDef> =
        serde_json::from_str(cards_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let board = wire_board_to_core(&wb).map_err(|e| JsValue::from_str(&e))?;
    let cards = wire_cards_to_slice(&wc).map_err(|e| JsValue::from_str(&e))?;
    let coord = parse_coord_key(key).map_err(|e| JsValue::from_str(&e))?;
    let pm = parse_playmat_spec(playmat_radius, playmat_rim_mode.as_deref())?;
    let out: Vec<String> = get_path_connected_neighbors(&board, &cards, coord, pm)
        .into_iter()
        .map(coord_key)
        .collect();
    serde_json::to_string(&out).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
pub fn wasm_is_board_connectivity_valid(
    board_json: &str,
    cards_json: &str,
    touched_json: &str,
    mode_json: &str,
    playmat_radius: i32,
    playmat_rim_mode: Option<String>,
) -> Result<bool, JsValue> {
    let wb: BTreeMap<String, WirePlacedCard> =
        serde_json::from_str(board_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let wc: BTreeMap<String, WireCardDef> =
        serde_json::from_str(cards_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let touched_keys: Vec<String> =
        serde_json::from_str(touched_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let mode: ConnectivityMode =
        serde_json::from_str(mode_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let board = wire_board_to_core(&wb).map_err(|e| JsValue::from_str(&e))?;
    let cards = wire_cards_to_slice(&wc).map_err(|e| JsValue::from_str(&e))?;
    let mut touched = Vec::with_capacity(touched_keys.len());
    for k in touched_keys {
        touched.push(parse_coord_key(&k).map_err(|e| JsValue::from_str(&e))?);
    }
    let pm = parse_playmat_spec(playmat_radius, playmat_rim_mode.as_deref())?;
    Ok(is_board_connectivity_valid(&board, &cards, &touched, mode, pm))
}

#[wasm_bindgen]
pub fn wasm_load_model_slot(slot: &str, bytes: &[u8]) -> Result<(), JsValue> {
    let net = FastNet::from_bytes(bytes).map_err(|e| JsValue::from_str(&e))?;
    MODEL_SLOTS.with(|cell| {
        cell.borrow_mut().insert(slot.to_string(), net);
    });
    Ok(())
}

#[wasm_bindgen]
pub fn wasm_has_model_slot(slot: &str) -> bool {
    MODEL_SLOTS.with(|cell| cell.borrow().contains_key(slot))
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
    let act = choose_action_for_state(&core, difficulty, &mut rng_state, alphazero_sims, DEFAULT_MODEL_SLOT);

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

#[wasm_bindgen]
pub fn wasm_run_simulation(options_json: &str) -> Result<String, JsValue> {
    let req: SimulationRequest =
        serde_json::from_str(options_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let core_rs = req.ruleset.to_core();
    let decks_vec: Option<Vec<Arc<[CardDef]>>> = if let Some(raw_decks) = req.prebuilt_decks {
        let mut out = Vec::with_capacity(raw_decks.len());
        for d in raw_decks {
            let mut by_id = BTreeMap::new();
            for c in d {
                by_id.insert(c.id.to_string(), c);
            }
            out.push(wire_cards_to_slice(&by_id).map_err(|e| JsValue::from_str(&e))?);
        }
        Some(out)
    } else {
        None
    };

    let sims = req.alphazero_sims.unwrap_or(48) as usize;
    let diffs = req.difficulties;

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
            let d = diffs[lablife_rules::engine::team_id(state, actor as u8) as usize % diffs.len()].as_str();
            let override_sims = req.alphazero_sims.map_or(0, |_| sims as u32);
            choose_action_for_state(state, d, rng, override_sims, DEFAULT_MODEL_SLOT)
        },
    )
    .map_err(|e| JsValue::from_str(&e.to_string()))?;

    serde_json::to_string(&report).map_err(|e| JsValue::from_str(&e.to_string()))
}
