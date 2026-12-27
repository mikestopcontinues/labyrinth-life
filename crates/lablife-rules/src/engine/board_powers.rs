pub(super) use super::board_powers_hand::{
    apply_creativity, apply_know_how, push_creativity_actions, push_know_how_actions,
};

use super::placement::sort_coords_by_explorer_proximity;
use super::powers::finish_after_power;
use super::sanctuary::{apply_sanctuary_action, push_sanctuary_actions};
use super::{
    get_inhabited_coords, get_modifiable_coords, is_coord_in_scope, is_coord_perimeter_shielded,
    place_card_in_board, remove_card_from_board, update_max_board, InhabitedCoords,
};
use crate::graph::{
    card_outer_portal_mask, compute_neighbor_portal_mask, get_candidate_placement_coords_unsorted,
    get_candidate_placement_coords_unsorted_excluding, is_board_connectivity_valid,
    is_board_connectivity_valid_with_overlay2, neighbor_outer_portal_mask,
    neighbor_outer_portal_mask_with_peer, rotate_portal_mask, BoardOverlay2, BoardOverlayEntry,
};
use crate::hex::ALL_EDGES;
use crate::types::{
    BoardMap, ConnectivityMode, DevianceMode, EngineError, GameAction, GameState, HexCoord,
    PlayerState,
};

#[inline]
pub(super) fn is_valid_modifiable_target(
    state: &GameState,
    coord: HexCoord,
    inhabited: &InhabitedCoords,
) -> bool {
    state.board.contains_key(&coord)
        && !inhabited.contains(coord)
        && !is_coord_perimeter_shielded(state, coord)
        && is_coord_in_scope(state, coord, state.ruleset.board_modify_scope, inhabited)
}

#[inline]
pub(super) fn board_valid(state: &GameState, board: &BoardMap, touched: &[HexCoord]) -> bool {
    is_board_connectivity_valid(
        board,
        &state.cards,
        touched,
        state.ruleset.connectivity_mode,
        state.ruleset.effective_playmat_spec(),
    )
}

#[inline]
pub(super) fn board_valid_overlay(
    state: &GameState,
    board: &BoardMap,
    touched: &[HexCoord],
    overlay: BoardOverlay2,
) -> bool {
    is_board_connectivity_valid_with_overlay2(
        board,
        &state.cards,
        touched,
        state.ruleset.connectivity_mode,
        state.ruleset.effective_playmat_spec(),
        overlay,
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
                board_valid_overlay(
                    state,
                    &state.board,
                    &[coord],
                    BoardOverlay2::single_placed(coord, placed.card_id, rotation),
                )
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
    let card_id = placed.card_id;
    if placed.rotation == rotation || !is_valid_modifiable_target(state, coord, &inhabited) {
        return Err(EngineError::IllegalTarget("invalid logic target"));
    }
    if !board_valid_overlay(
        state,
        &state.board,
        &[coord],
        BoardOverlay2::single_placed(coord, card_id, rotation),
    ) {
        return Err(EngineError::IllegalPlacement("logic breaks connectivity"));
    }
    if let Some(entry) = state.board.get_mut(&coord) {
        entry.rotation = rotation;
    }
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
        let removed_id = from_placed.card_id;
        let under_board = if has_under {
            let mut without = state.board.clone();
            remove_card_from_board(&mut without, from);
            Some(without)
        } else {
            None
        };
        let (mut coords, is_sky) = if let Some(ref without) = under_board {
            get_candidate_placement_coords_unsorted(without, inhabited.as_slice(), effective_radius)
        } else {
            get_candidate_placement_coords_unsorted_excluding(
                &state.board,
                inhabited.as_slice(),
                Some(from),
                effective_radius,
            )
        };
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
            let touched_buf = [from, to];
            for rotation in ALL_EDGES {
                let valid = if touched_only && !has_under {
                    (rotate_portal_mask(local_mask, rotation) & nbr_mask) != 0
                } else if let Some(ref without) = under_board {
                    let touched: &[HexCoord] = if without.contains_key(&from) {
                        &touched_buf
                    } else {
                        &touched_buf[1..2]
                    };
                    board_valid_overlay(
                        state,
                        without,
                        touched,
                        BoardOverlay2::single_placed(to, removed_id, rotation),
                    )
                } else {
                    board_valid_overlay(
                        state,
                        &state.board,
                        &touched_buf[1..2],
                        BoardOverlay2::Two(
                            BoardOverlayEntry::Removed { coord: from },
                            BoardOverlayEntry::Placed {
                                coord: to,
                                card_id: removed_id,
                                rotation,
                            },
                        ),
                    )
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
    let Some(from_placed) = state.board.get(&from) else {
        return Err(EngineError::IllegalTarget("missing brawn card"));
    };
    let has_under = from_placed.has_under_stack();
    let removed_id = from_placed.card_id;
    let effective_radius = state.ruleset.effective_board_radius();
    let disc = if has_under {
        let mut without = state.board.clone();
        let Some(popped_id) = remove_card_from_board(&mut without, from) else {
            return Err(EngineError::IllegalTarget("missing brawn card"));
        };
        let (coords, is_sky) = get_candidate_placement_coords_unsorted(
            &without,
            inhabited.as_slice(),
            effective_radius,
        );
        if !coords.contains(&to) || (is_sky && is_coord_perimeter_shielded(state, to)) {
            return Err(EngineError::IllegalPlacement("invalid brawn destination"));
        }
        let touched_buf = [from, to];
        let touched: &[HexCoord] = if without.contains_key(&from) {
            &touched_buf
        } else {
            &touched_buf[1..2]
        };
        if !board_valid_overlay(
            state,
            &without,
            touched,
            BoardOverlay2::single_placed(to, popped_id, rotation),
        ) {
            return Err(EngineError::IllegalPlacement("brawn breaks connectivity"));
        }
        let d = place_card_in_board(
            &mut without,
            popped_id,
            to,
            rotation,
            is_sky,
            state.ruleset.placement_overflow_mode,
        );
        state.board = without;
        d
    } else {
        let (coords, is_sky) = get_candidate_placement_coords_unsorted_excluding(
            &state.board,
            inhabited.as_slice(),
            Some(from),
            effective_radius,
        );
        if !coords.contains(&to) || (is_sky && is_coord_perimeter_shielded(state, to)) {
            return Err(EngineError::IllegalPlacement("invalid brawn destination"));
        }
        if !board_valid_overlay(
            state,
            &state.board,
            &[to],
            BoardOverlay2::Two(
                BoardOverlayEntry::Removed { coord: from },
                BoardOverlayEntry::Placed {
                    coord: to,
                    card_id: removed_id,
                    rotation,
                },
            ),
        ) {
            return Err(EngineError::IllegalPlacement("brawn breaks connectivity"));
        }
        remove_card_from_board(&mut state.board, from);
        place_card_in_board(
            &mut state.board,
            removed_id,
            to,
            rotation,
            is_sky,
            state.ruleset.placement_overflow_mode,
        )
    };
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
                        board_valid_overlay(
                            state,
                            &state.board,
                            &[ca, cb],
                            BoardOverlay2::Two(
                                BoardOverlayEntry::Placed {
                                    coord: ca,
                                    card_id: pb.card_id,
                                    rotation: rot_a,
                                },
                                BoardOverlayEntry::Placed {
                                    coord: cb,
                                    card_id: pa.card_id,
                                    rotation: rot_b,
                                },
                            ),
                        )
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
    if !board_valid_overlay(
        state,
        &state.board,
        &[coord_a, coord_b],
        BoardOverlay2::Two(
            BoardOverlayEntry::Placed {
                coord: coord_a,
                card_id: cid_b,
                rotation: rotation_a,
            },
            BoardOverlayEntry::Placed {
                coord: coord_b,
                card_id: cid_a,
                rotation: rotation_b,
            },
        ),
    ) {
        return Err(EngineError::IllegalPlacement(
            "deviance breaks connectivity",
        ));
    }
    if let Some(ea) = state.board.get_mut(&coord_a) {
        ea.card_id = cid_b;
        ea.rotation = rotation_a;
    }
    if let Some(eb) = state.board.get_mut(&coord_b) {
        eb.card_id = cid_a;
        eb.rotation = rotation_b;
    }
    finish_after_power(state, is_greed_bonus);
    Ok(())
}
