mod actions;
mod board_powers;
mod board_powers_hand;
mod chapters;
mod faith;
mod invariants;
mod market;
mod phase_handlers;
mod placement;
mod powers;
mod sanctuary;
mod scoring;
mod turn_flow;
mod twin;

pub use actions::{get_legal_actions, power_is_live};
pub use faith::legal_faith_choices;
pub use invariants::validate_invariants;
pub use placement::{board_has_k_disjoint_open_frontier_pairs, has_any_placement_for_hand};
pub use twin::{effective_team_score, is_teammate, partner_seat, team_id, winning_seats_for_seat};

use crate::types::{
    ActiveMoveContext, AvatarAbility, BoardMap, BoardModifyScope, CardDef, CommandMode,
    EngineError, GameAction, GamePhase, GameState, GameTelemetry, GoalSwapMode, HexCoord,
    MarketMode, PlacedCard, PlacementOverflowMode, PlayerId, PlayerState, RulesetConfig,
    TwoPlayerMode, VoidBehavior, default_canonical_deck,
};
use lablife_core::{CardId, DeckGenerationConfig, EdgeIdx, Seed, hash_seed, shuffle_with_rng};
use powers::apply_power_action;
use std::sync::Arc;

pub const DEFAULT_TARGET_POINTS: i16 = 7;

pub fn create_game(
    seed: &str,
    player_count: usize,
    target_points: i16,
    ruleset: RulesetConfig,
    prebuilt_deck: Option<Arc<[CardDef]>>,
) -> Result<GameState, EngineError> {
    let seed = Seed::new(seed).map_err(|e| EngineError::InvalidConfig(e.to_string()))?;
    let seed = seed.as_str();
    if !(2..=6).contains(&player_count) {
        return Err(EngineError::InvalidConfig(format!(
            "player_count must be 2..=6, got {player_count}"
        )));
    }
    crate::types::RulesetSpec::try_from_config(&ruleset)
        .map_err(|e| EngineError::InvalidConfig(e.to_string()))?;

    let cards = match prebuilt_deck {
        Some(c) => c,
        None => {
            default_canonical_deck(seed, DeckGenerationConfig::default())
                .map_err(|e| EngineError::InvalidConfig(e.to_string()))?
                .0
        }
    };

    let is_twin_explorers = player_count == 2 && ruleset.two_player_mode != TwoPlayerMode::Standard;
    let seat_count = if is_twin_explorers { 4 } else { player_count };
    let hand_size = ruleset.initial_hand_size as usize;
    let required_cards = seat_count.saturating_mul(hand_size);
    if required_cards > cards.len() || cards.len() > u16::MAX as usize {
        return Err(EngineError::InvalidConfig(format!(
            "deck has {} cards, need {required_cards}..={} for {seat_count} seats x {hand_size} initial hand",
            cards.len(),
            u16::MAX
        )));
    }

    let ids: Vec<CardId> = (1..=(cards.len() as CardId)).collect();
    let (mut draw_pile, rng_state) = shuffle_with_rng(&ids, hash_seed(&format!("shuffle:{seed}")));
    let mut players = Vec::with_capacity(seat_count);
    let mut ability_order = AvatarAbility::ALL;
    let (shuffled_abilities, next_rng) = shuffle_with_rng(&ability_order, rng_state);
    for (i, &ab) in shuffled_abilities.iter().enumerate() {
        ability_order[i] = ab;
    }
    let rng_state = next_rng;
    for idx in 0..seat_count {
        let hand: Vec<CardId> = draw_pile.drain(0..hand_size).collect();
        players.push(PlayerState {
            id: idx as PlayerId,
            score: 0,
            goal_card_id: None,
            hand,
            explorer: None,
            last_score_change_turn: 0,
            avatar_ability: ability_order[idx % ability_order.len()],
            avatar_charges: ruleset.avatar_ability_charges,
            ward_until_turn: 0,
            sabotage_immune_until_turn: 0,
            perimeter_shield_coord: None,
            perimeter_shield_until_turn: 0,
            perimeter_protects_inhabitants: false,
            chapters_completed: 0,
        });
    }

    let market_cards = market::init_market_cards(&mut draw_pile, &ruleset);
    let crossroads_cards: Vec<CardId> = if ruleset.market_mode == MarketMode::BlindDeck
        && ruleset.void_behavior == VoidBehavior::OptionalSwap
        && ruleset.goal_swap_mode == GoalSwapMode::Crossroads3
    {
        let take_n = 3usize.min(draw_pile.len());
        draw_pile.drain(0..take_n).collect()
    } else {
        Vec::new()
    };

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
        sudden_death: false,
        turn_moved: false,
        turn_played_card: false,
        turn_used_avatar: false,
        pending_hand_trim: false,
        bonus_move_steps: 0,
        turn_start_score: 0,
        turn_raw_score_delta: 0,
        turn_scored_positive: false,
        move_start_had_safe_path: false,
        move_start_had_safe_neg_path: false,
        turn_scored_coords: Vec::new(),
        crossroads_cards,
        market_cards,
        market_blind_streak: 0,
        pending_chapter_pivots: 0,
        is_twin_explorers,
        final_round_triggered: false,
        side_hustle_followup: None,
        paused_move: None,
        deferred_greed_depth: None,
        phase: GamePhase::SetupGoal { player_index: 0 },
        telemetry: GameTelemetry::default(),
    })
}

#[inline]
pub fn get_acting_player_index(state: &GameState) -> Option<PlayerId> {
    match &state.phase {
        GamePhase::SetupGoal { player_index }
        | GamePhase::SetupPlace { player_index }
        | GamePhase::SetupExplorer { player_index } => Some(*player_index),
        GamePhase::Move(mv) => Some(mv.controller_player_id),
        GamePhase::ChooseVoidGoal { player_id, .. }
        | GamePhase::SelectSwappedGoal { player_id, .. } => Some(*player_id),
        GamePhase::ChooseTurnOrder
        | GamePhase::PlayCard { .. }
        | GamePhase::ChoosePower { .. }
        | GamePhase::ResolvePower { .. }
        | GamePhase::DraftMarket { .. }
        | GamePhase::TrimHand { .. } => Some(state.active_player_index),
        GamePhase::DrawExhausted {
            decider_player_id, ..
        } => Some(*decider_player_id),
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
    pub fn as_slice(&self) -> &[HexCoord] {
        &self.coords[..self.len]
    }

    #[inline]
    pub fn iter(&self) -> std::slice::Iter<'_, HexCoord> {
        self.as_slice().iter()
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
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
fn is_coord_in_scope_iter<'a>(
    state: &GameState,
    coord: HexCoord,
    scope: BoardModifyScope,
    mut inhabited: impl Iterator<Item = &'a HexCoord>,
) -> bool {
    match scope {
        BoardModifyScope::AnyBoard => true,
        BoardModifyScope::AdjacentToAnyPlayer => {
            inhabited.any(|&inh| crate::hex::hex_distance(coord, inh) == 1)
        }
        BoardModifyScope::AdjacentToSelf => state.players[state.active_player_index as usize]
            .explorer
            .is_some_and(|ex| crate::hex::hex_distance(coord, ex.pos.coord) == 1),
    }
}

#[inline]
pub(crate) fn is_coord_in_scope_slice(
    state: &GameState,
    coord: HexCoord,
    scope: BoardModifyScope,
    inhabited: &[HexCoord],
) -> bool {
    is_coord_in_scope_iter(state, coord, scope, inhabited.iter())
}

#[inline]
pub fn get_inhabited_coords(state: &GameState) -> InhabitedCoords {
    InhabitedCoords::from_state(state)
}

pub fn get_uninhabited_coords(state: &GameState) -> Vec<HexCoord> {
    let inhabited = get_inhabited_coords(state);
    state
        .board
        .keys()
        .copied()
        .filter(|&c| !inhabited.contains(c))
        .collect()
}

#[inline]
pub fn is_coord_in_scope(
    state: &GameState,
    coord: HexCoord,
    scope: BoardModifyScope,
    inhabited: &InhabitedCoords,
) -> bool {
    is_coord_in_scope_slice(state, coord, scope, inhabited.as_slice())
}

#[inline]
pub fn is_coord_perimeter_shielded(state: &GameState, coord: HexCoord) -> bool {
    state.players.iter().any(|p| {
        p.perimeter_shield_until_turn > state.turn
            && p.perimeter_shield_coord
                .is_some_and(|sc| crate::hex::hex_distance(coord, sc) <= 1)
    })
}

pub fn get_modifiable_coords(state: &GameState) -> Vec<HexCoord> {
    let inhabited = get_inhabited_coords(state);
    let scope = state.ruleset.board_modify_scope;
    state
        .board
        .keys()
        .copied()
        .filter(|&c| {
            !inhabited.contains(c)
                && !is_coord_perimeter_shielded(state, c)
                && is_coord_in_scope(state, c, scope, &inhabited)
        })
        .collect()
}

#[inline]
pub fn active_goal_power_mask(state: &GameState, player: &PlayerState) -> u16 {
    let Some(goal_id) = player.goal_card_id else {
        return 0;
    };
    let card = state.card(goal_id);
    if state.ruleset.avatar_single_power_goal {
        card.powers[0].bit()
    } else {
        card.power_mask()
    }
}

#[inline]
pub fn shares_power_with_goal(state: &GameState, player: &PlayerState, card_id: CardId) -> bool {
    let goal_mask = active_goal_power_mask(state, player);
    goal_mask != 0 && (goal_mask & state.card(card_id).power_mask()) != 0
}

#[inline]
pub fn is_player_warded(state: &GameState, player_id: PlayerId) -> bool {
    state.players[player_id as usize].ward_until_turn > state.turn
}

#[inline]
pub fn is_player_sabotage_protected(state: &GameState, player_id: PlayerId) -> bool {
    let p = &state.players[player_id as usize];
    if p.ward_until_turn > state.turn || p.sabotage_immune_until_turn > state.turn {
        return true;
    }
    if let Some(ex) = p.explorer
        && state.players.iter().any(|sp| {
            sp.perimeter_protects_inhabitants
                && sp.perimeter_shield_until_turn > state.turn
                && sp
                    .perimeter_shield_coord
                    .is_some_and(|sc| crate::hex::hex_distance(ex.pos.coord, sc) <= 1)
        })
    {
        return true;
    }
    false
}

#[inline]
pub(super) fn is_command_penalty_shielded(state: &GameState, target_player_id: PlayerId) -> bool {
    target_player_id != state.active_player_index
        && state.ruleset.command_mode == CommandMode::PositionalOnly
}

#[inline]
pub fn move_scorer_id(state: &GameState, mv: ActiveMoveContext) -> PlayerId {
    if mv.target_player_id != state.active_player_index
        && state.ruleset.command_mode == CommandMode::HijackScore
    {
        state.active_player_index
    } else {
        mv.target_player_id
    }
}

pub fn get_leader_ids(state: &GameState) -> Vec<PlayerId> {
    twin::get_leader_ids_for_state(state)
}

pub fn get_exhaustion_decider_id(state: &GameState) -> PlayerId {
    let leaders = get_leader_ids(state);
    let mut chosen = leaders[0];
    for &id in &leaders[1..] {
        if state.players[id as usize].last_score_change_turn
            < state.players[chosen as usize].last_score_change_turn
        {
            chosen = id;
        }
    }
    chosen
}

#[inline]
pub(super) fn place_card_in_board(
    board: &mut BoardMap,
    card_id: CardId,
    coord: HexCoord,
    rotation: EdgeIdx,
    is_skyscraper: bool,
    overflow_mode: PlacementOverflowMode,
) -> Option<CardId> {
    if is_skyscraper && let Some(existing) = board.get_mut(&coord) {
        match overflow_mode {
            PlacementOverflowMode::ReplaceToDiscard => {
                let old_id = existing.card_id;
                existing.card_id = card_id;
                existing.rotation = rotation;
                return Some(old_id);
            }
            PlacementOverflowMode::Stack => {
                let old_id = existing.card_id;
                existing.push_under_front(old_id);
                existing.card_id = card_id;
                existing.rotation = rotation;
                return None;
            }
        }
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
            source,
            mv,
        } => phase_handlers::apply_select_swapped_goal(state, player_id, source, mv, action),
        GamePhase::PlayCard {
            is_greed_bonus,
            greed_depth,
        } => phase_handlers::apply_play_card_phase(state, is_greed_bonus, greed_depth, action),
        GamePhase::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
            luck_chain,
        } => phase_handlers::apply_choose_power_phase(
            state,
            played_card_id,
            is_greed_bonus,
            greed_depth,
            luck_chain,
            action,
        ),
        GamePhase::ResolvePower {
            pending,
            is_greed_bonus,
        } => apply_power_action(state, &pending, is_greed_bonus, action),
        GamePhase::DraftMarket { resume } => {
            let GameAction::DraftMarketCard { card_id } = action else {
                return Err(EngineError::InvalidPhase("expected DraftMarketCard"));
            };
            market::apply_draft_market_action(state, resume, card_id)
        }
        GamePhase::TrimHand { max_hand, resume } => {
            phase_handlers::apply_trim_hand_phase(state, max_hand, resume, action)
        }
        GamePhase::DrawExhausted { resume, .. } => {
            phase_handlers::apply_draw_exhausted_phase(state, resume, action)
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
