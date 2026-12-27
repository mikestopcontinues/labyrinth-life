use super::board_powers::{board_valid, board_valid_overlay, is_valid_modifiable_target};
use super::placement::sort_coords_by_explorer_proximity;
use super::powers::finish_after_power;
use super::sanctuary::{apply_sanctuary_action, push_sanctuary_actions};
use super::turn_flow::draw_card_for_active_or_exhaust;
use super::{get_inhabited_coords, get_modifiable_coords, remove_card_from_board};
use crate::graph::{
    BoardOverlay2, card_outer_portal_mask, compute_neighbor_portal_mask, rotate_portal_mask,
};
use crate::hex::ALL_EDGES;
use crate::types::{
    ConnectivityMode, CreativityMode, EngineError, ExhaustionResume, GameAction, GameState,
    KnowHowMode, PlayerState,
};

pub(super) fn push_creativity_actions(
    state: &GameState,
    active: &PlayerState,
    actions: &mut Vec<GameAction>,
    limit: usize,
) {
    if state.ruleset.creativity_mode == CreativityMode::BoardOrMarket
        && !state.market_cards.is_empty()
    {
        'mkt: for &hand_card_id in &active.hand {
            for &market_card_id in &state.market_cards {
                actions.push(GameAction::PowerCreativityMarket {
                    hand_card_id,
                    market_card_id,
                });
                if actions.len() >= limit {
                    break 'mkt;
                }
            }
        }
    }
    let touched_only = state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly;
    let playmat_radius = state.ruleset.effective_playmat_spec();
    let mut uninhabited = get_modifiable_coords(state);
    sort_coords_by_explorer_proximity(state, &mut uninhabited);
    let nbr_masks: Vec<u8> = uninhabited
        .iter()
        .map(|&target| {
            compute_neighbor_portal_mask(&state.board, &state.cards, target, playmat_radius)
        })
        .collect();
    let hand_len = active.hand.len();
    for (h_idx, &hand_card_id) in active.hand.iter().enumerate() {
        let rem = limit.saturating_sub(actions.len());
        if rem == 0 {
            break;
        }
        let card_cap = if limit == usize::MAX {
            usize::MAX
        } else {
            actions.len() + rem.div_ceil((hand_len - h_idx).max(1))
        };
        let local_mask = card_outer_portal_mask(&state.cards, hand_card_id);
        'card_creat: for (&target, &nbr_mask) in uninhabited.iter().zip(nbr_masks.iter()) {
            for rotation in ALL_EDGES {
                let pre_ok = (rotate_portal_mask(local_mask, rotation) & nbr_mask) != 0;
                let valid = if !pre_ok {
                    false
                } else if touched_only {
                    true
                } else {
                    board_valid_overlay(
                        state,
                        &state.board,
                        &[target],
                        BoardOverlay2::single_placed(target, hand_card_id, rotation),
                    )
                };
                if valid {
                    actions.push(GameAction::PowerCreativity {
                        hand_card_id,
                        target,
                        rotation,
                    });
                    if actions.len() >= card_cap {
                        break 'card_creat;
                    }
                }
            }
        }
    }
}

pub(super) fn apply_creativity(
    state: &mut GameState,
    a_idx: usize,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    if let GameAction::PowerCreativityMarket {
        hand_card_id,
        market_card_id,
    } = action
    {
        return super::market::apply_creativity_market_action(
            state,
            a_idx,
            hand_card_id,
            market_card_id,
            is_greed_bonus,
        );
    }
    let GameAction::PowerCreativity {
        hand_card_id,
        target,
        rotation,
    } = action
    else {
        return Err(EngineError::InvalidAction("expected PowerCreativity"));
    };
    if rotation >= 6 {
        return Err(EngineError::InvalidAction("invalid rotation"));
    }
    let inhabited = get_inhabited_coords(state);
    if !is_valid_modifiable_target(state, target, &inhabited) {
        return Err(EngineError::IllegalTarget("invalid creativity target"));
    }
    let Some(hpos) = state.players[a_idx]
        .hand
        .iter()
        .position(|&c| c == hand_card_id)
    else {
        return Err(EngineError::IllegalTarget("hand card missing"));
    };
    let Some(old_board_card) = state.board.get(&target).map(|p| p.card_id) else {
        return Err(EngineError::IllegalTarget("missing creativity card"));
    };
    if !board_valid_overlay(
        state,
        &state.board,
        &[target],
        BoardOverlay2::single_placed(target, hand_card_id, rotation),
    ) {
        return Err(EngineError::IllegalPlacement(
            "creativity breaks connectivity",
        ));
    }
    if let Some(entry) = state.board.get_mut(&target) {
        entry.card_id = hand_card_id;
        entry.rotation = rotation;
    }
    state.players[a_idx].hand.remove(hpos);
    let swapped_powers = state.card(hand_card_id).powers;
    state.telemetry.hand_cards_played[swapped_powers[0].index()] += 1;
    state.telemetry.hand_cards_played[swapped_powers[1].index()] += 1;
    state.players[a_idx].hand.push(old_board_card);
    finish_after_power(state, is_greed_bonus);
    Ok(())
}

pub(super) fn push_know_how_actions(
    state: &GameState,
    active: &PlayerState,
    actions: &mut Vec<GameAction>,
    limit: usize,
) {
    if state.ruleset.know_how_mode == KnowHowMode::Sanctuary {
        push_sanctuary_actions(state, active.explorer.is_some(), actions, limit);
        return;
    }
    let mut modifiable = get_modifiable_coords(state);
    sort_coords_by_explorer_proximity(state, &mut modifiable);
    for coord in modifiable {
        let Some(placed) = state.board.get(&coord) else {
            continue;
        };
        let valid = if placed.has_under_stack() {
            let mut nb = state.board.clone();
            remove_card_from_board(&mut nb, coord);
            board_valid(state, &nb, &[coord])
        } else {
            board_valid_overlay(
                state,
                &state.board,
                &[coord],
                BoardOverlay2::single_removed(coord),
            )
        };
        if valid {
            actions.push(GameAction::PowerKnowHow { coord });
            if actions.len() >= limit {
                return;
            }
        }
    }
}

pub(super) fn apply_know_how(
    state: &mut GameState,
    a_idx: usize,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    if state.ruleset.know_how_mode == KnowHowMode::Sanctuary {
        return apply_sanctuary_action(state, a_idx, is_greed_bonus, action);
    }
    let GameAction::PowerKnowHow { coord } = action else {
        return Err(EngineError::InvalidAction("expected PowerKnowHow"));
    };
    let inhabited = get_inhabited_coords(state);
    if !is_valid_modifiable_target(state, coord, &inhabited) {
        return Err(EngineError::IllegalTarget("invalid know-how target"));
    }
    let Some(placed) = state.board.get(&coord) else {
        return Err(EngineError::IllegalTarget("missing know-how card"));
    };
    let removed_id = if placed.has_under_stack() {
        let mut nb = state.board.clone();
        let Some(rem) = remove_card_from_board(&mut nb, coord) else {
            return Err(EngineError::IllegalTarget("missing know-how card"));
        };
        if !board_valid(state, &nb, &[coord]) {
            return Err(EngineError::IllegalPlacement(
                "know-how breaks connectivity",
            ));
        }
        state.board = nb;
        rem
    } else {
        if !board_valid_overlay(
            state,
            &state.board,
            &[coord],
            BoardOverlay2::single_removed(coord),
        ) {
            return Err(EngineError::IllegalPlacement(
                "know-how breaks connectivity",
            ));
        }
        let Some(rem) = remove_card_from_board(&mut state.board, coord) else {
            return Err(EngineError::IllegalTarget("missing know-how card"));
        };
        rem
    };
    state.discard_pile.push(removed_id);
    if state.ruleset.know_how_mode == KnowHowMode::RemoveAndDraw {
        // Respect the 3-card hand cap: draw 1 bonus card now, and trim back to 3 after
        // the normal end-of-turn / post-play draw!
        state.pending_hand_trim = true;
        draw_card_for_active_or_exhaust(state, ExhaustionResume::PhilosophyDraw { is_greed_bonus });
    } else {
        finish_after_power(state, is_greed_bonus);
    }
    Ok(())
}
