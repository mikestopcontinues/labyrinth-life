#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod wire;

use crate::wire::{
    coord_key, core_state_to_wire, parse_coord_key, wire_board_to_core, wire_cards_to_slice,
    wire_state_to_core, WireCardDef, WireDeckConfig, WireExplorerState, WireGameAction,
    WireGameEvent, WireGameState, WirePlacedCard, WirePlayerConfig, WireRulesetConfig, WireTilePos,
};
use labyrinth_ai::fast_net::FastNet;
use labyrinth_ai::heuristic::{choose_ai_action, AiDifficulty};
use labyrinth_ai::mcts::{run_mcts, AlphaZeroTier};
use labyrinth_ai::simulate::run_simulation_with_policy;
use labyrinth_deck::{
    compute_power_value_delta, compute_power_value_totals, compute_spec_hash, generate_deck,
    hash_seed, DeckCard, DeckGenerationConfig, DeckSpec, Portal,
};
use labyrinth_rules::engine::{
    apply_action, create_game, get_acting_player_index, get_legal_actions, validate_invariants,
};
use labyrinth_rules::graph::{
    get_all_board_tiles, get_card_tiles, get_path_connected_neighbors, get_stealth_shortcuts,
    is_board_connectivity_valid, step_explorer, StepOutcome,
};
use labyrinth_rules::types::{
    default_canonical_deck, CardDef, ConnectivityMode, EngineError, GameAction, GameOverReason,
    GamePhase, GameState, Power,
};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;
use wasm_bindgen::prelude::*;

thread_local! {
    static ALPHAZERO_NET: RefCell<Option<FastNet>> = const { RefCell::new(None) };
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
    let mut push = |player_id: u8,
                    kind: &str,
                    summary: String,
                    power: Option<Power>,
                    fizzled: Option<bool>,
                    points_delta: Option<i16>| {
        events.push(WireGameEvent {
            seq: next_seq,
            turn: prev_core.turn,
            player_id,
            kind: kind.to_string(),
            summary,
            power,
            fizzled,
            points_delta,
        });
        next_seq += 1;
    };

    let actor_id = get_acting_player_index(prev_core).unwrap_or(prev_core.active_player_index);
    let actor_name = &prev.players[actor_id as usize].name;

    match action {
        GameAction::SetupGoal { card_id } => {
            let role = prev
                .cards_by_id
                .get(&card_id.to_string())
                .map_or_default(|c| {
                    c.role_name.split_whitespace().collect::<Vec<_>>().join(" ")
                });
            push(
                actor_id,
                "setup-goal",
                format!("{actor_name} chose goal \"{role}\"."),
                None,
                None,
                None,
            );
        }
        GameAction::SetupPlace { coord, .. } => {
            push(
                actor_id,
                "setup-place",
                format!("{actor_name} placed starting card at ({}, {}).", coord.q, coord.r),
                None,
                None,
                None,
            );
        }
        GameAction::SetupExplorer { pos, .. } => {
            push(
                actor_id,
                "setup-explorer",
                format!("{actor_name} placed explorer on ({}).", coord_key(pos.coord)),
                None,
                None,
                None,
            );
        }
        GameAction::StepMove { .. } => {
            if let GamePhase::Move(mv) = &prev_core.phase {
                let mid = mv.target_player_id;
                let mname = &prev.players[mid as usize].name;
                let score_delta =
                    next_core.players[mid as usize].score - prev_core.players[mid as usize].score;
                if next_core.telemetry.dead_ends > prev_core.telemetry.dead_ends {
                    push(
                        mid,
                        "dead-end",
                        format!("{mname} hit a dead-end, reoriented ({score_delta} pt)."),
                        None,
                        None,
                        Some(score_delta),
                    );
                } else if next_core.telemetry.voids > prev_core.telemetry.voids {
                    push(
                        mid,
                        "void",
                        format!("{mname} entered the void and reoriented."),
                        None,
                        None,
                        None,
                    );
                } else {
                    let prev_c = prev_core.players[mid as usize].explorer.map(|e| e.pos.coord);
                    let next_c = next_core.players[mid as usize].explorer.map(|e| e.pos.coord);
                    if let (Some(pc), Some(nc)) = (prev_c, next_c)
                        && pc != nc
                    {
                        let sign = if score_delta >= 0 { "+" } else { "" };
                        push(
                            mid,
                            "enter-card",
                            format!(
                                "{mname} entered ({}): {sign}{score_delta} pts (now {}).",
                                coord_key(nc),
                                next_core.players[mid as usize].score
                            ),
                            None,
                            None,
                            Some(score_delta),
                        );
                    }
                }
            }
        }
        GameAction::PlayCard { card_id, coord, .. } => {
            push(
                actor_id,
                "play-card",
                format!("{actor_name} placed card #{card_id} at ({}, {}).", coord.q, coord.r),
                None,
                None,
                None,
            );
        }
        GameAction::ChooseTurnOrder { order } => {
            push(
                actor_id,
                "turn-order",
                format!("{actor_name} chose {order:?} this turn."),
                None,
                None,
                None,
            );
        }
        GameAction::UseAvatarAbility => {
            let ab = prev_core.players[actor_id as usize].avatar_ability;
            push(
                actor_id,
                "avatar-ability",
                format!("{actor_name} activated avatar ability {ab:?}."),
                None,
                None,
                None,
            );
        }
        GameAction::ChoosePower { .. }
        | GameAction::ChooseExhaustion { .. }
        | GameAction::ChooseVoidGoal { .. }
        | GameAction::SelectSwappedGoal { .. }
        | GameAction::DiscardHandCard { .. } => {}
        GameAction::GreedReinventGoal { card_id } => {
            push(
                actor_id,
                "power",
                format!("{actor_name} reinvented their Goal with card #{card_id}."),
                Some(Power::Greed),
                None,
                None,
            );
        }
        GameAction::RatRaceRedirect { world_edge } => {
            push(
                actor_id,
                "move",
                format!("{actor_name} redirected out of edge {world_edge} at a crowded hex."),
                None,
                None,
                None,
            );
        }
        GameAction::PauseMoveToPlay => {
            push(
                actor_id,
                "turn-order",
                format!("{actor_name} paused mid-stride to play a card."),
                None,
                None,
                None,
            );
        }
        GameAction::DeclinePower => {
            push(
                actor_id,
                "power",
                format!("{actor_name} declined to use a power."),
                None,
                None,
                None,
            );
        }
        GameAction::PowerFizzle => {
            if let GamePhase::ResolvePower { pending, .. } = &prev_core.phase {
                push(
                    actor_id,
                    "power",
                    format!("{actor_name}'s {:?} fizzled.", pending.power),
                    Some(pending.power),
                    Some(true),
                    None,
                );
            }
        }
        GameAction::PowerCuriosity { .. }
        | GameAction::PowerCharm { .. }
        | GameAction::PowerGusto
        | GameAction::PowerCommand { .. }
        | GameAction::PowerStealth { .. }
        | GameAction::PowerLogic { .. }
        | GameAction::PowerBrawn { .. }
        | GameAction::PowerDeviance { .. }
        | GameAction::PowerCreativity { .. }
        | GameAction::PowerKnowHow { .. }
        | GameAction::PowerSanctuary { .. }
        | GameAction::PowerLuck
        | GameAction::PowerPhilosophy { .. }
        | GameAction::PowerFaith { .. }
        | GameAction::PowerWit { .. }
        | GameAction::PowerGreed
        | GameAction::PowerLust { .. } => {
            if let GamePhase::ResolvePower { pending, .. } = &prev_core.phase {
                let score_delta = next_core.players[actor_id as usize].score
                    - prev_core.players[actor_id as usize].score;
                let pts = if pending.power == Power::Stealth {
                    Some(score_delta)
                } else {
                    None
                };
                push(
                    actor_id,
                    "power",
                    format!("{actor_name} used {:?}.", pending.power),
                    Some(pending.power),
                    None,
                    pts,
                );
            }
        }
    }

    if next_core.telemetry.reshuffles > prev_core.telemetry.reshuffles {
        push(
            prev_core.active_player_index,
            "reshuffle",
            "Draw pile empty — reshuffled discard pile into draw pile.".to_string(),
            None,
            None,
            None,
        );
    }
    if next_core.telemetry.armageddons > prev_core.telemetry.armageddons {
        push(
            actor_id,
            "armageddon",
            "Armageddon! Uninhabited cards and discards reshuffled into draw pile.".to_string(),
            None,
            None,
            None,
        );
    }
    if next_core.sudden_death && !prev_core.sudden_death {
        push(
            actor_id,
            "sudden-death",
            "Sudden Death invoked — no more draws!".to_string(),
            None,
            None,
            None,
        );
    }
    if matches!(next_core.phase, GamePhase::DrawExhausted { .. })
        && !matches!(prev_core.phase, GamePhase::DrawExhausted { .. })
    {
        push(
            actor_id,
            "draw-exhausted",
            "Draw pile exhausted — leader must choose Sudden Death or Armageddon.".to_string(),
            None,
            None,
            None,
        );
    }
    if let GamePhase::GameOver { winner_ids, reason } = &next_core.phase {
        match reason {
            GameOverReason::DeadlockTie => {
                push(
                    prev_core.active_player_index,
                    "deadlock-tie",
                    "Sealed-maze deadlock — game ends in a tie!".to_string(),
                    None,
                    None,
                    None,
                );
            }
            GameOverReason::DrawExhausted => {
                push(
                    prev_core.active_player_index,
                    "draw-exhausted-draw",
                    "Draw pile, discard pile, and all hands are empty — game ends in a draw."
                        .to_string(),
                    None,
                    None,
                    None,
                );
            }
            GameOverReason::TargetReached | GameOverReason::SuddenDeathEnded => {
                let names = winner_ids
                    .iter()
                    .map(|&id| prev.players[id as usize].name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                push(
                    winner_ids.first().copied().unwrap_or(actor_id),
                    "game-over",
                    format!("Game over — winner(s): {names}."),
                    None,
                    None,
                    None,
                );
            }
        }
    }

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
) -> Result<Option<labyrinth_rules::types::PlaymatSpec>, JsValue> {
    if playmat_radius < 0 {
        return Ok(None);
    }
    let rim_mode = match playmat_rim_mode {
        None | Some("" | "full18-loops") => labyrinth_rules::types::PlaymatRimMode::Full18Loops,
        Some("half9-loops") => labyrinth_rules::types::PlaymatRimMode::Half9Loops,
        Some("six-loops") => labyrinth_rules::types::PlaymatRimMode::SixLoops,
        Some(other) => {
            return Err(JsValue::from_str(&format!(
                "unknown playmatRimMode: {other}"
            )));
        }
    };
    Ok(Some(labyrinth_rules::types::PlaymatSpec {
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
pub fn wasm_load_alphazero_weights(bytes: &[u8]) -> Result<(), JsValue> {
    let net = FastNet::from_bytes(bytes).map_err(|e| JsValue::from_str(&e))?;
    ALPHAZERO_NET.with(|cell| {
        *cell.borrow_mut() = Some(net);
    });
    Ok(())
}

#[wasm_bindgen]
pub fn wasm_has_alphazero_weights() -> bool {
    ALPHAZERO_NET.with(|cell| cell.borrow().is_some())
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

    let act = if let Some(tier) = AlphaZeroTier::from_difficulty_str(difficulty) {
        let mut mcts_cfg = tier.mcts_config();
        if alphazero_sims > 0 {
            mcts_cfg.simulations = alphazero_sims as usize;
        }
        ALPHAZERO_NET.with(|cell| {
            let borrow = cell.borrow();
            if let Some(net) = borrow.as_ref() {
                run_mcts(&core, net, &mcts_cfg, &mut rng_state).chosen_action
            } else {
                // Graceful fallback to Stage-1 Hard if weights haven't finished loading yet
                choose_ai_action(&core, AiDifficulty::Hard, &mut rng_state)
            }
        })
    } else {
        let diff = match difficulty {
            "easy" => AiDifficulty::Easy,
            "hard" => AiDifficulty::Hard,
            _ => AiDifficulty::Medium,
        };
        choose_ai_action(&core, diff, &mut rng_state)
    };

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
            let d = diffs[actor].as_str();
            if let Some(tier) = AlphaZeroTier::from_difficulty_str(d) {
                let mut mcts_cfg = tier.mcts_config();
                if req.alphazero_sims.is_some() {
                    mcts_cfg.simulations = sims;
                }
                ALPHAZERO_NET.with(|cell| {
                    let borrow = cell.borrow();
                    if let Some(net) = borrow.as_ref() {
                        run_mcts(state, net, &mcts_cfg, rng).chosen_action
                    } else {
                        choose_ai_action(state, AiDifficulty::Hard, rng)
                    }
                })
            } else {
                let diff = match d {
                    "easy" => AiDifficulty::Easy,
                    "hard" => AiDifficulty::Hard,
                    _ => AiDifficulty::Medium,
                };
                choose_ai_action(state, diff, rng)
            }
        },
    )
    .map_err(|e| JsValue::from_str(&e.to_string()))?;

    serde_json::to_string(&report).map_err(|e| JsValue::from_str(&e.to_string()))
}
