use crate::wire::{parse_coord_key, WireCardDef, WirePlacedCard};
use lablife_core::{CardDef, CardId, EdgeIdx, PlayerId, Power, TileType};
use lablife_rules::types::{
    ActiveMoveContext, AfterMove, ExhaustionResume, GamePhase, GameState, GoalSwapSource,
    PowerSourceKey,
};
use std::collections::BTreeMap;
use std::sync::Arc;

#[inline]
pub fn validate_rotation(rotation: EdgeIdx, label: &str) -> Result<EdgeIdx, String> {
    if rotation >= 6 {
        return Err(format!("{label} out of range 0..6: {rotation}"));
    }
    Ok(rotation)
}

#[inline]
pub fn validate_world_edge(edge: EdgeIdx, label: &str) -> Result<EdgeIdx, String> {
    if edge >= 6 {
        return Err(format!("{label} out of range 0..6: {edge}"));
    }
    Ok(edge)
}

#[inline]
pub fn validate_nonzero_card_id(id: CardId, label: &str) -> Result<CardId, String> {
    if id == 0 {
        return Err(format!("{label} must be >= 1, got 0"));
    }
    Ok(id)
}

#[inline]
pub fn validate_card_id(id: CardId, total_cards: usize, label: &str) -> Result<CardId, String> {
    if id == 0 || (id as usize) > total_cards {
        return Err(format!(
            "{label} cardId {id} out of valid range 1..={total_cards}"
        ));
    }
    Ok(id)
}

#[inline]
pub fn validate_player_id(id: PlayerId, player_count: usize, label: &str) -> Result<PlayerId, String> {
    if (id as usize) >= player_count {
        return Err(format!(
            "{label} playerId {id} out of valid range 0..{player_count}"
        ));
    }
    Ok(id)
}

pub fn wire_cards_to_slice(
    cards_by_id: &BTreeMap<String, WireCardDef>,
) -> Result<Arc<[CardDef]>, String> {
    for wc in cards_by_id.values() {
        validate_nonzero_card_id(wc.id, "cardsById.id")?;
    }
    let max_id = cards_by_id.values().map(|c| c.id).max().unwrap_or(0);
    let mut vec = Vec::with_capacity(max_id as usize);
    for id in 1u16..=max_id {
        let key = id.to_string();
        if let Some(wc) = cards_by_id.get(&key) {
            let p0 = Power::from_id(&wc.powers[0])
                .ok_or_else(|| format!("Unknown power ID '{}' on card {}", wc.powers[0], wc.id))?;
            let p1 = Power::from_id(&wc.powers[1])
                .ok_or_else(|| format!("Unknown power ID '{}' on card {}", wc.powers[1], wc.id))?;
            vec.push(CardDef {
                id: wc.id,
                powers: [p0, p1],
                tiles: wc.tiles,
            });
        } else {
            vec.push(CardDef {
                id,
                powers: [Power::Deviance, Power::Charm],
                tiles: [TileType::Wall; 6],
            });
        }
    }
    Ok(Arc::from(vec))
}

pub fn wire_board_to_core(
    board: &BTreeMap<String, WirePlacedCard>,
) -> Result<lablife_rules::BoardMap, String> {
    let mut out = lablife_rules::BoardMap::with_capacity(board.len());
    for (k, v) in board {
        let coord = parse_coord_key(k)?;
        out.insert(coord, v.to_core()?);
    }
    Ok(out)
}

pub fn validate_board_cards(
    board: &lablife_rules::BoardMap,
    total_cards: usize,
) -> Result<(), String> {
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
) -> Result<(), String> {
    validate_player_id(mv.target_player_id, player_count, label)?;
    validate_player_id(mv.controller_player_id, player_count, label)?;
    if let AfterMove::ChoosePower { played_card_id, .. } = mv.after_move {
        validate_card_id(played_card_id, total_cards, "move.afterMoveCardId")?;
    }
    Ok(())
}

fn validate_exhaustion_resume(
    resume: ExhaustionResume,
    player_count: usize,
    total_cards: usize,
) -> Result<(), String> {
    if let ExhaustionResume::VoidGoal { player_id, mv } = resume {
        validate_player_id(player_id, player_count, "resume.voidGoal.playerId")?;
        validate_move_context(mv, player_count, total_cards, "resume.voidGoal.move")?;
    }
    Ok(())
}

fn validate_source_key(src: PowerSourceKey, total_cards: usize, label: &str) -> Result<(), String> {
    match src {
        PowerSourceKey::Played(id)
        | PowerSourceKey::Faith(id)
        | PowerSourceKey::Lust(id)
        | PowerSourceKey::Luck(id) => {
            validate_card_id(id, total_cards, label)?;
        }
        PowerSourceKey::Wit(_) => {}
    }
    Ok(())
}

pub fn validate_core_state(state: &GameState) -> Result<(), String> {
    let total_cards = state.cards.len();
    let player_count = state.players.len();
    if player_count == 0 {
        return Err("players must not be empty".to_owned());
    }
    validate_player_id(state.active_player_index, player_count, "activePlayerIndex")?;
    validate_board_cards(&state.board, total_cards)?;

    for &id in &state.draw_pile {
        validate_card_id(id, total_cards, "drawPile")?;
    }
    for &id in &state.discard_pile {
        validate_card_id(id, total_cards, "discardPile")?;
    }
    for &id in &state.crossroads_cards {
        validate_card_id(id, total_cards, "crossroadsCards")?;
    }
    for &id in &state.market_cards {
        validate_card_id(id, total_cards, "marketCards")?;
    }
    for p in &state.players {
        if let Some(gid) = p.goal_card_id {
            validate_card_id(gid, total_cards, "player.goalCardId")?;
        }
        for &cid in &p.hand {
            validate_card_id(cid, total_cards, "player.hand")?;
        }
        if let Some(ex) = p.explorer {
            validate_world_edge(ex.pos.world_edge, "player.explorer.worldEdge")?;
        }
    }
    if let Some((cid, _, _)) = state.side_hustle_followup {
        validate_card_id(cid, total_cards, "sideHustleFollowup")?;
    }
    for &(pid, _) in &state.turn_scored_coords {
        validate_player_id(pid, player_count, "turnScoredCoords")?;
    }
    if let Some(mv) = state.paused_move {
        validate_move_context(mv, player_count, total_cards, "pausedMove")?;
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
            source,
            mv,
        } => {
            validate_player_id(*player_id, player_count, "phase.selectSwappedGoal.playerId")?;
            validate_move_context(*mv, player_count, total_cards, "phase.selectSwappedGoal.move")?;
            if let GoalSwapSource::Drawn(cands) = source {
                for &cid in cands {
                    validate_card_id(cid, total_cards, "phase.selectSwappedGoal.candidateCardId")?;
                }
            }
        }
        GamePhase::ChoosePower {
            played_card_id,
            luck_chain,
            ..
        } => {
            validate_card_id(*played_card_id, total_cards, "phase.choosePower.playedCardId")?;
            if let Some(lc) = luck_chain {
                for &src in &lc.chain_sources {
                    validate_source_key(src, total_cards, "phase.choosePower.luckChainSource")?;
                }
            }
        }
        GamePhase::ResolvePower { pending, .. } => {
            validate_source_key(pending.source_key, total_cards, "phase.resolvePower.sourceKey")?;
            for &src in &pending.chain_sources {
                validate_source_key(src, total_cards, "phase.resolvePower.chainSource")?;
            }
        }
        GamePhase::DraftMarket { resume } | GamePhase::TrimHand { resume, .. } => {
            validate_exhaustion_resume(*resume, player_count, total_cards)?;
        }
        GamePhase::DrawExhausted {
            decider_player_id,
            resume,
        } => {
            validate_player_id(
                *decider_player_id,
                player_count,
                "phase.drawExhausted.deciderPlayerId",
            )?;
            validate_exhaustion_resume(*resume, player_count, total_cards)?;
        }
        GamePhase::GameOver { winner_ids, .. } => {
            for &wid in winner_ids {
                validate_player_id(wid, player_count, "phase.gameOver.winnerId")?;
            }
        }
        GamePhase::ChooseTurnOrder | GamePhase::PlayCard { .. } => {}
    }
    Ok(())
}
