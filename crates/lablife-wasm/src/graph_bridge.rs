use crate::wire::{
    WireCardDef, WireExplorerState, WirePlacedCard, WireTilePos, coord_key, parse_coord_key,
    validate_board_cards, validate_card_id, wire_board_to_core, wire_cards_to_slice,
};
use lablife_core::Portal;
use lablife_rules::graph::{
    StealthDestination, StepOutcome, get_all_board_tiles, get_card_tiles,
    get_path_connected_neighbors, get_stealth_shortcuts, is_board_connectivity_valid,
    step_explorer,
};
use lablife_rules::types::{CardDef, ConnectivityMode, PlaymatRimMode, PlaymatSpec};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use wasm_bindgen::prelude::*;

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(crate) enum WireStepOutcome {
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
pub(crate) struct WireStepOption {
    branch: Portal,
    next: WireExplorerState,
    entered_card_key: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WireStealthDest {
    dest: WireTilePos,
    entered_card_keys: Vec<String>,
}

pub(crate) fn step_outcome_to_wire(outcome: &StepOutcome) -> WireStepOutcome {
    match outcome {
        StepOutcome::Move {
            next,
            entered_coord,
        } => WireStepOutcome::Move {
            next: WireExplorerState::from_core(*next),
            entered_card_key: entered_coord.map(coord_key),
        },
        StepOutcome::Choice { options } => WireStepOutcome::Choice {
            options: options
                .iter()
                .map(|o| WireStepOption {
                    branch: o.branch,
                    next: WireExplorerState::from_core(o.next),
                    entered_card_key: o.entered_coord.map(coord_key),
                })
                .collect(),
        },
        StepOutcome::DeadEnd => WireStepOutcome::DeadEnd,
        StepOutcome::Void => WireStepOutcome::Void,
    }
}

pub(crate) fn stealth_dests_to_wire(dests: Vec<StealthDestination>) -> Vec<WireStealthDest> {
    dests
        .into_iter()
        .map(|s| WireStealthDest {
            dest: WireTilePos::from_core(s.dest),
            entered_card_keys: s.entered_coords.into_iter().map(coord_key).collect(),
        })
        .collect()
}

fn parse_validated_board_and_cards(
    board_json: &str,
    cards_json: &str,
) -> Result<(lablife_rules::BoardMap, Arc<[CardDef]>), JsValue> {
    let wb: BTreeMap<String, WirePlacedCard> =
        serde_json::from_str(board_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let wc: BTreeMap<String, WireCardDef> =
        serde_json::from_str(cards_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let board = wire_board_to_core(&wb).map_err(|e| JsValue::from_str(&e))?;
    let cards = wire_cards_to_slice(&wc).map_err(|e| JsValue::from_str(&e))?;
    validate_board_cards(&board, cards.len()).map_err(|e| JsValue::from_str(&e))?;
    Ok((board, cards))
}

pub fn parse_playmat_spec_inner(
    playmat_radius: i32,
    playmat_rim_mode: Option<&str>,
) -> Result<Option<PlaymatSpec>, String> {
    if playmat_radius < 0 {
        return Ok(None);
    }
    let radius = i16::try_from(playmat_radius)
        .map_err(|_| format!("playmatRadius out of i16 range: {playmat_radius}"))?;
    if !(1..=12).contains(&radius) {
        return Err(format!(
            "playmatRadius must be in 1..=12 (or < 0 for open table), got {radius}"
        ));
    }
    let rim_mode = match playmat_rim_mode {
        None | Some("full18-loops") => PlaymatRimMode::Full18Loops,
        Some("half9-loops") => PlaymatRimMode::Half9Loops,
        Some("six-loops") => {
            if radius % 2 == 0 {
                return Err(format!(
                    "playmatRimMode 'six-loops' requires an odd playmatRadius, got {radius}"
                ));
            }
            PlaymatRimMode::SixLoops
        }
        Some(other) => {
            return Err(format!("unknown playmatRimMode: {other}"));
        }
    };
    Ok(Some(PlaymatSpec { radius, rim_mode }))
}

fn parse_playmat_spec(
    playmat_radius: i32,
    playmat_rim_mode: Option<&str>,
) -> Result<Option<PlaymatSpec>, JsValue> {
    parse_playmat_spec_inner(playmat_radius, playmat_rim_mode).map_err(|e| JsValue::from_str(&e))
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
    let (board, cards) = parse_validated_board_and_cards(board_json, cards_json)?;
    let we: WireExplorerState =
        serde_json::from_str(explorer_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let ex = we.to_core().map_err(|e| JsValue::from_str(&e))?;
    let pm = parse_playmat_spec(playmat_radius, playmat_rim_mode.as_deref())?;

    let out = step_outcome_to_wire(&step_explorer(&board, &cards, ex, pm));
    serde_json::to_string(&out).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn wasm_get_stealth_shortcuts(
    board_json: &str,
    cards_json: &str,
    pos_json: &str,
    allow_revisit_card: bool,
) -> Result<String, JsValue> {
    let (board, cards) = parse_validated_board_and_cards(board_json, cards_json)?;
    let wp: WireTilePos =
        serde_json::from_str(pos_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let pos = wp.to_core().map_err(|e| JsValue::from_str(&e))?;

    let res = stealth_dests_to_wire(get_stealth_shortcuts(
        &board,
        &cards,
        pos,
        allow_revisit_card,
    ));
    serde_json::to_string(&res).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn wasm_get_all_board_tiles(board_json: &str, cards_json: &str) -> Result<String, JsValue> {
    let (board, cards) = parse_validated_board_and_cards(board_json, cards_json)?;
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
    let placed = wp.to_core().map_err(|e| JsValue::from_str(&e))?;
    validate_card_id(placed.card_id, cards.len(), "placed.cardId")
        .map_err(|e| JsValue::from_str(&e))?;
    let tiles: Vec<WireTilePos> = get_card_tiles(&placed, &cards)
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
    let (board, cards) = parse_validated_board_and_cards(board_json, cards_json)?;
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
    let (board, cards) = parse_validated_board_and_cards(board_json, cards_json)?;
    let touched_keys: Vec<String> =
        serde_json::from_str(touched_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let mode: ConnectivityMode =
        serde_json::from_str(mode_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let mut touched = Vec::with_capacity(touched_keys.len());
    for k in touched_keys {
        touched.push(parse_coord_key(&k).map_err(|e| JsValue::from_str(&e))?);
    }
    let pm = parse_playmat_spec(playmat_radius, playmat_rim_mode.as_deref())?;
    Ok(is_board_connectivity_valid(
        &board, &cards, &touched, mode, pm,
    ))
}
