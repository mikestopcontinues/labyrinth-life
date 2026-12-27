use super::scoring::can_invoke_armageddon;
use super::{
    active_goal_power_mask, get_inhabited_coords, get_modifiable_coords, is_coord_in_scope,
    is_coord_in_scope_slice, is_player_sabotage_protected, place_card_in_board,
    remove_card_from_board, InhabitedCoords,
};
use crate::graph::{
    card_outer_portal_mask, compute_neighbor_portal_mask, get_all_board_tiles,
    get_candidate_placement_coords, get_candidate_placement_coords_unsorted, get_stealth_shortcuts,
    get_world_tile_type, has_any_path_connection_at, is_board_connectivity_valid,
    neighbor_outer_portal_mask, neighbor_outer_portal_mask_with_peer, rotate_portal_mask,
    step_explorer, StepOutcome,
};
use crate::hex::{hex_distance, neighbor_coord, ALL_EDGES};
use crate::types::{
    AfterMove, AvatarAbility, BoardModifyScope, ConnectivityMode, DeadlockMode, DeckExhaustionMode,
    DevianceMode, ExhaustionChoice, Facing, GameAction, GamePhase, GameState, HexCoord,
    KnowHowMode, LuckMode, PendingPowerContext, Power, PowerChainMode, PowerSourceKey,
    RulesetConfig, SanctuaryMode, TurnOrderChoice,
};
use labyrinth_deck::{CardId, EdgeIdx};

pub(super) fn can_chain_into_power(
    ruleset: &RulesetConfig,
    pending: &PendingPowerContext,
    next_source: PowerSourceKey,
    next_power: Power,
) -> bool {
    if ruleset.is_power_disabled(next_power) {
        return false;
    }
    if let Some(max_d) = ruleset.max_chain_depth
        && pending.chain_sources.len() >= max_d as usize
    {
        return false;
    }
    match ruleset.power_chain_mode {
        PowerChainMode::NoRepeatSource => !pending.chain_sources.contains(&next_source),
        PowerChainMode::NoRepeatPower => (pending.chain_powers_mask & next_power.bit()) == 0,
        PowerChainMode::MaxDepth => {
            let cap = ruleset.max_chain_depth.unwrap_or(4).min(6) as usize;
            pending.chain_sources.len() < cap
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PlacementSlot {
    pub(super) coord: HexCoord,
    pub(super) rotation: EdgeIdx,
    pub(super) is_skyscraper: bool,
}

#[inline]
fn is_placement_valid_at(
    state: &GameState,
    card_id: CardId,
    coord: HexCoord,
    rotation: EdgeIdx,
    stack_mode: bool,
) -> bool {
    if state.board.is_empty() {
        return coord == HexCoord::ORIGIN;
    }
    let playmat_radius = state.ruleset.effective_playmat_spec();
    // Adding a new card to an EMPTY hex (`!stack_mode`) on a valid board can never isolate
    // or disconnect any existing card — so TouchedOnly, AllCards, and SingleComponent are
    // mathematically identical to O(1) `has_any_path_connection_at`!
    if !stack_mode || state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly {
        has_any_path_connection_at(
            &state.board,
            &state.cards,
            card_id,
            coord,
            rotation,
            None,
            None,
            playmat_radius,
        )
    } else {
        let mut next_board = state.board.clone();
        place_card_in_board(
            &mut next_board,
            card_id,
            coord,
            rotation,
            stack_mode,
            state.ruleset.placement_overflow_mode,
        );
        is_board_connectivity_valid(
            &next_board,
            &state.cards,
            &[coord],
            state.ruleset.connectivity_mode,
            playmat_radius,
        )
    }
}

/// Fast O(1) single-slot placement validator matching `get_legal_placements_for_card` exactly.
pub(super) fn validate_single_placement(
    state: &GameState,
    card_id: CardId,
    coord: HexCoord,
    rotation: EdgeIdx,
    is_setup: bool,
) -> Option<PlacementSlot> {
    if rotation >= 6 {
        return None;
    }
    if state.board.is_empty() {
        return if coord == HexCoord::ORIGIN {
            Some(PlacementSlot {
                coord,
                rotation,
                is_skyscraper: false,
            })
        } else {
            None
        };
    }

    let scope = if is_setup {
        BoardModifyScope::AnyBoard
    } else {
        state.ruleset.placement_scope
    };
    let effective_radius = state.ruleset.effective_board_radius();

    // Fast path: empty frontier hex within radius & scope!
    if !state.board.contains_key(&coord) {
        let in_radius = effective_radius
            .is_none_or(|r| hex_distance(HexCoord::ORIGIN, coord) <= r);
        if in_radius {
            let touches_board = ALL_EDGES
                .iter()
                .any(|&e| state.board.contains_key(&neighbor_coord(coord, e)));
            if touches_board {
                let in_scope = if scope == BoardModifyScope::AnyBoard {
                    true
                } else {
                    let inhabited = get_inhabited_coords(state);
                    is_coord_in_scope(state, coord, scope, &inhabited)
                };
                if in_scope && is_placement_valid_at(state, card_id, coord, rotation, false) {
                    return Some(PlacementSlot {
                        coord,
                        rotation,
                        is_skyscraper: false,
                    });
                }
            }
        }
    }

    // Fast path 2: full bounded Playmat skyscraper (all hexes within radius R are occupied ->
    // 0 empty hexes exist, so no empty-frontier scan is needed!)
    if !is_setup && scope == BoardModifyScope::AnyBoard
        && let Some(rad) = effective_radius {
            let max_hexes = 1usize + 3 * (rad as usize) * (rad as usize + 1);
            if state.board.len() >= max_hexes && state.board.contains_key(&coord) {
                let inhabited = get_inhabited_coords(state);
                if !inhabited.contains(&coord)
                    && !super::is_coord_perimeter_shielded(state, coord)
                    && is_placement_valid_at(state, card_id, coord, rotation, true)
                {
                    return Some(PlacementSlot {
                        coord,
                        rotation,
                        is_skyscraper: true,
                    });
                }
            }
        }

    // Slow path (skyscraper overflow, scoped fallback, or deadlock fallback): exact check
    get_legal_placements_for_card(state, card_id, usize::MAX)
        .into_iter()
        .find(|s| s.coord == coord && s.rotation == rotation)
}

#[inline]
fn sort_coords_by_explorer_proximity(state: &GameState, coords: &mut [HexCoord]) {
    let mut anchors: [HexCoord; 6] = [HexCoord::ORIGIN; 6];
    let mut n_anchors = 0usize;
    if let Some(actor) = super::get_acting_player_index(state)
        && let Some(ex) = state.players[actor as usize].explorer
    {
        anchors[n_anchors] = ex.pos.coord;
        n_anchors += 1;
    }
    for p in &state.players {
        if let Some(ex) = p.explorer
            && n_anchors < 6
            && !anchors[..n_anchors].contains(&ex.pos.coord)
        {
            anchors[n_anchors] = ex.pos.coord;
            n_anchors += 1;
        }
    }
    if n_anchors == 0 {
        coords.sort_unstable();
        return;
    }
    // Precompute `best_dist` ONCE per coord (O(N) instead of O(N log N)) and `sort_unstable`
    // on the strict total order `(best_dist, q, r)` — bit-exact identical to `sort_by_key` with
    // zero driftsort buffer allocation!
    if coords.len() <= 128 {
        let mut keyed = [(0i16, HexCoord::ORIGIN); 128];
        let n = coords.len();
        for (dst, &c) in keyed[..n].iter_mut().zip(coords.iter()) {
            let mut best = i16::MAX;
            for &a in &anchors[..n_anchors] {
                let d = hex_distance(c, a);
                if d < best {
                    best = d;
                }
            }
            *dst = (best, c);
        }
        keyed[..n].sort_unstable_by_key(|&(best, c)| (best, c.q, c.r));
        for (dst, &(_, c)) in coords.iter_mut().zip(keyed[..n].iter()) {
            *dst = c;
        }
    } else {
        let mut keyed: Vec<(i16, HexCoord)> = coords
            .iter()
            .map(|&c| {
                let mut best = i16::MAX;
                for &a in &anchors[..n_anchors] {
                    let d = hex_distance(c, a);
                    if d < best {
                        best = d;
                    }
                }
                (best, c)
            })
            .collect();
        keyed.sort_unstable_by_key(|&(best, c)| (best, c.q, c.r));
        for (dst, (_, c)) in coords.iter_mut().zip(keyed) {
            *dst = c;
        }
    }
}

struct PlacementFrontier {
    inhabited: InhabitedCoords,
    coords: Vec<HexCoord>,
    /// Precomputed 6-bit neighbor outer-portal mask for each coord in `coords` (18x fewer lookups!).
    neighbor_masks: Vec<u8>,
    is_skyscraper: bool,
    scoped_coords: Option<Vec<(HexCoord, u8)>>,
    effective_radius: Option<i16>,
    scope: BoardModifyScope,
}

impl PlacementFrontier {
    fn compute(state: &GameState) -> Self {
        let inhabited = InhabitedCoords::from_state(state);
        let effective_radius = state.ruleset.effective_board_radius();
        let (mut coords, is_skyscraper) = get_candidate_placement_coords_unsorted(
            &state.board,
            inhabited.as_slice(),
            effective_radius,
        );
        sort_coords_by_explorer_proximity(state, &mut coords);
        let playmat_spec = state.ruleset.effective_playmat_spec();
        let neighbor_masks: Vec<u8> = if state.board.is_empty() {
            vec![0x3F; coords.len()]
        } else {
            coords
                .iter()
                .map(|&c| compute_neighbor_portal_mask(&state.board, &state.cards, c, playmat_spec))
                .collect()
        };
        let is_setup = matches!(state.phase, GamePhase::SetupPlace { .. });
        let scope = if is_setup {
            BoardModifyScope::AnyBoard
        } else {
            state.ruleset.placement_scope
        };
        let scoped_coords = if scope != BoardModifyScope::AnyBoard && !state.board.is_empty() {
            Some(
                coords
                    .iter()
                    .copied()
                    .zip(neighbor_masks.iter().copied())
                    .filter(|&(c, _)| {
                        is_coord_in_scope_slice(state, c, scope, inhabited.as_slice())
                    })
                    .collect(),
            )
        } else {
            None
        };
        Self {
            inhabited,
            coords,
            neighbor_masks,
            is_skyscraper,
            scoped_coords,
            effective_radius,
            scope,
        }
    }
}

fn get_legal_placements_for_card_with_frontier(
    state: &GameState,
    frontier: &PlacementFrontier,
    card_id: CardId,
    limit: usize,
) -> Vec<PlacementSlot> {
    let card_mask = card_outer_portal_mask(&state.cards, card_id);
    let board_empty = state.board.is_empty();
    let touched_only = state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly;

    let evaluate_masked =
        |coords: &[HexCoord], masks: &[u8], stack_mode: bool| -> Vec<PlacementSlot> {
            let mut found = Vec::with_capacity(limit.min(coords.len() * 6));
            let fast_bitmask = !stack_mode || touched_only;
            for (&coord, &nmask) in coords.iter().zip(masks.iter()) {
                if !board_empty && fast_bitmask && nmask == 0 {
                    continue;
                }
                for rotation in ALL_EDGES {
                    let ok = if board_empty {
                        coord == HexCoord::ORIGIN
                    } else if fast_bitmask {
                        (rotate_portal_mask(card_mask, rotation) & nmask) != 0
                    } else {
                        is_placement_valid_at(state, card_id, coord, rotation, stack_mode)
                    };
                    if ok {
                        found.push(PlacementSlot {
                            coord,
                            rotation,
                            is_skyscraper: stack_mode,
                        });
                        if found.len() >= limit {
                            return found;
                        }
                    }
                }
            }
            found
        };

    let evaluate_coords = |candidate_coords: &[HexCoord], stack_mode: bool| -> Vec<PlacementSlot> {
        let mut found = Vec::with_capacity(limit.min(candidate_coords.len() * 6));
        for &coord in candidate_coords {
            for rotation in ALL_EDGES {
                if is_placement_valid_at(state, card_id, coord, rotation, stack_mode) {
                    found.push(PlacementSlot {
                        coord,
                        rotation,
                        is_skyscraper: stack_mode,
                    });
                    if found.len() >= limit {
                        return found;
                    }
                }
            }
        }
        found
    };

    if let Some(scoped_pairs) = &frontier.scoped_coords {
        if !scoped_pairs.is_empty() {
            let sc_coords: Vec<HexCoord> = scoped_pairs.iter().map(|&(c, _)| c).collect();
            let sc_masks: Vec<u8> = scoped_pairs.iter().map(|&(_, m)| m).collect();
            let scoped_primary = evaluate_masked(&sc_coords, &sc_masks, frontier.is_skyscraper);
            if !scoped_primary.is_empty() {
                return scoped_primary;
            }
        }
        let scoped_stackable: Vec<HexCoord> = state
            .board
            .keys()
            .copied()
            .filter(|&c| {
                !frontier.inhabited.contains(c)
                    && is_coord_in_scope_slice(state, c, frontier.scope, frontier.inhabited.as_slice())
            })
            .collect();
        if !scoped_stackable.is_empty() {
            let scoped_stacked = evaluate_coords(&scoped_stackable, true);
            if !scoped_stacked.is_empty() {
                return scoped_stacked;
            }
        }
    }

    let primary = evaluate_masked(&frontier.coords, &frontier.neighbor_masks, frontier.is_skyscraper);
    if !primary.is_empty() || frontier.is_skyscraper {
        return primary;
    }

    if frontier.effective_radius.is_some() {
        let stackable: Vec<HexCoord> = state
            .board
            .keys()
            .copied()
            .filter(|&c| !frontier.inhabited.contains(c))
            .collect();
        let stacked = evaluate_coords(&stackable, true);
        if !stacked.is_empty() {
            return stacked;
        }
    }

    if state.ruleset.deadlock_mode == DeadlockMode::FallbackPlace && !frontier.coords.is_empty() {
        let mut reopen = Vec::new();
        for &coord in &frontier.coords {
            for rotation in ALL_EDGES {
                reopen.push(PlacementSlot {
                    coord,
                    rotation,
                    is_skyscraper: false,
                });
                if reopen.len() >= limit {
                    return reopen;
                }
            }
        }
        return reopen;
    }

    Vec::new()
}

pub(super) fn get_legal_placements_for_card(
    state: &GameState,
    card_id: CardId,
    limit: usize,
) -> Vec<PlacementSlot> {
    let frontier = PlacementFrontier::compute(state);
    get_legal_placements_for_card_with_frontier(state, &frontier, card_id, limit)
}

pub(super) fn can_use_avatar_ability(state: &GameState) -> bool {
    if state.turn_used_avatar {
        return false;
    }
    let active = &state.players[state.active_player_index as usize];
    if active.avatar_charges == 0 {
        return false;
    }
    let phase_ok = match &state.phase {
        GamePhase::ChooseTurnOrder => true,
        GamePhase::PlayCard { is_greed_bonus, .. } => !*is_greed_bonus,
        GamePhase::Move(mv) => {
            mv.controller_player_id == state.active_player_index
                && mv.target_player_id == state.active_player_index
                && !matches!(mv.after_move, AfterMove::FinishPower { .. })
                && mv.steps_remaining == crate::types::STEPS_PER_MOVE
        }
        GamePhase::SetupGoal { .. }
        | GamePhase::SetupPlace { .. }
        | GamePhase::SetupExplorer { .. }
        | GamePhase::ChooseVoidGoal { .. }
        | GamePhase::SelectSwappedGoal { .. }
        | GamePhase::ChoosePower { .. }
        | GamePhase::ResolvePower { .. }
        | GamePhase::TrimHand { .. }
        | GamePhase::DrawExhausted { .. }
        | GamePhase::GameOver { .. } => false,
    };
    if !phase_ok {
        return false;
    }
    match active.avatar_ability {
        AvatarAbility::QuickStep => !state.turn_moved,
        AvatarAbility::FreeReorient => active.explorer.is_some(),
        AvatarAbility::CycleHand => !state.draw_pile.is_empty() || !state.discard_pile.is_empty(),
        AvatarAbility::Ward => true,
    }
}

/// Sound sufficient O(1) lower bound returning `true` only when the board has at least `need`
/// (`<= 4`) pairwise-disjoint `(board_card, empty_hex)` frontier pairs where `board_card` is
/// in-radius and has an outer portal facing an in-radius `empty_hex`.
///
/// Greedy assignment has zero false positives (can conservatively return `false` when an earlier
/// card claims a shared empty neighbor), so callers must only rely on `true` as a sufficient proof.
/// Used by action-encoding overlay fast paths: when `need == 3`, any board mutation touching `<= 2`
/// coordinates leaves at least one `(board_card, empty_hex)` open-portal pair untouched, proving
/// `has_any_placement_for_hand(next, next_hand) == true` (and `DeadlockTie` impossible) in O(1)!
#[must_use]
pub fn board_has_k_disjoint_open_frontier_pairs(state: &GameState, need: usize) -> bool {
    debug_assert!(need <= 4, "board_has_k_disjoint_open_frontier_pairs supports need <= 4");
    if need == 0 {
        return true;
    }
    let target = need.min(4);
    let effective_radius = state.ruleset.effective_board_radius();
    let mut used_empty = [HexCoord::ORIGIN; 4];
    let mut found = 0usize;
    for placed in state.board.values() {
        if effective_radius.is_some_and(|r| hex_distance(HexCoord::ORIGIN, placed.coord) > r) {
            continue;
        }
        for edge in ALL_EDGES {
            if !get_world_tile_type(placed, &state.cards, edge).has_outer_portal() {
                continue;
            }
            let n = neighbor_coord(placed.coord, edge);
            if state.board.contains_key(&n) {
                continue;
            }
            if effective_radius.is_some_and(|r| hex_distance(HexCoord::ORIGIN, n) > r) {
                continue;
            }
            if used_empty[..found].contains(&n) {
                continue;
            }
            used_empty[found] = n;
            found += 1;
            if found >= target {
                return true;
            }
            // Each `placed.coord` is visited at most once, so breaking ensures all `board_card`s
            // are distinct AND `used_empty` ensures all `empty_hex`s are distinct!
            break;
        }
    }
    false
}

pub fn has_any_placement_for_hand(state: &GameState, hand: &[CardId]) -> bool {
    if hand.is_empty() {
        return false;
    }
    if state.board.is_empty() {
        return true;
    }
    // Zero-allocation O(1) fast path (~15ns vs ~20,000ns full frontier + sort):
    // If any hand card has an outer portal (`card_mask != 0`) and ANY in-radius board card has an
    // outer portal facing an empty in-bounds hex `n`, there ALWAYS exists a rotation `r in 0..6`
    // connecting them (since `n` is an empty hex on a valid board, `!stack_mode` makes all
    // connectivity modes equivalent to `has_any_path_connection_at`).
    let is_setup = matches!(state.phase, GamePhase::SetupPlace { .. });
    let scope = if is_setup {
        BoardModifyScope::AnyBoard
    } else {
        state.ruleset.placement_scope
    };
    if scope == BoardModifyScope::AnyBoard
        && hand
            .iter()
            .any(|&cid| card_outer_portal_mask(&state.cards, cid) != 0)
    {
        let effective_radius = state.ruleset.effective_board_radius();
        for placed in state.board.values() {
            if effective_radius.is_some_and(|r| hex_distance(HexCoord::ORIGIN, placed.coord) > r) {
                continue;
            }
            for edge in ALL_EDGES {
                if !get_world_tile_type(placed, &state.cards, edge).has_outer_portal() {
                    continue;
                }
                let n = neighbor_coord(placed.coord, edge);
                if !state.board.contains_key(&n)
                    && effective_radius.is_none_or(|r| hex_distance(HexCoord::ORIGIN, n) <= r)
                {
                    return true;
                }
            }
        }
    }
    // Rare slow path (full Playmat skyscraper, scoped placement, or sealed maze): exact check
    let frontier = PlacementFrontier::compute(state);
    hand.iter()
        .any(|&cid| !get_legal_placements_for_card_with_frontier(state, &frontier, cid, 1).is_empty())
}

pub(super) fn is_maze_sealed_deadlock(state: &GameState) -> bool {
    if state.ruleset.deadlock_mode != DeadlockMode::DrawTie {
        return false;
    }
    let mut any_with_cards = false;
    for p in &state.players {
        if !p.hand.is_empty() {
            any_with_cards = true;
            if has_any_placement_for_hand(state, &p.hand) {
                return false;
            }
        }
    }
    any_with_cards
}

pub(super) fn power_is_live(state: &GameState, pending: &PendingPowerContext) -> bool {
    let acts = get_legal_power_actions(state, pending, 1);
    !acts.is_empty() && !matches!(acts[0], GameAction::PowerFizzle)
}

fn push_sanctuary_actions(
    state: &GameState,
    has_explorer: bool,
    actions: &mut Vec<GameAction>,
    limit: usize,
) {
    if actions.len() >= limit {
        return;
    }
    match state.ruleset.sanctuary_mode {
        SanctuaryMode::SelfOrPerimeter => {
            actions.push(GameAction::PowerSanctuary {
                protect_perimeter: false,
            });
            if has_explorer && actions.len() < limit {
                actions.push(GameAction::PowerSanctuary {
                    protect_perimeter: true,
                });
            }
        }
        SanctuaryMode::SelfOnly => {
            actions.push(GameAction::PowerSanctuary {
                protect_perimeter: false,
            });
        }
        SanctuaryMode::PerimeterOnly | SanctuaryMode::PerimeterAndInhabitants => {
            if has_explorer {
                actions.push(GameAction::PowerSanctuary {
                    protect_perimeter: true,
                });
            }
        }
        SanctuaryMode::SelfAndPerimeter => {
            actions.push(GameAction::PowerSanctuary {
                protect_perimeter: has_explorer,
            });
        }
    }
}

pub(super) fn get_legal_power_actions(
    state: &GameState,
    pending: &PendingPowerContext,
    limit: usize,
) -> Vec<GameAction> {
    if state.ruleset.is_power_disabled(pending.power) {
        return vec![GameAction::PowerFizzle];
    }

    let active = &state.players[state.active_player_index as usize];
    let mut actions = Vec::new();
    let touched_only = state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly;
    let playmat_radius = state.ruleset.effective_playmat_spec();
    let effective_radius = state.ruleset.effective_board_radius();

    match pending.power {
        Power::Curiosity => {
            if let Some(ex) = active.explorer {
                actions.push(GameAction::PowerCuriosity {
                    facing: ex.facing.flip(),
                });
                if !state.ruleset.reorient_must_flip && actions.len() < limit {
                    actions.push(GameAction::PowerCuriosity { facing: ex.facing });
                }
            }
        }
        Power::Charm => {
            for other in &state.players {
                if other.id == active.id || is_player_sabotage_protected(state, other.id) {
                    continue;
                }
                if let Some(ex) = other.explorer {
                    actions.push(GameAction::PowerCharm {
                        target_player_id: other.id,
                        facing: ex.facing.flip(),
                    });
                    if !state.ruleset.reorient_must_flip && actions.len() < limit {
                        actions.push(GameAction::PowerCharm {
                            target_player_id: other.id,
                            facing: ex.facing,
                        });
                    }
                    if actions.len() >= limit {
                        break;
                    }
                }
            }
        }
        Power::Gusto => {
            if active.explorer.is_some() {
                actions.push(GameAction::PowerGusto);
            }
        }
        Power::Command => {
            for other in &state.players {
                if other.id == active.id
                    || other.explorer.is_none()
                    || is_player_sabotage_protected(state, other.id)
                {
                    continue;
                }
                actions.push(GameAction::PowerCommand {
                    target_player_id: other.id,
                });
                if actions.len() >= limit {
                    break;
                }
            }
        }
        Power::Stealth => {
            if let Some(ex) = active.explorer {
                let shortcuts = get_stealth_shortcuts(
                    &state.board,
                    &state.cards,
                    ex.pos,
                    state.ruleset.stealth_allow_revisit_card,
                );
                for sc in shortcuts {
                    actions.push(GameAction::PowerStealth {
                        dest: sc.dest,
                        facing: Facing::In,
                    });
                    if actions.len() >= limit {
                        break;
                    }
                    actions.push(GameAction::PowerStealth {
                        dest: sc.dest,
                        facing: Facing::Out,
                    });
                    if actions.len() >= limit {
                        break;
                    }
                }
            }
        }
        Power::Logic => {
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
                        is_board_connectivity_valid(
                            &nb,
                            &state.cards,
                            &[coord],
                            state.ruleset.connectivity_mode,
                            playmat_radius,
                        )
                    };
                    if valid {
                        actions.push(GameAction::PowerLogic { coord, rotation });
                        if actions.len() >= limit {
                            break;
                        }
                    }
                }
                if actions.len() >= limit {
                    break;
                }
            }
        }
        Power::Brawn => {
            let mut uninhabited = get_modifiable_coords(state);
            sort_coords_by_explorer_proximity(state, &mut uninhabited);
            let inhabited = get_inhabited_coords(state);
            'outer_brawn: for from in uninhabited {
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
                            is_board_connectivity_valid(
                                &nb,
                                &state.cards,
                                &touched,
                                state.ruleset.connectivity_mode,
                                playmat_radius,
                            )
                        };
                        if valid {
                            actions.push(GameAction::PowerBrawn { from, to, rotation });
                            if actions.len() >= limit {
                                break 'outer_brawn;
                            }
                        }
                    }
                }
            }
        }
        Power::Deviance => {
            if state.ruleset.deviance_mode == DevianceMode::Sanctuary {
                push_sanctuary_actions(state, active.explorer.is_some(), &mut actions, limit);
            } else {
                let mut uninhabited = get_modifiable_coords(state);
                sort_coords_by_explorer_proximity(state, &mut uninhabited);
                'outer_dev: for (i, &ca) in uninhabited.iter().enumerate() {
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
                                let a_ok = a_ok_base || {
                                    let mut ok = false;
                                    for &(ea, tb) in &links_a[..len_a] {
                                        if ((ma >> ea) & 1) != 0 && ((mb >> tb) & 1) != 0 {
                                            ok = true;
                                            break;
                                        }
                                    }
                                    ok
                                };
                                let pre_ok = a_ok
                                    && ((mb & base_b) != 0 || {
                                        let mut ok = false;
                                        for &(eb, ta) in &links_b[..len_b] {
                                            if ((mb >> eb) & 1) != 0 && ((ma >> ta) & 1) != 0 {
                                                ok = true;
                                                break;
                                            }
                                        }
                                        ok
                                    });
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
                                    is_board_connectivity_valid(
                                        &nb,
                                        &state.cards,
                                        &[ca, cb],
                                        state.ruleset.connectivity_mode,
                                        playmat_radius,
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
                                        break 'outer_dev;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Power::Creativity => {
            let uninhabited = get_modifiable_coords(state);
            let nbr_masks: Vec<u8> = uninhabited
                .iter()
                .map(|&target| {
                    compute_neighbor_portal_mask(&state.board, &state.cards, target, playmat_radius)
                })
                .collect();
            'outer_creat: for &hand_card_id in &active.hand {
                let local_mask = card_outer_portal_mask(&state.cards, hand_card_id);
                for (&target, &nbr_mask) in uninhabited.iter().zip(nbr_masks.iter()) {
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
                            is_board_connectivity_valid(
                                &nb,
                                &state.cards,
                                &[target],
                                state.ruleset.connectivity_mode,
                                playmat_radius,
                            )
                        };
                        if valid {
                            actions.push(GameAction::PowerCreativity {
                                hand_card_id,
                                target,
                                rotation,
                            });
                            if actions.len() >= limit {
                                break 'outer_creat;
                            }
                        }
                    }
                }
            }
        }
        Power::KnowHow => {
            if state.ruleset.know_how_mode == KnowHowMode::Sanctuary {
                push_sanctuary_actions(state, active.explorer.is_some(), &mut actions, limit);
            } else {
                for coord in get_modifiable_coords(state) {
                    let mut nb = state.board.clone();
                    remove_card_from_board(&mut nb, coord);
                    if is_board_connectivity_valid(
                        &nb,
                        &state.cards,
                        &[coord],
                        state.ruleset.connectivity_mode,
                        playmat_radius,
                    ) {
                        actions.push(GameAction::PowerKnowHow { coord });
                        if actions.len() >= limit {
                            break;
                        }
                    }
                }
            }
        }
        Power::Luck => match state.ruleset.luck_mode {
            LuckMode::Sanctuary => {
                push_sanctuary_actions(state, active.explorer.is_some(), &mut actions, limit);
            }
            LuckMode::DiscardAndDraw => {
                if !active.hand.is_empty()
                    || !state.draw_pile.is_empty()
                    || !state.discard_pile.is_empty()
                    || !state.sudden_death
                {
                    actions.push(GameAction::PowerLuck);
                }
            }
            LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 | LuckMode::TopDeckPower => {
                let allows_reshuffle = matches!(
                    state.ruleset.deck_exhaustion_mode,
                    DeckExhaustionMode::ReshuffleDiscard
                        | DeckExhaustionMode::ReshuffleThenSuddenDeath
                );
                if !state.draw_pile.is_empty()
                    || (!state.sudden_death && allows_reshuffle && !state.discard_pile.is_empty())
                {
                    actions.push(GameAction::PowerLuck);
                }
            }
        },
        Power::Philosophy => {
            // Philosophy stays strictly hand-to-Goal (never draws from Crossroads3).
            for &cid in &active.hand {
                actions.push(GameAction::PowerPhilosophy {
                    new_goal_card_id: cid,
                });
                if actions.len() >= limit {
                    break;
                }
            }
        }
        Power::Faith => {
            if let Some(goal_id) = active.goal_card_id {
                let goal = state.card(goal_id);
                let src = PowerSourceKey::Faith(goal_id);
                let goal_mask = active_goal_power_mask(state, active);
                for p in goal.powers {
                    if (goal_mask & p.bit()) != 0
                        && can_chain_into_power(&state.ruleset, pending, src, p)
                    {
                        let mut child_sources = pending.chain_sources.clone();
                        child_sources.push(src);
                        let child = PendingPowerContext {
                            power: p,
                            source_key: src,
                            chain_sources: child_sources,
                            chain_powers_mask: pending.chain_powers_mask | p.bit(),
                            greed_depth: pending.greed_depth,
                        };
                        if power_is_live(state, &child) {
                            actions.push(GameAction::PowerFaith { power: p });
                        }
                    }
                }
            }
        }
        Power::Wit => {
            if let Some(ex) = active.explorer
                && let Some(placed) = state.board.get(&ex.pos.coord)
            {
                let card = state.card(placed.card_id);
                let src = PowerSourceKey::Wit(ex.pos.coord);
                for p in card.powers {
                    if can_chain_into_power(&state.ruleset, pending, src, p) {
                        let mut child_sources = pending.chain_sources.clone();
                        child_sources.push(src);
                        let child = PendingPowerContext {
                            power: p,
                            source_key: src,
                            chain_sources: child_sources,
                            chain_powers_mask: pending.chain_powers_mask | p.bit(),
                            greed_depth: pending.greed_depth,
                        };
                        if power_is_live(state, &child) {
                            actions.push(GameAction::PowerWit { power: p });
                        }
                    }
                }
            }
        }
        Power::Greed => {
            let can_play = !active.hand.is_empty()
                || !state.draw_pile.is_empty()
                || (!state.sudden_death
                    && matches!(
                        state.ruleset.deck_exhaustion_mode,
                        DeckExhaustionMode::ReshuffleDiscard
                            | DeckExhaustionMode::ReshuffleThenSuddenDeath
                    )
                    && !state.discard_pile.is_empty())
                || (state.ruleset.deck_exhaustion_mode == DeckExhaustionMode::ArmageddonOnly
                    && can_invoke_armageddon(state))
                || (state.ruleset.deck_exhaustion_mode
                    == DeckExhaustionMode::SuddenDeathOrArmageddon
                    && !state.sudden_death);
            let within = state
                .ruleset
                .greed_chain_limit
                .is_none_or(|lim| pending.greed_depth < lim);
            if within && can_play {
                actions.push(GameAction::PowerGreed);
            }
        }
        Power::Lust => {
            for &cid in &active.hand {
                let card = state.card(cid);
                let src = PowerSourceKey::Lust(cid);
                for p in card.powers {
                    if can_chain_into_power(&state.ruleset, pending, src, p) {
                        let mut child_sources = pending.chain_sources.clone();
                        child_sources.push(src);
                        let child = PendingPowerContext {
                            power: p,
                            source_key: src,
                            chain_sources: child_sources,
                            chain_powers_mask: pending.chain_powers_mask | p.bit(),
                            greed_depth: pending.greed_depth,
                        };
                        if power_is_live(state, &child) {
                            actions.push(GameAction::PowerLust {
                                hand_card_id: cid,
                                power: p,
                            });
                            if actions.len() >= limit {
                                break;
                            }
                        }
                    }
                }
                if actions.len() >= limit {
                    break;
                }
            }
        }
    }

    if actions.is_empty() {
        vec![GameAction::PowerFizzle]
    } else {
        actions
    }
}

pub fn get_legal_actions(state: &GameState, limit: usize) -> Vec<GameAction> {
    match &state.phase {
        GamePhase::SetupGoal { player_index } => state.players[*player_index as usize]
            .hand
            .iter()
            .take(limit)
            .map(|&card_id| GameAction::SetupGoal { card_id })
            .collect(),
        GamePhase::SetupPlace { player_index } => {
            let player = &state.players[*player_index as usize];
            let mut actions = Vec::new();
            let hand_len = player.hand.len();
            if hand_len == 0 || limit == 0 {
                return actions;
            }
            let frontier = PlacementFrontier::compute(state);
            for (idx, &card_id) in player.hand.iter().enumerate() {
                let rem = limit.saturating_sub(actions.len());
                if rem == 0 {
                    break;
                }
                let rem_cards = (hand_len - idx).max(1);
                let card_quota = if limit == usize::MAX {
                    usize::MAX
                } else {
                    rem.div_ceil(rem_cards)
                };
                for slot in
                    get_legal_placements_for_card_with_frontier(state, &frontier, card_id, card_quota)
                {
                    actions.push(GameAction::SetupPlace {
                        card_id,
                        coord: slot.coord,
                        rotation: slot.rotation,
                    });
                }
            }
            actions
        }
        GamePhase::SetupExplorer { .. } => {
            let tiles = get_all_board_tiles(&state.board, &state.cards);
            let mut actions = Vec::with_capacity((tiles.len() * 2).min(limit));
            for pos in tiles {
                if actions.len() >= limit {
                    break;
                }
                actions.push(GameAction::SetupExplorer {
                    pos,
                    facing: Facing::In,
                });
                if actions.len() >= limit {
                    break;
                }
                actions.push(GameAction::SetupExplorer {
                    pos,
                    facing: Facing::Out,
                });
            }
            actions
        }
        GamePhase::ChooseTurnOrder => {
            let mut actions = vec![
                GameAction::ChooseTurnOrder {
                    order: TurnOrderChoice::MoveFirst,
                },
                GameAction::ChooseTurnOrder {
                    order: TurnOrderChoice::PlayFirst,
                },
            ];
            if can_use_avatar_ability(state) {
                actions.push(GameAction::UseAvatarAbility);
            }
            actions.truncate(limit);
            actions
        }
        GamePhase::Move(mv) => {
            let Some(ex) = state.players[mv.target_player_id as usize].explorer else {
                return Vec::new();
            };
            let mut actions = match step_explorer(
                &state.board,
                &state.cards,
                ex,
                state.ruleset.effective_playmat_spec(),
            ) {
                StepOutcome::Choice { options } => vec![
                    GameAction::StepMove {
                        branch: Some(options[0].branch),
                    },
                    GameAction::StepMove {
                        branch: Some(options[1].branch),
                    },
                ],
                StepOutcome::Move { .. } | StepOutcome::DeadEnd | StepOutcome::Void => {
                    vec![GameAction::StepMove { branch: None }]
                }
            };
            if state.ruleset.rat_race_junction
                && !state.turn_used_rat_race
                && mv.controller_player_id == mv.target_player_id
                && state.rat_race_ready_coord == Some(ex.pos.coord)
                && ex.facing == Facing::In
                && let Some(placed) = state.board.get(&ex.pos.coord)
            {
                let tiles = state.card(placed.card_id).tiles;
                for world_edge in 0..6u8 {
                    if world_edge == ex.pos.world_edge {
                        continue;
                    }
                    let local_edge =
                        crate::hex::world_to_local_edge(world_edge, placed.rotation) as usize;
                    if tiles[local_edge].has_outer_portal() && actions.len() < limit {
                        actions.push(GameAction::RatRaceRedirect { world_edge });
                    }
                }
            }
            if state.ruleset.mid_stride_play
                && !state.turn_played_card
                && mv.controller_player_id == mv.target_player_id
                && actions.len() < limit
            {
                let active_hand = &state.players[state.active_player_index as usize].hand;
                if !active_hand.is_empty() && has_any_placement_for_hand(state, active_hand) {
                    actions.push(GameAction::PauseMoveToPlay);
                }
            }
            if can_use_avatar_ability(state) && actions.len() < limit {
                actions.push(GameAction::UseAvatarAbility);
            }
            actions.truncate(limit);
            actions
        }
        GamePhase::ChooseVoidGoal { .. } => {
            let mut actions = vec![
                GameAction::ChooseVoidGoal { swap_goal: false },
                GameAction::ChooseVoidGoal { swap_goal: true },
            ];
            actions.truncate(limit);
            actions
        }
        GamePhase::SelectSwappedGoal { source, .. } => {
            let cands = match source {
                crate::types::GoalSwapSource::Crossroads => &state.crossroads_cards,
                crate::types::GoalSwapSource::Drawn(c) => c,
            };
            cands
                .iter()
                .take(limit)
                .map(|&card_id| GameAction::SelectSwappedGoal { card_id })
                .collect()
        }
        GamePhase::PlayCard { is_greed_bonus, .. } => {
            let active = &state.players[state.active_player_index as usize];
            let mut actions = Vec::new();
            if can_use_avatar_ability(state) && actions.len() < limit {
                actions.push(GameAction::UseAvatarAbility);
            }
            let hand_len = active.hand.len();
            if hand_len == 0 || actions.len() >= limit {
                return actions;
            }
            if *is_greed_bonus && state.ruleset.greed_reinvention {
                for &card_id in &active.hand {
                    if actions.len() < limit {
                        actions.push(GameAction::GreedReinventGoal { card_id });
                    }
                }
            }
            let frontier = PlacementFrontier::compute(state);
            for (idx, &card_id) in active.hand.iter().enumerate() {
                let rem = limit.saturating_sub(actions.len());
                if rem == 0 {
                    break;
                }
                let rem_cards = (hand_len - idx).max(1);
                let card_quota = if limit == usize::MAX {
                    usize::MAX
                } else {
                    rem.div_ceil(rem_cards)
                };
                for slot in
                    get_legal_placements_for_card_with_frontier(state, &frontier, card_id, card_quota)
                {
                    actions.push(GameAction::PlayCard {
                        card_id,
                        coord: slot.coord,
                        rotation: slot.rotation,
                    });
                }
            }
            actions
        }
        GamePhase::ChoosePower {
            played_card_id,
            greed_depth,
            luck_chain,
            ..
        } => {
            let card = state.card(*played_card_id);
            let mut actions = Vec::with_capacity(3);
            if let Some(lc) = luck_chain {
                let src = PowerSourceKey::Luck(*played_card_id);
                let pseudo_parent = PendingPowerContext {
                    power: Power::Luck,
                    source_key: src,
                    chain_sources: lc.chain_sources.clone(),
                    chain_powers_mask: lc.chain_powers_mask,
                    greed_depth: *greed_depth,
                };
                let is_side_hustle = lc
                    .chain_sources
                    .contains(&PowerSourceKey::Played(*played_card_id));
                for p in card.powers {
                    let allowed = if is_side_hustle {
                        !state.ruleset.is_power_disabled(p)
                            && (lc.chain_powers_mask & p.bit()) == 0
                    } else {
                        can_chain_into_power(&state.ruleset, &pseudo_parent, src, p)
                    };
                    if allowed {
                        let mut chain_sources = lc.chain_sources.clone();
                        chain_sources.push(src);
                        let child = PendingPowerContext {
                            power: p,
                            source_key: src,
                            chain_sources,
                            chain_powers_mask: lc.chain_powers_mask | p.bit(),
                            greed_depth: *greed_depth,
                        };
                        if power_is_live(state, &child) {
                            actions.push(GameAction::ChoosePower { power: p });
                        }
                    }
                }
            } else {
                actions.push(GameAction::ChoosePower {
                    power: card.powers[0],
                });
                actions.push(GameAction::ChoosePower {
                    power: card.powers[1],
                });
            }
            if state.ruleset.optional_power {
                actions.push(GameAction::DeclinePower);
            }
            actions.truncate(limit);
            actions
        }
        GamePhase::ResolvePower { pending, .. } => get_legal_power_actions(state, pending, limit),
        GamePhase::TrimHand { .. } => {
            let active = &state.players[state.active_player_index as usize];
            active
                .hand
                .iter()
                .take(limit)
                .map(|&card_id| GameAction::DiscardHandCard { card_id })
                .collect()
        }
        GamePhase::DrawExhausted { .. } => {
            let mut actions = vec![GameAction::ChooseExhaustion {
                mode: ExhaustionChoice::SuddenDeath,
            }];
            if can_invoke_armageddon(state) {
                actions.push(GameAction::ChooseExhaustion {
                    mode: ExhaustionChoice::Armageddon,
                });
            }
            actions
        }
        GamePhase::GameOver { .. } => Vec::new(),
    }
}

