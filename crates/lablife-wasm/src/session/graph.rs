use super::WasmGameSession;
use crate::graph_bridge::{stealth_dests_to_wire, step_outcome_to_wire};
use crate::wire::{
    WireExplorerState, WirePlacedCard, WireTilePos, coord_key, parse_coord_key,
    validate_board_cards, validate_card_id, wire_board_to_core,
};
use lablife_rules::BoardMap;
use lablife_rules::graph::{
    get_all_board_tiles, get_card_tiles, get_path_connected_neighbors, get_stealth_shortcuts,
    is_board_connectivity_valid, step_explorer,
};
use lablife_rules::types::ConnectivityMode;
use std::borrow::Cow;
use std::collections::BTreeMap;
use wasm_bindgen::prelude::*;

impl WasmGameSession {
    fn resolve_board<'a>(
        &'a self,
        board_override_json: Option<&str>,
    ) -> Result<Cow<'a, BoardMap>, String> {
        let state = self.inner.state();
        if let Some(raw) = board_override_json {
            let wb: BTreeMap<String, WirePlacedCard> =
                serde_json::from_str(raw).map_err(|e| e.to_string())?;
            let board = wire_board_to_core(&wb)?;
            validate_board_cards(&board, state.cards.len())?;
            Ok(Cow::Owned(board))
        } else {
            Ok(Cow::Borrowed(&state.board))
        }
    }

    pub fn step_explorer_inner(
        &self,
        explorer_json: &str,
        board_override_json: Option<&str>,
    ) -> Result<String, String> {
        let board = self.resolve_board(board_override_json)?;
        let we: WireExplorerState =
            serde_json::from_str(explorer_json).map_err(|e| e.to_string())?;
        let ex = we.to_core()?;
        let state = self.inner.state();
        let pm = state.ruleset.effective_playmat_spec();
        let out = step_outcome_to_wire(&step_explorer(board.as_ref(), &state.cards, ex, pm));
        serde_json::to_string(&out).map_err(|e| e.to_string())
    }

    pub fn stealth_shortcuts_inner(
        &self,
        pos_json: &str,
        allow_revisit_card: Option<bool>,
        board_override_json: Option<&str>,
    ) -> Result<String, String> {
        let board = self.resolve_board(board_override_json)?;
        let wp: WireTilePos = serde_json::from_str(pos_json).map_err(|e| e.to_string())?;
        let pos = wp.to_core()?;
        let state = self.inner.state();
        let allow_revisit = allow_revisit_card.unwrap_or(state.ruleset.stealth_allow_revisit_card);
        let res = stealth_dests_to_wire(get_stealth_shortcuts(
            board.as_ref(),
            &state.cards,
            pos,
            allow_revisit,
        ));
        serde_json::to_string(&res).map_err(|e| e.to_string())
    }

    pub fn all_board_tiles_inner(
        &self,
        board_override_json: Option<&str>,
    ) -> Result<String, String> {
        let board = self.resolve_board(board_override_json)?;
        let state = self.inner.state();
        let tiles: Vec<WireTilePos> = get_all_board_tiles(board.as_ref(), &state.cards)
            .into_iter()
            .map(WireTilePos::from_core)
            .collect();
        serde_json::to_string(&tiles).map_err(|e| e.to_string())
    }

    pub fn card_tiles_inner(&self, placed_json: &str) -> Result<String, String> {
        let wp: WirePlacedCard = serde_json::from_str(placed_json).map_err(|e| e.to_string())?;
        let placed = wp.to_core()?;
        let cards = &self.inner.state().cards;
        validate_card_id(placed.card_id, cards.len(), "placed.cardId")?;
        let tiles: Vec<WireTilePos> = get_card_tiles(&placed, cards)
            .into_iter()
            .map(WireTilePos::from_core)
            .collect();
        serde_json::to_string(&tiles).map_err(|e| e.to_string())
    }

    pub fn path_connected_neighbors_inner(
        &self,
        key: &str,
        board_override_json: Option<&str>,
    ) -> Result<String, String> {
        let board = self.resolve_board(board_override_json)?;
        let coord = parse_coord_key(key)?;
        let state = self.inner.state();
        let pm = state.ruleset.effective_playmat_spec();
        let out: Vec<String> =
            get_path_connected_neighbors(board.as_ref(), &state.cards, coord, pm)
                .into_iter()
                .map(coord_key)
                .collect();
        serde_json::to_string(&out).map_err(|e| e.to_string())
    }

    pub fn is_board_connectivity_valid_inner(
        &self,
        touched_json: &str,
        mode_json: Option<&str>,
        board_override_json: Option<&str>,
    ) -> Result<bool, String> {
        let board = self.resolve_board(board_override_json)?;
        let touched_keys: Vec<String> =
            serde_json::from_str(touched_json).map_err(|e| e.to_string())?;
        let state = self.inner.state();
        let mode: ConnectivityMode = match mode_json {
            Some(raw) => serde_json::from_str(raw).map_err(|e| e.to_string())?,
            None => state.ruleset.connectivity_mode,
        };
        let mut touched = Vec::with_capacity(touched_keys.len());
        for k in touched_keys {
            touched.push(parse_coord_key(&k)?);
        }
        let pm = state.ruleset.effective_playmat_spec();
        Ok(is_board_connectivity_valid(
            board.as_ref(),
            &state.cards,
            &touched,
            mode,
            pm,
        ))
    }
}

#[wasm_bindgen]
impl WasmGameSession {
    #[allow(clippy::needless_pass_by_value)]
    pub fn step_explorer_json(
        &self,
        explorer_json: &str,
        board_override_json: Option<String>,
    ) -> Result<String, JsValue> {
        self.step_explorer_inner(explorer_json, board_override_json.as_deref())
            .map_err(|e| JsValue::from_str(&e))
    }

    #[allow(clippy::needless_pass_by_value)]
    pub fn stealth_shortcuts_json(
        &self,
        pos_json: &str,
        allow_revisit_card: Option<bool>,
        board_override_json: Option<String>,
    ) -> Result<String, JsValue> {
        self.stealth_shortcuts_inner(pos_json, allow_revisit_card, board_override_json.as_deref())
            .map_err(|e| JsValue::from_str(&e))
    }

    #[allow(clippy::needless_pass_by_value)]
    pub fn all_board_tiles_json(
        &self,
        board_override_json: Option<String>,
    ) -> Result<String, JsValue> {
        self.all_board_tiles_inner(board_override_json.as_deref())
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn card_tiles_json(&self, placed_json: &str) -> Result<String, JsValue> {
        self.card_tiles_inner(placed_json)
            .map_err(|e| JsValue::from_str(&e))
    }

    #[allow(clippy::needless_pass_by_value)]
    pub fn path_connected_neighbors_json(
        &self,
        key: &str,
        board_override_json: Option<String>,
    ) -> Result<String, JsValue> {
        self.path_connected_neighbors_inner(key, board_override_json.as_deref())
            .map_err(|e| JsValue::from_str(&e))
    }

    #[allow(clippy::needless_pass_by_value)]
    pub fn is_board_connectivity_valid(
        &self,
        touched_json: &str,
        mode_json: Option<String>,
        board_override_json: Option<String>,
    ) -> Result<bool, JsValue> {
        self.is_board_connectivity_valid_inner(
            touched_json,
            mode_json.as_deref(),
            board_override_json.as_deref(),
        )
        .map_err(|e| JsValue::from_str(&e))
    }
}
