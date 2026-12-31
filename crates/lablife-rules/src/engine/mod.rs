mod actions;
mod board_powers;
mod board_powers_hand;
mod chapters;
mod invariants;
mod phase_handlers;
mod placement;
mod powers;
mod sanctuary;
mod scoring;
mod turn_flow;

pub use actions::{get_legal_actions, power_is_live};
pub use invariants::validate_invariants;
pub use placement::{board_has_k_disjoint_open_frontier_pairs, has_any_placement_for_hand};

use crate::types::{
    ActiveMoveContext, BoardMap, CardDef, CommandMode, EngineError, GameAction, GamePhase,
    GameState, GameTelemetry, HexCoord, INITIAL_HAND_SIZE, PlacedCard, PlayerId, PlayerState,
    RulesetSpec, default_canonical_deck,
};
use lablife_core::{CardId, DeckGenerationConfig, EdgeIdx, Seed, hash_seed, shuffle_with_rng};
use powers::apply_power_action;
use std::sync::Arc;

pub const DEFAULT_TARGET_POINTS: i16 = 7;

pub fn create_game(
    seed: &str,
    player_count: usize,
    target_points: i16,
    ruleset: RulesetSpec,
    prebuilt_deck: Option<Arc<[CardDef]>>,
) -> Result<GameState, EngineError> {
    let seed = Seed::new(seed).map_err(|e| EngineError::InvalidConfig(e.to_string()))?;
    let seed = seed.as_str();
    if !(2..=6).contains(&player_count) {
        return Err(EngineError::InvalidConfig(format!(
            "player_count must be 2..=6, got {player_count}"
        )));
    }

    let cards = match prebuilt_deck {
        Some(c) => c,
        None => {
            default_canonical_deck(seed, DeckGenerationConfig::default())
                .map_err(|e| EngineError::InvalidConfig(e.to_string()))?
                .0
        }
    };

    let hand_size = INITIAL_HAND_SIZE as usize;
    let required_cards = player_count.saturating_mul(hand_size);
    if required_cards > cards.len() || cards.len() > u16::MAX as usize {
        return Err(EngineError::InvalidConfig(format!(
            "deck has {} cards, need {required_cards}..={} for {player_count} seats x {hand_size} initial hand",
            cards.len(),
            u16::MAX
        )));
    }

    let ids: Vec<CardId> = (1..=(cards.len() as CardId)).collect();
    let (mut draw_pile, rng_state) = shuffle_with_rng(&ids, hash_seed(&format!("shuffle:{seed}")));
    let mut players = Vec::with_capacity(player_count);
    for idx in 0..player_count {
        let hand: Vec<CardId> = draw_pile.drain(0..hand_size).collect();
        let hand_known_by = vec![0u8; hand.len()];
        players.push(PlayerState {
            id: idx as PlayerId,
            score: 0,
            goal_card_id: None,
            hand,
            hand_known_by,
            explorer: None,
            last_score_change_turn: 0,
            sabotage_immune_until_turn: 0,
            perimeter_shield_coord: None,
            perimeter_shield_until_turn: 0,
            shielded_card_id: None,
            card_shield_until_turn: 0,
            chapters_completed: 0,
        });
    }

    let deck_power_counts = GameState::compute_deck_power_counts(&cards);
    Ok(GameState {
        rng_state,
        ruleset: Arc::new(ruleset),
        target_points,
        cards,
        deck_power_counts,
        draw_pile,
        discard_pile: Vec::new(),
        board: BoardMap::new(),
        players,
        active_player_index: 0,
        turn: 0,
        turn_moved: false,
        turn_played_card: false,
        pending_hand_trim: false,
        bonus_move_steps: 0,
        turn_start_score: 0,
        turn_raw_score_delta: 0,
        turn_scored_positive: false,
        move_start_had_safe_path: false,
        move_start_had_safe_neg_path: false,
        turn_scored_coords: Vec::new(),
        pending_chapter_pivots: 0,
        side_hustle_followup: None,
        phase: GamePhase::SetupGoal { player_index: 0 },
        telemetry: GameTelemetry::default(),
    })
}

#[inline]
#[must_use]
pub fn get_acting_player_index(state: &GameState) -> Option<PlayerId> {
    match &state.phase {
        GamePhase::SetupGoal { player_index }
        | GamePhase::SetupPlace { player_index }
        | GamePhase::SetupExplorer { player_index } => Some(*player_index),
        GamePhase::Move(mv) => Some(mv.controller_player_id),
        GamePhase::ChooseVoidGoal { player_id, .. }
        | GamePhase::SelectSwappedGoal { player_id, .. }
        | GamePhase::PickGoalFromHand { player_id, .. } => Some(*player_id),
        GamePhase::ChooseTurnOrder
        | GamePhase::PlayCard { .. }
        | GamePhase::ChoosePower { .. }
        | GamePhase::ResolvePower { .. }
        | GamePhase::CharmSwap { .. }
        | GamePhase::TrimHand { .. } => Some(state.active_player_index),
        GamePhase::GameOver { .. } => None,
    }
}

/// Zero-allocation stack container for inhabited explorer coordinates (at most 6 players).
#[derive(Debug, Clone, Copy)]
pub struct InhabitedCoords {
    coords: [HexCoord; 6],
    len: usize,
}

impl InhabitedCoords {
    #[inline]
    #[must_use]
    pub fn from_state(state: &GameState) -> Self {
        let mut coords = [HexCoord::ORIGIN; 6];
        let mut len = 0usize;
        for p in &state.players {
            if let Some(ex) = p.explorer
                && len < 6
                && !coords[..len].contains(&ex.pos.coord)
            {
                coords[len] = ex.pos.coord;
                len += 1;
            }
        }
        Self { coords, len }
    }

    #[inline]
    #[must_use]
    pub fn as_slice(&self) -> &[HexCoord] {
        &self.coords[..self.len]
    }

    #[inline]
    pub fn iter(&self) -> std::slice::Iter<'_, HexCoord> {
        self.as_slice().iter()
    }

    #[inline]
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[inline]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    #[must_use]
    pub fn contains(&self, coord: HexCoord) -> bool {
        self.coords[..self.len].contains(&coord)
    }
}

impl<'a> IntoIterator for &'a InhabitedCoords {
    type Item = &'a HexCoord;
    type IntoIter = std::slice::Iter<'a, HexCoord>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[inline]
#[must_use]
pub fn get_inhabited_coords(state: &GameState) -> InhabitedCoords {
    InhabitedCoords::from_state(state)
}

#[inline]
#[must_use]
pub fn is_card_id_shielded(state: &GameState, card_id: CardId) -> bool {
    state
        .players
        .iter()
        .any(|p| p.card_shield_until_turn > state.turn && p.shielded_card_id == Some(card_id))
}

#[inline]
#[must_use]
pub fn is_coord_perimeter_shielded(state: &GameState, coord: HexCoord) -> bool {
    state.players.iter().any(|p| {
        p.perimeter_shield_until_turn > state.turn
            && p.perimeter_shield_coord
                .is_some_and(|sc| crate::hex::hex_distance(coord, sc) <= 1)
    })
}

/// True iff the tile at `coord` is protected by either a Sanctuary perimeter ring OR a
/// Single-Card Sanctuary shield on the card currently sitting there.
#[inline]
#[must_use]
pub fn is_coord_shielded(state: &GameState, coord: HexCoord) -> bool {
    is_coord_perimeter_shielded(state, coord)
        || state
            .board
            .get(&coord)
            .is_some_and(|pc| is_card_id_shielded(state, pc.card_id))
}

#[must_use]
pub fn get_modifiable_coords(state: &GameState) -> Vec<HexCoord> {
    let inhabited = get_inhabited_coords(state);
    state
        .board
        .keys()
        .copied()
        .filter(|&c| !inhabited.contains(c) && !is_coord_shielded(state, c))
        .collect()
}

#[inline]
#[must_use]
pub fn active_goal_power_mask(state: &GameState, player: &PlayerState) -> u16 {
    player
        .goal_card_id
        .map_or(0, |goal_id| state.card(goal_id).power_mask())
}

#[inline]
#[must_use]
pub fn shares_power_with_goal(state: &GameState, player: &PlayerState, card_id: CardId) -> bool {
    let goal_mask = active_goal_power_mask(state, player);
    goal_mask != 0 && (goal_mask & state.card(card_id).power_mask()) != 0
}

#[inline]
#[must_use]
pub fn is_player_sabotage_protected(state: &GameState, player_id: PlayerId) -> bool {
    state.players[player_id as usize].sabotage_immune_until_turn > state.turn
}

#[inline]
#[must_use]
pub fn move_scorer_id(state: &GameState, mv: ActiveMoveContext) -> PlayerId {
    if mv.target_player_id != state.active_player_index
        && state.ruleset.command == CommandMode::Hijack3
    {
        state.active_player_index
    } else {
        mv.target_player_id
    }
}

#[must_use]
pub fn get_leader_ids(state: &GameState) -> Vec<PlayerId> {
    let best = state.players.iter().map(|p| p.score).max().unwrap_or(0);
    state
        .players
        .iter()
        .filter(|p| p.score == best)
        .map(|p| p.id)
        .collect()
}

/// Records whether an explicit opponent-targeted sabotage (`Charm`/`Command`) targeted a current
/// leader vs. a non-leader (for anti-Goodhart `leader_sabotage_share` diagnostics).
pub(super) fn record_target_sabotage_telemetry(state: &mut GameState, target_player_id: PlayerId) {
    if target_player_id == state.active_player_index {
        return;
    }
    let active = state.active_player_index;
    let best_opp = state
        .players
        .iter()
        .filter(|p| p.id != active)
        .map(|p| p.score)
        .max()
        .unwrap_or(i16::MIN);
    if state.players[target_player_id as usize].score == best_opp {
        state.telemetry.leader_sabotage_uses += 1;
    } else {
        state.telemetry.non_leader_sabotage_uses += 1;
    }
}

#[inline]
pub(super) fn public_viewer_mask(player_count: usize) -> u8 {
    (1u8 << player_count.min(6)) - 1
}

#[inline]
pub(super) fn place_card_in_board(
    board: &mut BoardMap,
    card_id: CardId,
    coord: HexCoord,
    rotation: EdgeIdx,
    is_skyscraper: bool,
) -> Option<CardId> {
    if is_skyscraper && let Some(existing) = board.get_mut(&coord) {
        let old_id = existing.card_id;
        existing.card_id = card_id;
        existing.rotation = rotation;
        return Some(old_id);
    }
    board.insert(coord, PlacedCard::new(card_id, coord, rotation));
    None
}

pub(super) fn remove_card_from_board(board: &mut BoardMap, coord: HexCoord) -> Option<CardId> {
    let existing = board.get_mut(&coord)?;
    let removed = existing.card_id;
    if let Some(next_id) = existing.pop_under_front() {
        existing.card_id = next_id;
    } else {
        board.remove(&coord);
    }
    Some(removed)
}

#[inline]
pub(super) fn update_max_board(state: &mut GameState) {
    let n = state.board.len() as u16;
    if n > state.telemetry.max_board_cards {
        state.telemetry.max_board_cards = n;
    }
}

pub fn apply_action(state: &GameState, action: GameAction) -> Result<GameState, EngineError> {
    let mut next = state.clone();
    apply_action_mut(&mut next, action)?;
    Ok(next)
}

pub fn apply_action_mut(state: &mut GameState, action: GameAction) -> Result<(), EngineError> {
    if matches!(state.phase, GamePhase::GameOver { .. }) {
        return Err(EngineError::GameOver);
    }
    state.telemetry.steps_taken += 1;

    let phase = state.phase.clone();
    let res = match phase {
        GamePhase::SetupGoal { player_index } => {
            phase_handlers::apply_setup_goal(state, player_index, action)
        }
        GamePhase::SetupPlace { player_index } => {
            phase_handlers::apply_setup_place(state, player_index, action)
        }
        GamePhase::SetupExplorer { player_index } => {
            phase_handlers::apply_setup_explorer(state, player_index, action)
        }
        GamePhase::ChooseTurnOrder => phase_handlers::apply_choose_turn_order(state, action),
        GamePhase::Move(mv) => phase_handlers::apply_move_phase(state, mv, action),
        GamePhase::ChooseVoidGoal { mv, .. } => {
            phase_handlers::apply_choose_void_goal(state, mv, action)
        }
        GamePhase::SelectSwappedGoal {
            player_id,
            candidates,
            resume,
        } => {
            phase_handlers::apply_select_swapped_goal(state, player_id, candidates, resume, action)
        }
        GamePhase::PickGoalFromHand {
            player_id,
            disallow_card_id,
            resume,
        } => phase_handlers::apply_pick_goal_from_hand(
            state,
            player_id,
            disallow_card_id,
            resume,
            action,
        ),
        GamePhase::PlayCard {
            is_greed_bonus,
            greed_depth,
        } => phase_handlers::apply_play_card_phase(state, is_greed_bonus, greed_depth, action),
        GamePhase::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
            side_hustle_chain,
        } => phase_handlers::apply_choose_power_phase(
            state,
            played_card_id,
            is_greed_bonus,
            greed_depth,
            side_hustle_chain,
            action,
        ),
        GamePhase::ResolvePower {
            pending,
            is_greed_bonus,
        } => apply_power_action(state, &pending, is_greed_bonus, action),
        GamePhase::CharmSwap {
            target_player_id,
            is_greed_bonus,
        } => {
            phase_handlers::apply_charm_swap_phase(state, target_player_id, is_greed_bonus, action)
        }
        GamePhase::TrimHand { max_hand, resume } => {
            phase_handlers::apply_trim_hand_phase(state, max_hand, resume, action)
        }
        GamePhase::GameOver { .. } => Err(EngineError::GameOver),
    };
    #[cfg(debug_assertions)]
    if res.is_ok() {
        let violations = validate_invariants(state);
        debug_assert!(
            violations.is_empty(),
            "State invariant violation after action {action:?}: {violations:?}"
        );
    }
    res
}
