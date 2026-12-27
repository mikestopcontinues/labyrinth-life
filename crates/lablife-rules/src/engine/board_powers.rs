use super::placement::sort_coords_by_explorer_proximity;
use super::powers::finish_after_power;
use super::sanctuary::{apply_sanctuary_action, push_sanctuary_actions};
use super::turn_flow::draw_card_for_active_or_exhaust;
use super::{
    get_inhabited_coords, get_modifiable_coords, is_coord_in_scope, is_coord_perimeter_shielded,
    place_card_in_board, remove_card_from_board, update_max_board,
};
use crate::graph::{
    card_outer_portal_mask, compute_neighbor_portal_mask, get_candidate_placement_coords,
    is_board_connectivity_valid, neighbor_outer_portal_mask, neighbor_outer_portal_mask_with_peer,
    rotate_portal_mask,
};
use crate::hex::ALL_EDGES;
use crate::types::{
    BoardMap, ConnectivityMode, CreativityMode, DevianceMode, EngineError, ExhaustionResume,
    GameAction, GameState, HexCoord, KnowHowMode, PlayerState,
};
use std::collections::HashSet;

#[inline]
fn is_valid_modifiable_target(
    state: &GameState,
    coord: HexCoord,
    inhabited: &HashSet<HexCoord>,
) -> bool {
    state.board.contains_key(&coord)
        && !inhabited.contains(&coord)
        && !is_coord_perimeter_shielded(state, coord)
        && is_coord_in_scope(state, coord, state.ruleset.board_modify_scope, inhabited)
}

#[inline]
fn board_valid(state: &GameState, board: &BoardMap, touched: &[HexCoord]) -> bool {
    is_board_connectivity_valid(
        board,
        &state.cards,
        touched,
        state.ruleset.connectivity_mode,
        state.ruleset.effective_playmat_spec(),
    )
}

pub(super) fn push_logic_actions(state: &GameState, actions: &mut Vec<GameAction>, limit: usize) {
    let touched_only = state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly;
    let playmat_radius = state.ruleset.effective_playmat_spec();
    let mut modifiable = get_modifiable_coords(state);
    sort_coords_by_explorer_proximity(state, &mut modifiable);
    for coord in modifiable {
        let Some(placed) = state.board.get(&coord) else {
            continue;
        };
        let nbr_mask =
            compute_neighbor_portal_mask(&state.board, &state.cards, coord, playmat_radius);
        let local_mask = card_outer_portal_mask(&state.cards, placed.card_id);
        for rotation in ALL_EDGES {
            if rotation == placed.rotation {
                continue;
            }
            let pre_ok = (rotate_portal_mask(local_mask, rotation) & nbr_mask) != 0;
            let valid = if !pre_ok {
                false
            } else if touched_only {
                true
            } else {
                let mut nb = state.board.clone();
                if let Some(entry) = nb.get_mut(&coord) {
                    entry.rotation = rotation;
                }
                board_valid(state, &nb, &[coord])
            };
            if valid {
                actions.push(GameAction::PowerLogic { coord, rotation });
                if actions.len() >= limit {
                    return;
                }
            }
        }
    }
}

pub(super) fn apply_logic(
    state: &mut GameState,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::PowerLogic { coord, rotation } = action else {
        return Err(EngineError::InvalidAction("expected PowerLogic"));
    };
    if rotation >= 6 {
        return Err(EngineError::InvalidAction("invalid rotation"));
    }
    let inhabited = get_inhabited_coords(state);
    let Some(placed) = state.board.get(&coord) else {
        return Err(EngineError::IllegalTarget("missing logic card"));
    };
    if placed.rotation == rotation || !is_valid_modifiable_target(state, coord, &inhabited) {
        return Err(EngineError::IllegalTarget("invalid logic target"));
    }
    let mut nb = state.board.clone();
    let Some(entry) = nb.get_mut(&coord) else {
        return Err(EngineError::IllegalTarget("missing logic card"));
    };
    entry.rotation = rotation;
    if !board_valid(state, &nb, &[coord]) {
        return Err(EngineError::IllegalPlacement("logic breaks connectivity"));
    }
    state.board = nb;
    finish_after_power(state, is_greed_bonus);
    Ok(())
}

pub(super) fn push_brawn_actions(state: &GameState, actions: &mut Vec<GameAction>, limit: usize) {
    let touched_only = state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly;
    let playmat_radius = state.ruleset.effective_playmat_spec();
    let effective_radius = state.ruleset.effective_board_radius();
    let mut uninhabited = get_modifiable_coords(state);
    sort_coords_by_explorer_proximity(state, &mut uninhabited);
    let inhabited = get_inhabited_coords(state);
    for from in uninhabited {
        let Some(from_placed) = state.board.get(&from) else {
            continue;
        };
        let has_under = from_placed.has_under_stack();
        let mut without = state.board.clone();
        let Some(removed_id) = remove_card_from_board(&mut without, from) else {
            continue;
        };
        let (mut coords, is_sky) =
            get_candidate_placement_coords(&without, &inhabited, effective_radius);
        if is_sky {
            coords.retain(|&c| !is_coord_perimeter_shielded(state, c));
        }
        sort_coords_by_explorer_proximity(state, &mut coords);
        let local_mask = card_outer_portal_mask(&state.cards, removed_id);
        for to in coords {
            if to == from {
                continue;
            }
            let nbr_mask = if touched_only && !has_under {
                neighbor_outer_portal_mask(
                    &state.board,
                    &state.cards,
                    to,
                    Some(from),
                    playmat_radius,
                )
            } else {
                0
            };
            for rotation in ALL_EDGES {
                let valid = if touched_only && !has_under {
                    (rotate_portal_mask(local_mask, rotation) & nbr_mask) != 0
                } else {
                    let mut nb = without.clone();
                    place_card_in_board(
                        &mut nb,
                        removed_id,
                        to,
                        rotation,
                        is_sky,
                        state.ruleset.placement_overflow_mode,
                    );
                    let touched = if without.contains_key(&from) {
                        vec![from, to]
                    } else {
                        vec![to]
                    };
                    board_valid(state, &nb, &touched)
                };
                if valid {
                    actions.push(GameAction::PowerBrawn { from, to, rotation });
                    if actions.len() >= limit {
                        return;
                    }
                }
            }
        }
    }
}

pub(super) fn apply_brawn(
    state: &mut GameState,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::PowerBrawn { from, to, rotation } = action else {
        return Err(EngineError::InvalidAction("expected PowerBrawn"));
    };
    if rotation >= 6 {
        return Err(EngineError::InvalidAction("invalid rotation"));
    }
    let inhabited = get_inhabited_coords(state);
    if from == to || !is_valid_modifiable_target(state, from, &inhabited) {
        return Err(EngineError::IllegalTarget("invalid brawn target"));
    }
    let effective_radius = state.ruleset.effective_board_radius();
    let mut without = state.board.clone();
    let Some(removed_id) = remove_card_from_board(&mut without, from) else {
        return Err(EngineError::IllegalTarget("missing brawn card"));
    };
    let (coords, is_sky) = get_candidate_placement_coords(&without, &inhabited, effective_radius);
    if !coords.contains(&to) || (is_sky && is_coord_perimeter_shielded(state, to)) {
        return Err(EngineError::IllegalPlacement("invalid brawn destination"));
    }
    let mut nb = without.clone();
    let disc = place_card_in_board(
        &mut nb,
        removed_id,
        to,
        rotation,
        is_sky,
        state.ruleset.placement_overflow_mode,
    );
    let touched = if without.contains_key(&from) {
        vec![from, to]
    } else {
        vec![to]
    };
    if !board_valid(state, &nb, &touched) {
        return Err(EngineError::IllegalPlacement("brawn breaks connectivity"));
    }
    state.board = nb;
    if let Some(d) = disc {
        state.discard_pile.push(d);
    }
    update_max_board(state);
    finish_after_power(state, is_greed_bonus);
    Ok(())
}

pub(super) fn push_deviance_actions(
    state: &GameState,
    active: &PlayerState,
    actions: &mut Vec<GameAction>,
    limit: usize,
) {
    if state.ruleset.deviance_mode == DevianceMode::Sanctuary {
        push_sanctuary_actions(state, active.explorer.is_some(), actions, limit);
        return;
    }
    let touched_only = state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly;
    let playmat_radius = state.ruleset.effective_playmat_spec();
    let mut uninhabited = get_modifiable_coords(state);
    sort_coords_by_explorer_proximity(state, &mut uninhabited);
    for (i, &ca) in uninhabited.iter().enumerate() {
        let Some(pa) = state.board.get(&ca) else {
            continue;
        };
        for &cb in &uninhabited[(i + 1)..] {
            let Some(pb) = state.board.get(&cb) else {
                continue;
            };
            let (base_a, links_a, len_a) = neighbor_outer_portal_mask_with_peer(
                &state.board,
                &state.cards,
                ca,
                cb,
                playmat_radius,
            );
            let (base_b, links_b, len_b) = neighbor_outer_portal_mask_with_peer(
                &state.board,
                &state.cards,
                cb,
                ca,
                playmat_radius,
            );
            let local_pb = card_outer_portal_mask(&state.cards, pb.card_id);
            let local_pa = card_outer_portal_mask(&state.cards, pa.card_id);
            for rot_a in ALL_EDGES {
                let ma = rotate_portal_mask(local_pb, rot_a);
                let a_ok_base = (ma & base_a) != 0;
                for rot_b in ALL_EDGES {
                    let mb = rotate_portal_mask(local_pa, rot_b);
                    let a_ok = a_ok_base
                        || links_a[..len_a]
                            .iter()
                            .any(|&(ea, tb)| ((ma >> ea) & 1) != 0 && ((mb >> tb) & 1) != 0);
                    let pre_ok = a_ok
                        && ((mb & base_b) != 0
                            || links_b[..len_b]
                                .iter()
                                .any(|&(eb, ta)| ((mb >> eb) & 1) != 0 && ((ma >> ta) & 1) != 0));
                    let valid = if !pre_ok {
                        false
                    } else if touched_only {
                        true
                    } else {
                        let mut nb = state.board.clone();
                        if let Some(ea) = nb.get_mut(&ca) {
                            ea.card_id = pb.card_id;
                            ea.rotation = rot_a;
                        }
                        if let Some(eb) = nb.get_mut(&cb) {
                            eb.card_id = pa.card_id;
                            eb.rotation = rot_b;
                        }
                        board_valid(state, &nb, &[ca, cb])
                    };
                    if valid {
                        actions.push(GameAction::PowerDeviance {
                            coord_a: ca,
                            coord_b: cb,
                            rotation_a: rot_a,
                            rotation_b: rot_b,
                        });
                        if actions.len() >= limit {
                            return;
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn apply_deviance(
    state: &mut GameState,
    a_idx: usize,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    if state.ruleset.deviance_mode == DevianceMode::Sanctuary {
        return apply_sanctuary_action(state, a_idx, is_greed_bonus, action);
    }
    let GameAction::PowerDeviance {
        coord_a,
        coord_b,
        rotation_a,
        rotation_b,
    } = action
    else {
        return Err(EngineError::InvalidAction("expected PowerDeviance"));
    };
    if rotation_a >= 6 || rotation_b >= 6 {
        return Err(EngineError::InvalidAction("invalid rotation"));
    }
    let inhabited = get_inhabited_coords(state);
    if coord_a == coord_b
        || !is_valid_modifiable_target(state, coord_a, &inhabited)
        || !is_valid_modifiable_target(state, coord_b, &inhabited)
    {
        return Err(EngineError::IllegalTarget("invalid deviance targets"));
    }
    let Some(cid_a) = state.board.get(&coord_a).map(|p| p.card_id) else {
        return Err(EngineError::IllegalTarget("missing deviance card a"));
    };
    let Some(cid_b) = state.board.get(&coord_b).map(|p| p.card_id) else {
        return Err(EngineError::IllegalTarget("missing deviance card b"));
    };
    let mut nb = state.board.clone();
    if let Some(ea) = nb.get_mut(&coord_a) {
        ea.card_id = cid_b;
        ea.rotation = rotation_a;
    }
    if let Some(eb) = nb.get_mut(&coord_b) {
        eb.card_id = cid_a;
        eb.rotation = rotation_b;
    }
    if !board_valid(state, &nb, &[coord_a, coord_b]) {
        return Err(EngineError::IllegalPlacement(
            "deviance breaks connectivity",
        ));
    }
    state.board = nb;
    finish_after_power(state, is_greed_bonus);
    Ok(())
}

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
                    let mut nb = state.board.clone();
                    if let Some(entry) = nb.get_mut(&target) {
                        entry.card_id = hand_card_id;
                        entry.rotation = rotation;
                    }
                    board_valid(state, &nb, &[target])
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
    let mut nb = state.board.clone();
    let Some(entry) = nb.get_mut(&target) else {
        return Err(EngineError::IllegalTarget("missing creativity card"));
    };
    entry.card_id = hand_card_id;
    entry.rotation = rotation;
    if !board_valid(state, &nb, &[target]) {
        return Err(EngineError::IllegalPlacement(
            "creativity breaks connectivity",
        ));
    }
    state.board = nb;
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
        let mut nb = state.board.clone();
        remove_card_from_board(&mut nb, coord);
        if board_valid(state, &nb, &[coord]) {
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
    let mut nb = state.board.clone();
    let Some(removed_id) = remove_card_from_board(&mut nb, coord) else {
        return Err(EngineError::IllegalTarget("missing know-how card"));
    };
    if !board_valid(state, &nb, &[coord]) {
        return Err(EngineError::IllegalPlacement(
            "know-how breaks connectivity",
        ));
    }
    state.board = nb;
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
