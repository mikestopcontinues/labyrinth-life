use super::board_powers::{board_valid_overlay, is_valid_modifiable_target};
use super::placement::sort_coords_by_explorer_proximity;
use super::powers::finish_after_power;
use super::sanctuary::{apply_sanctuary_action, push_sanctuary_actions};
use super::{
    get_inhabited_coords, get_modifiable_coords, public_viewer_mask, remove_card_from_board,
};
use crate::graph::{
    BoardOverlay2, card_outer_portal_mask, compute_neighbor_portal_mask, rotate_portal_mask,
};
use crate::hex::ALL_EDGES;
use crate::types::{DefenseSlot, EngineError, GameAction, GameState, PlayerState};

pub(super) fn push_creativity_actions(
    state: &GameState,
    active: &PlayerState,
    actions: &mut Vec<GameAction>,
    limit: usize,
) {
    let playmat_radius = state.effective_playmat_spec();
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
                if (rotate_portal_mask(local_mask, rotation) & nbr_mask) != 0 {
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
    if !state.players[a_idx].hand.contains(&hand_card_id) {
        return Err(EngineError::IllegalTarget("hand card missing"));
    }
    let Some(old_board_card) = state.board.get(&target).map(|p| p.card_id) else {
        return Err(EngineError::IllegalTarget("missing creativity card"));
    };
    if !board_valid_overlay(
        state,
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
    let _ = state.players[a_idx].remove_hand_card(hand_card_id);
    let swapped_powers = state.card(hand_card_id).powers;
    state.telemetry.hand_cards_played[swapped_powers[0].index()] += 1;
    state.telemetry.hand_cards_played[swapped_powers[1].index()] += 1;
    // The card taken from the face-up board is known to every player.
    let public_mask = public_viewer_mask(state.players.len());
    state.players[a_idx].push_hand_card(old_board_card, public_mask);
    finish_after_power(state, is_greed_bonus);
    Ok(())
}

pub(super) fn push_know_how_actions(
    state: &GameState,
    active: &PlayerState,
    actions: &mut Vec<GameAction>,
    limit: usize,
) {
    if matches!(state.ruleset.defense, DefenseSlot::KnowHow { .. }) {
        push_sanctuary_actions(state, active.explorer.is_some(), actions, limit);
        return;
    }
    let mut modifiable = get_modifiable_coords(state);
    sort_coords_by_explorer_proximity(state, &mut modifiable);
    for coord in modifiable {
        if board_valid_overlay(state, &[coord], BoardOverlay2::single_removed(coord)) {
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
    if matches!(state.ruleset.defense, DefenseSlot::KnowHow { .. }) {
        return apply_sanctuary_action(state, a_idx, is_greed_bonus, action);
    }
    let GameAction::PowerKnowHow { coord } = action else {
        return Err(EngineError::InvalidAction("expected PowerKnowHow"));
    };
    let inhabited = get_inhabited_coords(state);
    if !is_valid_modifiable_target(state, coord, &inhabited) {
        return Err(EngineError::IllegalTarget("invalid know-how target"));
    }
    if !board_valid_overlay(state, &[coord], BoardOverlay2::single_removed(coord)) {
        return Err(EngineError::IllegalPlacement(
            "know-how breaks connectivity",
        ));
    }
    let Some(removed_id) = remove_card_from_board(&mut state.board, coord) else {
        return Err(EngineError::IllegalTarget("missing know-how card"));
    };
    state.discard_pile.push(removed_id);
    finish_after_power(state, is_greed_bonus);
    Ok(())
}
