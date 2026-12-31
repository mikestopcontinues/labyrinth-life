use crate::error::{WasmError, WasmResult};
use crate::wire::{
    WireCardDef, WireExplorerState, WirePlacedCard, WireTilePos, coord_key, parse_coord_key,
    validate_board_cards, validate_card_id, wire_board_to_core, wire_cards_to_slice,
};
use lablife_core::Portal;
use lablife_rules::graph::{
    StealthDestination, StepOutcome, get_all_board_tiles, get_card_tiles,
    get_path_connected_neighbors, get_stealth_destinations, get_stealth_shortcuts,
    is_board_connectivity_valid, step_explorer,
};
use lablife_rules::types::{CardDef, PlaymatRimMode, PlaymatSpec, StealthMode};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use wasm_bindgen::prelude::*;

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireStepOutcome {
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WireStepOption {
    pub branch: Portal,
    pub next: WireExplorerState,
    pub entered_card_key: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WireStealthDest {
    pub dest: WireTilePos,
    pub entered_card_keys: Vec<String>,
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
) -> WasmResult<(lablife_rules::BoardMap, Arc<[CardDef]>)> {
    let wb: BTreeMap<String, WirePlacedCard> = serde_json::from_str(board_json)?;
    let wc: BTreeMap<String, WireCardDef> = serde_json::from_str(cards_json)?;
    let board = wire_board_to_core(&wb)?;
    let cards = wire_cards_to_slice(&wc)?;
    validate_board_cards(&board, cards.len())?;
    Ok((board, cards))
}

pub fn parse_playmat_spec_inner(
    playmat_radius: i32,
    playmat_rim_mode: Option<&str>,
) -> WasmResult<Option<PlaymatSpec>> {
    if playmat_radius < 0 {
        return Ok(None);
    }
    let radius = i16::try_from(playmat_radius).map_err(|_| {
        WasmError::InvalidPlaymat(format!("playmatRadius out of i16 range: {playmat_radius}"))
    })?;
    if !(1..=12).contains(&radius) {
        return Err(WasmError::InvalidPlaymat(format!(
            "playmatRadius must be in 1..=12 (or < 0 for open table), got {radius}"
        )));
    }
    let rim_mode = match playmat_rim_mode {
        None | Some("full18-loops") => PlaymatRimMode::Full18Loops,
        Some("half9-loops") => PlaymatRimMode::Half9Loops,
        Some(other) => {
            return Err(WasmError::InvalidPlaymat(format!(
                "unknown playmatRimMode: {other}"
            )));
        }
    };
    Ok(Some(PlaymatSpec { radius, rim_mode }))
}

fn step_explorer_json_inner(
    board_json: &str,
    cards_json: &str,
    explorer_json: &str,
    playmat_radius: i32,
    playmat_rim_mode: Option<&str>,
) -> WasmResult<String> {
    let (board, cards) = parse_validated_board_and_cards(board_json, cards_json)?;
    let we: WireExplorerState = serde_json::from_str(explorer_json)?;
    let ex = we.to_core()?;
    let pm = parse_playmat_spec_inner(playmat_radius, playmat_rim_mode)?;
    let out = step_outcome_to_wire(&step_explorer(&board, &cards, ex, pm));
    Ok(serde_json::to_string(&out)?)
}

fn stealth_shortcuts_json_inner(
    board_json: &str,
    cards_json: &str,
    pos_json: &str,
    stealth_mode_json: Option<&str>,
    playmat_radius: i32,
    playmat_rim_mode: Option<&str>,
) -> WasmResult<String> {
    let (board, cards) = parse_validated_board_and_cards(board_json, cards_json)?;
    let wp: WireTilePos = serde_json::from_str(pos_json)?;
    let pos = wp.to_core()?;
    let pm = parse_playmat_spec_inner(playmat_radius, playmat_rim_mode)?;
    let dests = if let Some(raw_mode) = stealth_mode_json {
        let mode: StealthMode = serde_json::from_str(raw_mode)?;
        get_stealth_destinations(&board, &cards, pos, mode, pm)
    } else {
        get_stealth_shortcuts(&board, &cards, pos, true)
    };
    let res = stealth_dests_to_wire(dests);
    Ok(serde_json::to_string(&res)?)
}

fn all_board_tiles_json_inner(board_json: &str, cards_json: &str) -> WasmResult<String> {
    let (board, cards) = parse_validated_board_and_cards(board_json, cards_json)?;
    let tiles: Vec<WireTilePos> = get_all_board_tiles(&board, &cards)
        .into_iter()
        .map(WireTilePos::from_core)
        .collect();
    Ok(serde_json::to_string(&tiles)?)
}

fn card_tiles_json_inner(placed_json: &str, cards_json: &str) -> WasmResult<String> {
    let wp: WirePlacedCard = serde_json::from_str(placed_json)?;
    let wc: BTreeMap<String, WireCardDef> = serde_json::from_str(cards_json)?;
    let cards = wire_cards_to_slice(&wc)?;
    let placed = wp.to_core()?;
    validate_card_id(placed.card_id, cards.len(), "placed.cardId")?;
    let tiles: Vec<WireTilePos> = get_card_tiles(&placed, &cards)
        .into_iter()
        .map(WireTilePos::from_core)
        .collect();
    Ok(serde_json::to_string(&tiles)?)
}

fn path_connected_neighbors_json_inner(
    board_json: &str,
    cards_json: &str,
    key: &str,
    playmat_radius: i32,
    playmat_rim_mode: Option<&str>,
) -> WasmResult<String> {
    let (board, cards) = parse_validated_board_and_cards(board_json, cards_json)?;
    let coord = parse_coord_key(key)?;
    let pm = parse_playmat_spec_inner(playmat_radius, playmat_rim_mode)?;
    let out: Vec<String> = get_path_connected_neighbors(&board, &cards, coord, pm)
        .into_iter()
        .map(coord_key)
        .collect();
    Ok(serde_json::to_string(&out)?)
}

fn is_board_connectivity_valid_inner(
    board_json: &str,
    cards_json: &str,
    touched_json: &str,
    playmat_radius: i32,
    playmat_rim_mode: Option<&str>,
) -> WasmResult<bool> {
    let (board, cards) = parse_validated_board_and_cards(board_json, cards_json)?;
    let touched_keys: Vec<String> = serde_json::from_str(touched_json)?;
    let mut touched = Vec::with_capacity(touched_keys.len());
    for k in touched_keys {
        touched.push(parse_coord_key(&k)?);
    }
    let pm = parse_playmat_spec_inner(playmat_radius, playmat_rim_mode)?;
    Ok(is_board_connectivity_valid(&board, &cards, &touched, pm))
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
    step_explorer_json_inner(
        board_json,
        cards_json,
        explorer_json,
        playmat_radius,
        playmat_rim_mode.as_deref(),
    )
    .map_err(JsValue::from)
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
pub fn wasm_get_stealth_shortcuts(
    board_json: &str,
    cards_json: &str,
    pos_json: &str,
    stealth_mode_json: Option<String>,
    playmat_radius: i32,
    playmat_rim_mode: Option<String>,
) -> Result<String, JsValue> {
    stealth_shortcuts_json_inner(
        board_json,
        cards_json,
        pos_json,
        stealth_mode_json.as_deref(),
        playmat_radius,
        playmat_rim_mode.as_deref(),
    )
    .map_err(JsValue::from)
}

#[wasm_bindgen]
pub fn wasm_get_all_board_tiles(board_json: &str, cards_json: &str) -> Result<String, JsValue> {
    all_board_tiles_json_inner(board_json, cards_json).map_err(JsValue::from)
}

#[wasm_bindgen]
pub fn wasm_get_card_tiles(placed_json: &str, cards_json: &str) -> Result<String, JsValue> {
    card_tiles_json_inner(placed_json, cards_json).map_err(JsValue::from)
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
    path_connected_neighbors_json_inner(
        board_json,
        cards_json,
        key,
        playmat_radius,
        playmat_rim_mode.as_deref(),
    )
    .map_err(JsValue::from)
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
pub fn wasm_is_board_connectivity_valid(
    board_json: &str,
    cards_json: &str,
    touched_json: &str,
    playmat_radius: i32,
    playmat_rim_mode: Option<String>,
) -> Result<bool, JsValue> {
    is_board_connectivity_valid_inner(
        board_json,
        cards_json,
        touched_json,
        playmat_radius,
        playmat_rim_mode.as_deref(),
    )
    .map_err(JsValue::from)
}
