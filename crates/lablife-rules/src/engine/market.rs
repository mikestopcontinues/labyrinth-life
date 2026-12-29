use super::powers::finish_after_power;
use super::turn_flow::{
    draw_card_for_active_or_exhaust, finish_or_trim_hand, reshuffle_discard_if_needed,
};
use crate::types::{
    CardId, CreativityMode, DeckExhaustionMode, EngineError, ExhaustionResume, GameAction,
    GamePhase, GameState, MarketMode, RulesetConfig,
};

pub(super) fn init_market_cards(
    draw_pile: &mut Vec<CardId>,
    ruleset: &RulesetConfig,
) -> Vec<CardId> {
    let want = ruleset.market_mode.size();
    if want == 0 {
        return Vec::new();
    }
    let take_n = want.min(draw_pile.len());
    draw_pile.drain(0..take_n).collect()
}

#[must_use]
pub(super) fn refill_market_if_available(state: &mut GameState) -> bool {
    let want = state.ruleset.market_mode.size();
    if want == 0 || state.sudden_death {
        return false;
    }
    while state.market_cards.len() < want {
        if reshuffle_discard_if_needed(state) {
            return true;
        }
        if state.draw_pile.is_empty() {
            break;
        }
        state.market_cards.push(state.draw_pile.remove(0));
    }
    false
}

/// Zero-Click Market Conveyor + end-of-turn market refill:
/// If 3 consecutive blind draws (or 2 in 2P, i.e. 1 full round) pass with 0 market picks,
/// automatically discard the oldest market slot (`index 0`) before refilling.
#[must_use]
pub(super) fn conveyor_and_refill_market(state: &mut GameState) -> bool {
    if state.ruleset.market_mode == MarketMode::BlindDeck || state.sudden_death {
        return false;
    }
    let flush_thresh = (state.players.len() as u8).clamp(2, 3);
    if state.market_blind_streak >= flush_thresh && !state.market_cards.is_empty() {
        let oldest = state.market_cards.remove(0);
        state.discard_pile.push(oldest);
        state.market_blind_streak = 0;
        state.telemetry.market_conveyor_flushes += 1;
    }
    refill_market_if_available(state)
}

#[inline]
pub(super) fn can_blind_draw_from_market(state: &GameState) -> bool {
    if !state.draw_pile.is_empty() {
        return true;
    }
    if state.sudden_death {
        return false;
    }
    let allows_reshuffle = matches!(
        state.ruleset.deck_exhaustion_mode,
        DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::ReshuffleThenSuddenDeath
    );
    allows_reshuffle && !state.discard_pile.is_empty()
}

/// Enters `GamePhase::DraftMarket` for the single end-of-play replacement draw when `OpenMarket` is
/// active and face-up market cards are available; otherwise falls through to standard blind draw.
pub(super) fn enter_draft_market_or_draw(state: &mut GameState, resume: ExhaustionResume) {
    let eligible_resume = matches!(
        resume,
        ExhaustionResume::EndTurn
            | ExhaustionResume::AfterPlayMove
            | ExhaustionResume::GreedFirstDraw { .. }
            | ExhaustionResume::GreedBonus { .. }
    );
    if state.ruleset.market_mode != MarketMode::BlindDeck && !state.sudden_death && eligible_resume
    {
        if refill_market_if_available(state) {
            return;
        }
        if !state.market_cards.is_empty() {
            state.phase = GamePhase::DraftMarket { resume };
            return;
        }
    }
    draw_card_for_active_or_exhaust(state, resume);
}

pub(super) fn get_legal_market_actions(state: &GameState, limit: usize) -> Vec<GameAction> {
    let mut actions = Vec::with_capacity(state.market_cards.len() + 1);
    for &cid in &state.market_cards {
        if actions.len() >= limit {
            break;
        }
        actions.push(GameAction::DraftMarketCard { card_id: Some(cid) });
    }
    if actions.len() < limit && (can_blind_draw_from_market(state) || actions.is_empty()) {
        actions.push(GameAction::DraftMarketCard { card_id: None });
    }
    actions
}

pub(super) fn apply_draft_market_action(
    state: &mut GameState,
    resume: ExhaustionResume,
    card_id: Option<CardId>,
) -> Result<(), EngineError> {
    if let Some(cid) = card_id {
        let Some(mpos) = state.market_cards.iter().position(|&c| c == cid) else {
            return Err(EngineError::IllegalTarget("card not in open market"));
        };
        state.market_cards.remove(mpos);
        let a_idx = state.active_player_index as usize;
        state.players[a_idx].hand.push(cid);
        state.telemetry.market_drafts += 1;
        state.market_blind_streak = 0;
        if refill_market_if_available(state) {
            return Ok(());
        }
        finish_or_trim_hand(state, resume);
        Ok(())
    } else {
        if !state.market_cards.is_empty() && !can_blind_draw_from_market(state) {
            return Err(EngineError::IllegalTarget(
                "draw pile empty; must draft from open market",
            ));
        }
        state.market_blind_streak = state.market_blind_streak.saturating_add(1);
        state.telemetry.market_blind_draws += 1;
        if reshuffle_discard_if_needed(state) {
            return Ok(());
        }
        if !state.draw_pile.is_empty() {
            let drawn = state.draw_pile.remove(0);
            let a_idx = state.active_player_index as usize;
            state.players[a_idx].hand.push(drawn);
            if conveyor_and_refill_market(state) {
                return Ok(());
            }
            finish_or_trim_hand(state, resume);
            return Ok(());
        }
        draw_card_for_active_or_exhaust(state, resume);
        Ok(())
    }
}

pub(super) fn apply_creativity_market_action(
    state: &mut GameState,
    a_idx: usize,
    hand_card_id: CardId,
    market_card_id: CardId,
    is_greed_bonus: bool,
) -> Result<(), EngineError> {
    if state.ruleset.creativity_mode != CreativityMode::BoardOrMarket {
        return Err(EngineError::InvalidAction(
            "creativity market swap not enabled",
        ));
    }
    let Some(hpos) = state.players[a_idx]
        .hand
        .iter()
        .position(|&c| c == hand_card_id)
    else {
        return Err(EngineError::IllegalTarget("hand card missing"));
    };
    let Some(mpos) = state.market_cards.iter().position(|&c| c == market_card_id) else {
        return Err(EngineError::IllegalTarget("market card missing"));
    };
    state.players[a_idx].hand[hpos] = market_card_id;
    state.market_cards[mpos] = hand_card_id;
    state.market_blind_streak = 0;
    let swapped_powers = state.card(hand_card_id).powers;
    state.telemetry.hand_cards_played[swapped_powers[0].index()] += 1;
    state.telemetry.hand_cards_played[swapped_powers[1].index()] += 1;
    state.telemetry.creativity_market_swaps += 1;
    finish_after_power(state, is_greed_bonus);
    Ok(())
}
