use crate::error::{WasmError, WasmResult};
use crate::wire::{WireCardDef, WirePlacedCard, parse_coord_key};
use lablife_core::{CardDef, CardId, EdgeIdx, PlayerId, Power};
use lablife_rules::types::{
    ActiveMoveContext, AfterMove, GamePhase, GameState, GoalPickResume, GoalSwapResume,
    PowerSourceKey,
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Maximum accepted deck size across WASM wire boundaries (canonical 16-power deck is 120 cards).
pub const MAX_WIRE_DECK_CARDS: usize = 256;

#[inline]
pub fn validate_rotation(rotation: EdgeIdx, label: &str) -> WasmResult<EdgeIdx> {
    if rotation >= 6 {
        return Err(WasmError::Validation(format!(
            "{label} out of range 0..6: {rotation}"
        )));
    }
    Ok(rotation)
}

#[inline]
pub fn validate_world_edge(edge: EdgeIdx, label: &str) -> WasmResult<EdgeIdx> {
    if edge >= 6 {
        return Err(WasmError::Validation(format!(
            "{label} out of range 0..6: {edge}"
        )));
    }
    Ok(edge)
}

#[inline]
pub fn validate_nonzero_card_id(id: CardId, label: &str) -> WasmResult<CardId> {
    if id == 0 {
        return Err(WasmError::Validation(format!(
            "{label} must be >= 1, got 0"
        )));
    }
    Ok(id)
}

#[inline]
pub fn validate_card_id(id: CardId, total_cards: usize, label: &str) -> WasmResult<CardId> {
    if id == 0 || (id as usize) > total_cards {
        return Err(WasmError::Validation(format!(
            "{label} cardId {id} out of valid range 1..={total_cards}"
        )));
    }
    Ok(id)
}

#[inline]
pub fn validate_player_id(id: PlayerId, player_count: usize, label: &str) -> WasmResult<PlayerId> {
    if (id as usize) >= player_count {
        return Err(WasmError::Validation(format!(
            "{label} playerId {id} out of valid range 0..{player_count}"
        )));
    }
    Ok(id)
}

pub fn wire_cards_to_slice(
    cards_by_id: &BTreeMap<String, WireCardDef>,
) -> WasmResult<Arc<[CardDef]>> {
    let count = cards_by_id.len();
    if count > MAX_WIRE_DECK_CARDS {
        return Err(WasmError::Validation(format!(
            "cardsById has {count} cards, exceeding maximum {MAX_WIRE_DECK_CARDS}"
        )));
    }
    for (key, wc) in cards_by_id {
        validate_nonzero_card_id(wc.id, "cardsById.id")?;
        if key != &wc.id.to_string() {
            return Err(WasmError::Validation(format!(
                "cardsById key '{key}' does not match card.id {}",
                wc.id
            )));
        }
        if (wc.id as usize) > count {
            return Err(WasmError::Validation(format!(
                "cardsById has sparse or out-of-range card id {} for deck size {count} (expected contiguous 1..={count})",
                wc.id
            )));
        }
    }
    let mut vec = Vec::with_capacity(count);
    for id in 1u16..=(count as u16) {
        let key = id.to_string();
        let wc = cards_by_id.get(&key).ok_or_else(|| {
            WasmError::Validation(format!(
                "cardsById is missing card id {id} (expected contiguous 1..={count})"
            ))
        })?;
        let p0 = Power::from_id(&wc.powers[0]).ok_or_else(|| {
            WasmError::Validation(format!(
                "Unknown power ID '{}' on card {}",
                wc.powers[0], wc.id
            ))
        })?;
        let p1 = Power::from_id(&wc.powers[1]).ok_or_else(|| {
            WasmError::Validation(format!(
                "Unknown power ID '{}' on card {}",
                wc.powers[1], wc.id
            ))
        })?;
        vec.push(CardDef {
            id: wc.id,
            powers: [p0, p1],
            tiles: wc.tiles,
        });
    }
    Ok(Arc::from(vec))
}

pub type WireDeckParts = (Arc<[CardDef]>, BTreeMap<String, WireCardDef>);

pub fn wire_deck_to_map_and_slice(deck: Vec<WireCardDef>) -> WasmResult<WireDeckParts> {
    if deck.len() > MAX_WIRE_DECK_CARDS {
        return Err(WasmError::Validation(format!(
            "deck has {} cards, exceeding maximum {MAX_WIRE_DECK_CARDS}",
            deck.len()
        )));
    }
    let mut by_id = BTreeMap::new();
    for card in deck {
        validate_nonzero_card_id(card.id, "deck.cardId")?;
        let key = card.id.to_string();
        if by_id.insert(key, card).is_some() {
            return Err(WasmError::Validation(
                "deck contains duplicate card id".to_owned(),
            ));
        }
    }
    let arr = wire_cards_to_slice(&by_id)?;
    Ok((arr, by_id))
}

pub fn wire_board_to_core(
    board: &BTreeMap<String, WirePlacedCard>,
) -> WasmResult<lablife_rules::BoardMap> {
    let mut out = lablife_rules::BoardMap::with_capacity(board.len());
    for (k, v) in board {
        let coord = parse_coord_key(k)?;
        out.insert(coord, v.to_core()?);
    }
    Ok(out)
}

pub fn validate_board_cards(board: &lablife_rules::BoardMap, total_cards: usize) -> WasmResult<()> {
    for placed in board.values() {
        validate_card_id(placed.card_id, total_cards, "board.cardId")?;
        validate_rotation(placed.rotation, "board.rotation")?;
        for &u in placed.under_stack_slice() {
            validate_card_id(u, total_cards, "board.underStack")?;
        }
    }
    Ok(())
}

fn validate_move_context(
    mv: ActiveMoveContext,
    player_count: usize,
    total_cards: usize,
    label: &str,
) -> WasmResult<()> {
    validate_player_id(mv.target_player_id, player_count, label)?;
    validate_player_id(mv.controller_player_id, player_count, label)?;
    if let AfterMove::ChoosePower { played_card_id, .. } = mv.after_move {
        validate_card_id(played_card_id, total_cards, "move.afterMoveCardId")?;
    }
    Ok(())
}

fn validate_source_key(src: PowerSourceKey, total_cards: usize, label: &str) -> WasmResult<()> {
    match src {
        PowerSourceKey::Played(id) | PowerSourceKey::Faith(id) | PowerSourceKey::Lust(id) => {
            validate_card_id(id, total_cards, label)?;
        }
        PowerSourceKey::Wit(_) => {}
    }
    Ok(())
}

pub fn validate_core_state(state: &GameState) -> WasmResult<()> {
    let total_cards = state.cards.len();
    let player_count = state.players.len();
    if !(2..=6).contains(&player_count) {
        return Err(WasmError::Validation(format!(
            "players count must be 2..=6, got {player_count}"
        )));
    }
    validate_player_id(state.active_player_index, player_count, "activePlayerIndex")?;
    validate_board_cards(&state.board, total_cards)?;

    for &id in &state.draw_pile {
        validate_card_id(id, total_cards, "drawPile")?;
    }
    for &id in &state.discard_pile {
        validate_card_id(id, total_cards, "discardPile")?;
    }
    for (seat_idx, p) in state.players.iter().enumerate() {
        if usize::from(p.id) != seat_idx {
            return Err(WasmError::Validation(format!(
                "player at seat index {seat_idx} has mismatched id {}",
                p.id
            )));
        }
        if p.hand.len() != p.hand_known_by.len() {
            return Err(WasmError::Validation(format!(
                "player {} hand/handKnownBy length mismatch ({} != {})",
                p.id,
                p.hand.len(),
                p.hand_known_by.len()
            )));
        }
        if let Some(gid) = p.goal_card_id {
            validate_card_id(gid, total_cards, "player.goalCardId")?;
        }
        if let Some(scid) = p.shielded_card_id {
            validate_card_id(scid, total_cards, "player.shieldedCardId")?;
        }
        for &cid in &p.hand {
            validate_card_id(cid, total_cards, "player.hand")?;
        }
        if let Some(ex) = p.explorer {
            validate_world_edge(ex.pos.world_edge, "player.explorer.worldEdge")?;
        }
    }
    if let Some((cid, other_power, first_mask)) = state.side_hustle_followup {
        validate_card_id(cid, total_cards, "sideHustleFollowup")?;
        let card = state.card(cid);
        if !card.has_power(other_power) {
            return Err(WasmError::Validation(format!(
                "sideHustleFollowup power {other_power:?} is not on card {cid}"
            )));
        }
        let first_power = if card.powers[0] == other_power {
            card.powers[1]
        } else {
            card.powers[0]
        };
        if first_mask != first_power.bit() {
            return Err(WasmError::Validation(format!(
                "sideHustleFollowup mask 0x{first_mask:04x} does not match paired power {first_power:?} on card {cid}"
            )));
        }
    }
    for &(pid, _) in &state.turn_scored_coords {
        validate_player_id(pid, player_count, "turnScoredCoords")?;
    }

    match &state.phase {
        GamePhase::SetupGoal { player_index }
        | GamePhase::SetupPlace { player_index }
        | GamePhase::SetupExplorer { player_index } => {
            validate_player_id(*player_index, player_count, "phase.playerIndex")?;
        }
        GamePhase::Move(mv) => {
            validate_move_context(*mv, player_count, total_cards, "phase.move")?;
        }
        GamePhase::ChooseVoidGoal { player_id, mv } => {
            validate_player_id(*player_id, player_count, "phase.chooseVoidGoal.playerId")?;
            validate_move_context(*mv, player_count, total_cards, "phase.chooseVoidGoal.move")?;
        }
        GamePhase::SelectSwappedGoal {
            player_id,
            candidates,
            resume,
        } => {
            validate_player_id(*player_id, player_count, "phase.selectSwappedGoal.playerId")?;
            for &cid in candidates {
                validate_card_id(cid, total_cards, "phase.selectSwappedGoal.candidateCardId")?;
            }
            if let GoalSwapResume::VoidMove { mv } = resume {
                validate_move_context(
                    *mv,
                    player_count,
                    total_cards,
                    "phase.selectSwappedGoal.move",
                )?;
            }
        }
        GamePhase::PickGoalFromHand {
            player_id,
            disallow_card_id,
            resume,
        } => {
            validate_player_id(*player_id, player_count, "phase.pickGoalFromHand.playerId")?;
            if let Some(cid) = disallow_card_id {
                validate_card_id(*cid, total_cards, "phase.pickGoalFromHand.disallowCardId")?;
            }
            if let GoalPickResume::VoidMove { mv } = resume {
                validate_move_context(
                    *mv,
                    player_count,
                    total_cards,
                    "phase.pickGoalFromHand.move",
                )?;
            }
        }
        GamePhase::ChoosePower {
            played_card_id,
            side_hustle_chain,
            ..
        } => {
            validate_card_id(
                *played_card_id,
                total_cards,
                "phase.choosePower.playedCardId",
            )?;
            if let Some(sh) = side_hustle_chain {
                for &src in &sh.chain_sources {
                    validate_source_key(
                        src,
                        total_cards,
                        "phase.choosePower.sideHustleChainSource",
                    )?;
                }
            }
        }
        GamePhase::ResolvePower { pending, .. } => {
            validate_source_key(
                pending.source_key,
                total_cards,
                "phase.resolvePower.sourceKey",
            )?;
            for &src in &pending.chain_sources {
                validate_source_key(src, total_cards, "phase.resolvePower.chainSource")?;
            }
        }
        GamePhase::CharmSwap {
            target_player_id, ..
        } => {
            validate_player_id(
                *target_player_id,
                player_count,
                "phase.charmSwap.targetPlayerId",
            )?;
        }
        GamePhase::GameOver { winner_ids, .. } => {
            for &wid in winner_ids {
                validate_player_id(wid, player_count, "phase.gameOver.winnerId")?;
            }
        }
        GamePhase::ChooseTurnOrder | GamePhase::PlayCard { .. } | GamePhase::TrimHand { .. } => {}
    }
    Ok(())
}
