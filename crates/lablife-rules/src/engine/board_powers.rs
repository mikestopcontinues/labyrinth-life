pub(super) use super::board_powers_hand::{
    apply_creativity, apply_know_how, push_creativity_actions, push_know_how_actions,
};

use super::placement::sort_coords_by_explorer_proximity;
use super::powers::finish_after_power;
use super::{
    InhabitedCoords, get_inhabited_coords, get_modifiable_coords, is_coord_shielded,
    place_card_in_board, remove_card_from_board, update_max_board,
};
use crate::graph::{
    BoardOverlay2, BoardOverlayEntry, card_outer_portal_mask, compute_neighbor_portal_mask,
    get_candidate_placement_coords_unsorted_excluding, is_board_connectivity_valid_with_overlay2,
    neighbor_outer_portal_mask, neighbor_outer_portal_mask_with_peer, rotate_portal_mask,
};
use crate::hex::ALL_EDGES;
use crate::types::{EngineError, GameAction, GameState, HexCoord};

#[inline]
pub(super) fn is_valid_modifiable_target(
    state: &GameState,
    coord: HexCoord,
    inhabited: &InhabitedCoords,
) -> bool {
    state.board.contains_key(&coord)
        && !inhabited.contains(coord)
        && !is_coord_shielded(state, coord)
}

#[inline]
pub(super) fn board_valid_overlay(
    state: &GameState,
    touched: &[HexCoord],
    overlay: BoardOverlay2,
) -> bool {
    is_board_connectivity_valid_with_overlay2(
        &state.board,
        &state.cards,
        touched,
        state.effective_playmat_spec(),
        overlay,
    )
}

pub(super) fn push_logic_actions(state: &GameState, actions: &mut Vec<GameAction>, limit: usize) {
    let playmat_radius = state.effective_playmat_spec();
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
            if (rotate_portal_mask(local_mask, rotation) & nbr_mask) != 0 {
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
    let playmat_radius = state.effective_playmat_spec();
    let effective_radius = state.ruleset.effective_board_radius();
    let mut uninhabited = get_modifiable_coords(state);
    sort_coords_by_explorer_proximity(state, &mut uninhabited);
    let inhabited = get_inhabited_coords(state);
    for from in uninhabited {
        let Some(from_placed) = state.board.get(&from) else {
            continue;
        };
        let removed_id = from_placed.card_id;
        let (mut coords, is_sky) = get_candidate_placement_coords_unsorted_excluding(
            &state.board,
            inhabited.as_slice(),
            Some(from),
            effective_radius,
        );
        if is_sky {
            coords.retain(|&c| !is_coord_shielded(state, c));
        }
        sort_coords_by_explorer_proximity(state, &mut coords);
        let local_mask = card_outer_portal_mask(&state.cards, removed_id);
        for to in coords {
            if to == from {
                continue;
            }
            let nbr_mask = neighbor_outer_portal_mask(
                &state.board,
                &state.cards,
                to,
                Some(from),
                playmat_radius,
            );
            for rotation in ALL_EDGES {
                if (rotate_portal_mask(local_mask, rotation) & nbr_mask) != 0 {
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
    let removed_id = from_placed.card_id;
    let effective_radius = state.ruleset.effective_board_radius();
    let (coords, is_sky) = get_candidate_placement_coords_unsorted_excluding(
        &state.board,
        inhabited.as_slice(),
        Some(from),
        effective_radius,
    );
    if !coords.contains(&to) || (is_sky && is_coord_shielded(state, to)) {
        return Err(EngineError::IllegalPlacement("invalid brawn destination"));
    }
    if !board_valid_overlay(
        state,
        &[from, to],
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
    if let Some(d) = place_card_in_board(&mut state.board, removed_id, to, rotation, is_sky) {
        state.discard_pile.push(d);
    }
    update_max_board(state);
    finish_after_power(state, is_greed_bonus);
    Ok(())
}

pub(super) fn push_deviance_actions(
    state: &GameState,
    actions: &mut Vec<GameAction>,
    limit: usize,
) {
    let playmat_radius = state.effective_playmat_spec();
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
                    if pre_ok {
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
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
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
