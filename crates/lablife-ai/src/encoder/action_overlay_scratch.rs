use super::action_ext::has_imminent_turn_end_hook;
use crate::heuristic::OutlookMemo;
use lablife_rules::engine::{board_has_k_disjoint_open_frontier_pairs, has_any_placement_for_hand};
use lablife_rules::graph::{StealthDestination, card_outer_portal_mask};
use lablife_rules::types::{BoardModifyScope, DeadlockMode, GameState, HexCoord, TurnOrderMode};

pub(super) struct EncodeScratch {
    pub(super) outlook_memo: OutlookMemo,
    pub(super) play_geo_epoch: u32,
    pub(super) play_geo_cache: [(u32, u64, f32, u8); 64],
}

impl EncodeScratch {
    const fn new() -> Self {
        Self {
            outlook_memo: OutlookMemo::new(),
            play_geo_epoch: 1,
            play_geo_cache: [(0, 0, 0.0, 0); 64],
        }
    }
}

thread_local! {
    static ENCODE_SCRATCH: std::cell::RefCell<EncodeScratch> =
        const { std::cell::RefCell::new(EncodeScratch::new()) };
}

pub(super) fn with_encode_scratch<R>(f: impl FnOnce(&mut EncodeScratch) -> R) -> R {
    ENCODE_SCRATCH.with(|cell| f(&mut cell.borrow_mut()))
}

fn next_player_has_any_placement(state: &GameState) -> bool {
    let next_idx = (state.active_player_index as usize + 1) % state.players.len();
    let next_hand = &state.players[next_idx].hand;
    next_hand.is_empty() || has_any_placement_for_hand(state, next_hand)
}

fn next_player_has_open_frontier_pairs(state: &GameState, k: usize) -> bool {
    if state.ruleset.placement_scope != BoardModifyScope::AnyBoard {
        return false;
    }
    let next_idx = (state.active_player_index as usize + 1) % state.players.len();
    let next_hand = &state.players[next_idx].hand;
    next_hand.is_empty()
        || (next_hand
            .iter()
            .any(|&cid| card_outer_portal_mask(&state.cards, cid) != 0)
            && board_has_k_disjoint_open_frontier_pairs(state, k))
}

/// Per-leaf hoisted invariants and lazy O(1) deadlock / Stealth BFS caches shared across all
/// actions encoded for one `GameState` leaf.
pub(super) struct LeafOverlayState {
    end_turn_overlay_blocked: bool,
    turn_end_deadlock_impossible: bool,
    pub(super) play_geo_initialized: bool,
    board_power_safe_cache: Option<bool>,
    non_board_end_turn_safe_cache: Option<bool>,
    stealth_empty_frontier_safe_cache: Option<bool>,
    inh_coords: [HexCoord; 6],
    inh_len: usize,
    pub(super) stealth_shortcuts_cache: Option<Vec<StealthDestination>>,
}

impl LeafOverlayState {
    pub(super) fn new(state: &GameState) -> Self {
        let rs = &state.ruleset;
        let any_ward_expiring = state
            .players
            .iter()
            .any(|p| p.ward_until_turn == state.turn + 1);
        let end_turn_overlay_blocked = has_imminent_turn_end_hook(state)
            || state.sudden_death
            || state.draw_pile.len() < 2
            || any_ward_expiring;
        let turn_end_deadlock_impossible = rs.deadlock_mode != DeadlockMode::DrawTie
            || (rs.turn_order_mode == TurnOrderMode::MoveThenPlay && !rs.mid_stride_play)
            || !state.turn_moved;

        let (mut inh_coords, mut inh_len) = ([HexCoord::ORIGIN; 6], 0usize);
        for p in &state.players {
            if let Some(ex) = p.explorer
                && inh_len < 6
                && !inh_coords[..inh_len].contains(&ex.pos.coord)
            {
                inh_coords[inh_len] = ex.pos.coord;
                inh_len += 1;
            }
        }
        Self {
            end_turn_overlay_blocked,
            turn_end_deadlock_impossible,
            play_geo_initialized: false,
            board_power_safe_cache: None,
            non_board_end_turn_safe_cache: None,
            stealth_empty_frontier_safe_cache: None,
            inh_coords,
            inh_len,
            stealth_shortcuts_cache: None,
        }
    }

    #[inline]
    pub(super) fn is_inhabited(&self, c: HexCoord) -> bool {
        self.inh_coords[..self.inh_len].contains(&c)
    }

    pub(super) fn can_overlay_board_power(&mut self, state: &GameState) -> bool {
        let (blocked, impossible) = (
            self.end_turn_overlay_blocked,
            self.turn_end_deadlock_impossible,
        );
        *self.board_power_safe_cache.get_or_insert_with(|| {
            !blocked && (impossible || next_player_has_open_frontier_pairs(state, 3))
        })
    }

    pub(super) fn can_overlay_non_board_end_turn(&mut self, state: &GameState) -> bool {
        let (blocked, impossible) = (
            self.end_turn_overlay_blocked,
            self.turn_end_deadlock_impossible,
        );
        *self
            .non_board_end_turn_safe_cache
            .get_or_insert_with(|| !blocked && (impossible || next_player_has_any_placement(state)))
    }

    pub(super) fn can_overlay_stealth_end_turn(
        &mut self,
        state: &GameState,
        dest_coord: HexCoord,
        src_coord: HexCoord,
    ) -> bool {
        if self.end_turn_overlay_blocked {
            return false;
        }
        if self.turn_end_deadlock_impossible {
            return true;
        }
        if dest_coord == src_coord {
            return next_player_has_any_placement(state);
        }
        *self
            .stealth_empty_frontier_safe_cache
            .get_or_insert_with(|| next_player_has_open_frontier_pairs(state, 1))
    }
}
