mod actions;
mod powers;
mod scoring;

pub use actions::{
    board_has_k_disjoint_open_frontier_pairs, get_legal_actions, has_any_placement_for_hand,
};

use crate::graph::{is_valid_tile_pos, step_explorer, StepOutcome};
use crate::types::{
    default_canonical_deck, AfterMove, AvatarAbility, BoardMap, BoardModifyScope, CardDef,
    CommandMode, DeadlockMode, DeckExhaustionMode, EngineError, ExhaustionChoice,
    ExhaustionResume, ExplorerState, Facing, GameAction, GameOverReason, GamePhase,
    GameState, GameTelemetry, GoalSwapMode, GoalSwapSource, HexCoord, PendingPowerContext,
    PlacedCard, PlacementOverflowMode, PlayerId, PlayerState, Power, PowerSourceKey,
    RulesetConfig, TurnOrderChoice, VoidBehavior,
};
use actions::{can_use_avatar_ability, validate_single_placement};
use labyrinth_deck::{hash_seed, shuffle_with_rng, CardId, DeckGenerationConfig, EdgeIdx};
use powers::apply_power_action;
use scoring::{
    adjust_score, can_invoke_armageddon, check_victory_after_score, end_in_draw,
    ensure_draw_pile_for_luck, finish_hazard_step, finish_valid_step, invoke_armageddon,
    invoke_sudden_death, reshuffle_discard_if_needed, resolve_void_on_empty_deck,
    start_active_turn, start_move_for_active,
};
use std::collections::HashSet;
use std::sync::Arc;

pub const DEFAULT_TARGET_POINTS: i16 = 7;

pub fn create_game(
    seed: &str,
    player_count: usize,
    target_points: i16,
    ruleset: RulesetConfig,
    prebuilt_deck: Option<Arc<[CardDef]>>,
) -> Result<GameState, EngineError> {
    if !(2..=6).contains(&player_count) {
        return Err(EngineError::InvalidConfig(format!(
            "player_count must be 2..=6, got {player_count}"
        )));
    }

    let cards = match prebuilt_deck {
        Some(c) => c,
        None => default_canonical_deck(seed, DeckGenerationConfig::default())
            .map_err(EngineError::InvalidConfig)?
            .0,
    };

    let ids: Vec<CardId> = (1..=(cards.len() as CardId)).collect();
    let (mut draw_pile, rng_state) = shuffle_with_rng(&ids, hash_seed(&format!("shuffle:{seed}")));

    let hand_size = ruleset.initial_hand_size as usize;
    let mut players = Vec::with_capacity(player_count);
    let mut ability_order = AvatarAbility::ALL;
    let (shuffled_abilities, next_rng) = shuffle_with_rng(&ability_order, rng_state);
    for (i, &ab) in shuffled_abilities.iter().enumerate() {
        ability_order[i] = ab;
    }
    let rng_state = next_rng;
    for idx in 0..player_count {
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

    let crossroads_cards: Vec<CardId> = if ruleset.void_behavior == VoidBehavior::OptionalSwap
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
        final_round_triggered: false,
        turn_used_rat_race: false,
        rat_race_ready_coord: None,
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
        | GamePhase::TrimHand { .. } => Some(state.active_player_index),
        GamePhase::DrawExhausted {
            decider_player_id, ..
        } => Some(*decider_player_id),
        GamePhase::GameOver { .. } => None,
    }
}

/// Zero-allocation stack container for inhabited explorer coordinates (at most 6 players).
#[derive(Debug, Clone, Copy)]
pub(crate) struct InhabitedCoords {
    coords: [HexCoord; 6],
    len: usize,
}

impl InhabitedCoords {
    #[inline]
    pub(crate) fn from_state(state: &GameState) -> Self {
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
    pub(crate) fn as_slice(&self) -> &[HexCoord] {
        &self.coords[..self.len]
    }

    #[inline]
    pub(crate) fn contains(&self, coord: HexCoord) -> bool {
        self.coords[..self.len].contains(&coord)
    }
}

#[inline]
pub(crate) fn is_coord_in_scope_slice(
    state: &GameState,
    coord: HexCoord,
    scope: BoardModifyScope,
    inhabited: &[HexCoord],
) -> bool {
    match scope {
        BoardModifyScope::AnyBoard => true,
        BoardModifyScope::AdjacentToAnyPlayer => inhabited
            .iter()
            .any(|&inh| crate::hex::hex_distance(coord, inh) == 1),
        BoardModifyScope::AdjacentToSelf => state.players[state.active_player_index as usize]
            .explorer
            .is_some_and(|ex| crate::hex::hex_distance(coord, ex.pos.coord) == 1),
    }
}

pub fn get_inhabited_coords(state: &GameState) -> HashSet<HexCoord> {
    let mut keys = HashSet::with_capacity(state.players.len());
    for p in &state.players {
        if let Some(ex) = p.explorer {
            keys.insert(ex.pos.coord);
        }
    }
    keys
}

pub fn get_uninhabited_coords(state: &GameState) -> Vec<HexCoord> {
    let inhabited = get_inhabited_coords(state);
    state
        .board
        .keys()
        .copied()
        .filter(|c| !inhabited.contains(c))
        .collect()
}

pub fn is_coord_in_scope<S: std::hash::BuildHasher>(
    state: &GameState,
    coord: HexCoord,
    scope: BoardModifyScope,
    inhabited: &HashSet<HexCoord, S>,
) -> bool {
    match scope {
        BoardModifyScope::AnyBoard => true,
        BoardModifyScope::AdjacentToAnyPlayer => inhabited
            .iter()
            .any(|&inh| crate::hex::hex_distance(coord, inh) == 1),
        BoardModifyScope::AdjacentToSelf => state.players[state.active_player_index as usize]
            .explorer
            .is_some_and(|ex| crate::hex::hex_distance(coord, ex.pos.coord) == 1),
    }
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
            !inhabited.contains(&c)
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
pub fn move_scorer_id(state: &GameState, mv: crate::types::ActiveMoveContext) -> PlayerId {
    if mv.target_player_id != state.active_player_index
        && state.ruleset.command_mode == CommandMode::HijackScore
    {
        state.active_player_index
    } else {
        mv.target_player_id
    }
}

pub fn get_leader_ids(state: &GameState) -> Vec<PlayerId> {
    let best = state.players.iter().map(|p| p.score).max().unwrap_or(0);
    state
        .players
        .iter()
        .filter(|p| p.score == best)
        .map(|p| p.id)
        .collect()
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
    if is_skyscraper
        && let Some(existing) = board.get_mut(&coord)
    {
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

fn apply_avatar_ability(state: &mut GameState) -> Result<(), EngineError> {
    if !can_use_avatar_ability(state) {
        return Err(EngineError::InvalidAction("avatar ability unavailable"));
    }
    let a_idx = state.active_player_index as usize;
    let ability = state.players[a_idx].avatar_ability;
    state.players[a_idx].avatar_charges -= 1;
    state.turn_used_avatar = true;
    state.telemetry.avatar_abilities_used += 1;

    match ability {
        AvatarAbility::QuickStep => {
            if let GamePhase::Move(ref mut mv) = state.phase {
                mv.steps_remaining = mv.steps_remaining.saturating_add(2);
            } else {
                state.bonus_move_steps = state.bonus_move_steps.saturating_add(2);
            }
        }
        AvatarAbility::FreeReorient => {
            state.rat_race_ready_coord = None;
            if let Some(ex) = state.players[a_idx].explorer {
                state.players[a_idx].explorer = Some(ExplorerState {
                    pos: ex.pos,
                    facing: ex.facing.flip(),
                });
            }
        }
        AvatarAbility::CycleHand => {
            for _ in 0..2 {
                reshuffle_discard_if_needed(state);
                if let Some(drawn) = if state.draw_pile.is_empty() {
                    None
                } else {
                    Some(state.draw_pile.remove(0))
                } {
                    state.players[a_idx].hand.push(drawn);
                } else {
                    break;
                }
            }
        }
        AvatarAbility::Ward => {
            let n = state.players.len() as u32;
            state.players[a_idx].ward_until_turn = state.turn + n;
        }
    }
    Ok(())
}

pub(super) fn refill_crossroads_if_available(state: &mut GameState) {
    if state.ruleset.goal_swap_mode != GoalSwapMode::Crossroads3 {
        return;
    }
    while state.crossroads_cards.len() < 3 {
        reshuffle_discard_if_needed(state);
        if state.draw_pile.is_empty() {
            break;
        }
        state.crossroads_cards.push(state.draw_pile.remove(0));
    }
}

pub(super) fn perform_void_goal_swap(state: &mut GameState, mv: crate::types::ActiveMoveContext) {
    let m_idx = mv.target_player_id as usize;
    let effective_gs = if state.ruleset.void_behavior == VoidBehavior::OptionalSwap {
        state.ruleset.goal_swap_mode
    } else {
        GoalSwapMode::BlindTop
    };

    match effective_gs {
        GoalSwapMode::Crossroads3 => {
            refill_crossroads_if_available(state);
            if state.crossroads_cards.len() >= 2 {
                state.phase = GamePhase::SelectSwappedGoal {
                    player_id: mv.target_player_id,
                    source: GoalSwapSource::Crossroads,
                    mv,
                };
                return;
            } else if state.crossroads_cards.len() == 1 {
                let new_goal = state.crossroads_cards.remove(0);
                if let Some(old) = state.players[m_idx].goal_card_id {
                    state.discard_pile.push(old);
                }
                state.players[m_idx].goal_card_id = Some(new_goal);
                refill_crossroads_if_available(state);
                finish_hazard_step(state, mv, true);
                return;
            }
        }
        GoalSwapMode::Draw2Pick1 => {
            reshuffle_discard_if_needed(state);
            if !state.draw_pile.is_empty() {
                let first = state.draw_pile.remove(0);
                reshuffle_discard_if_needed(state);
                if state.draw_pile.is_empty() {
                    if let Some(old) = state.players[m_idx].goal_card_id {
                        state.discard_pile.push(old);
                    }
                    state.players[m_idx].goal_card_id = Some(first);
                    finish_hazard_step(state, mv, true);
                } else {
                    let second = state.draw_pile.remove(0);
                    state.phase = GamePhase::SelectSwappedGoal {
                        player_id: mv.target_player_id,
                        source: GoalSwapSource::Drawn(vec![first, second]),
                        mv,
                    };
                }
                return;
            }
        }
        GoalSwapMode::BlindTop => {
            reshuffle_discard_if_needed(state);
            if !state.draw_pile.is_empty() {
                let new_goal = state.draw_pile.remove(0);
                if let Some(old) = state.players[m_idx].goal_card_id {
                    state.discard_pile.push(old);
                }
                state.players[m_idx].goal_card_id = Some(new_goal);
                finish_hazard_step(state, mv, true);
                return;
            }
        }
    }

    let void_resume = ExhaustionResume::VoidGoal {
        player_id: mv.target_player_id,
        mv,
    };
    if !state.sudden_death {
        let decider = get_exhaustion_decider_id(state);
        match state.ruleset.deck_exhaustion_mode {
            DeckExhaustionMode::SuddenDeathOnly | DeckExhaustionMode::ReshuffleThenSuddenDeath => {
                invoke_sudden_death(state, void_resume);
                return;
            }
            DeckExhaustionMode::ArmageddonOnly => {
                if can_invoke_armageddon(state) {
                    invoke_armageddon(state, void_resume);
                } else {
                    invoke_sudden_death(state, void_resume);
                }
                return;
            }
            DeckExhaustionMode::SuddenDeathOrArmageddon => {
                state.phase = GamePhase::DrawExhausted {
                    decider_player_id: decider,
                    resume: void_resume,
                };
                return;
            }
            DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::NoReshuffleDraw => {}
        }
    }

    resolve_void_on_empty_deck(state, mv.target_player_id, mv);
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
            let GameAction::SetupGoal { card_id } = action else {
                return Err(EngineError::InvalidPhase("expected SetupGoal"));
            };
            let p_idx = player_index as usize;
            let Some(pos) = state.players[p_idx].hand.iter().position(|&c| c == card_id) else {
                return Err(EngineError::InvalidAction("goal card not in hand"));
            };
            state.players[p_idx].hand.remove(pos);
            state.players[p_idx].goal_card_id = Some(card_id);
            state.phase = if p_idx + 1 < state.players.len() {
                GamePhase::SetupGoal {
                    player_index: player_index + 1,
                }
            } else {
                GamePhase::SetupPlace { player_index: 0 }
            };
            Ok(())
        }
        GamePhase::SetupPlace { player_index } => {
            let GameAction::SetupPlace {
                card_id,
                coord,
                rotation,
            } = action
            else {
                return Err(EngineError::InvalidPhase("expected SetupPlace"));
            };
            let p_idx = player_index as usize;
            let Some(hpos) = state.players[p_idx].hand.iter().position(|&c| c == card_id) else {
                return Err(EngineError::InvalidAction("card not in hand"));
            };
            let Some(slot) = validate_single_placement(state, card_id, coord, rotation, true)
            else {
                return Err(EngineError::IllegalPlacement("illegal setup placement"));
            };
            let overflow = state.ruleset.placement_overflow_mode;
            if let Some(disc) = place_card_in_board(
                &mut state.board,
                card_id,
                coord,
                rotation,
                slot.is_skyscraper,
                overflow,
            ) {
                state.discard_pile.push(disc);
            }
            update_max_board(state);
            state.players[p_idx].hand.remove(hpos);
            let next_phase = if p_idx + 1 < state.players.len() {
                GamePhase::SetupPlace {
                    player_index: player_index + 1,
                }
            } else if state.ruleset.last_lap_finale {
                GamePhase::SetupExplorer {
                    player_index: (state.players.len() - 1) as PlayerId,
                }
            } else {
                GamePhase::SetupExplorer { player_index: 0 }
            };
            state.phase = next_phase.clone();

            if let GamePhase::SetupPlace {
                player_index: next_p,
            } = next_phase
                && state.ruleset.deadlock_mode == DeadlockMode::DrawTie
            {
                let next_hand = state.players[next_p as usize].hand.clone();
                if !has_any_placement_for_hand(state, &next_hand) {
                    end_in_draw(state, GameOverReason::DeadlockTie);
                }
            }
            Ok(())
        }
        GamePhase::SetupExplorer { player_index } => {
            let GameAction::SetupExplorer { pos, facing } = action else {
                return Err(EngineError::InvalidPhase("expected SetupExplorer"));
            };
            if !is_valid_tile_pos(&state.board, &state.cards, pos) {
                return Err(EngineError::IllegalTarget("invalid starting tile"));
            }
            let p_idx = player_index as usize;
            state.players[p_idx].explorer = Some(ExplorerState { pos, facing });
            let (all_placed, next_setup_idx) = if state.ruleset.last_lap_finale {
                (p_idx == 0, player_index.saturating_sub(1))
            } else {
                (p_idx + 1 >= state.players.len(), player_index + 1)
            };
            if all_placed {
                state.active_player_index = 0;
                state.turn = 1;
                start_active_turn(state);
            } else {
                state.phase = GamePhase::SetupExplorer {
                    player_index: next_setup_idx,
                };
            }
            Ok(())
        }
        GamePhase::ChooseTurnOrder => {
            if matches!(action, GameAction::UseAvatarAbility) {
                return apply_avatar_ability(state);
            }
            let GameAction::ChooseTurnOrder { order } = action else {
                return Err(EngineError::InvalidPhase("expected ChooseTurnOrder"));
            };
            match order {
                TurnOrderChoice::MoveFirst => {
                    start_move_for_active(state, AfterMove::PlayCard);
                }
                TurnOrderChoice::PlayFirst => {
                    let hand = state.players[state.active_player_index as usize]
                        .hand
                        .clone();
                    if has_any_placement_for_hand(state, &hand) {
                        state.phase = GamePhase::PlayCard {
                            is_greed_bonus: false,
                            greed_depth: 0,
                        };
                    } else {
                        start_move_for_active(state, AfterMove::EndTurn);
                    }
                }
            }
            Ok(())
        }
        GamePhase::Move(mv) => {
            if matches!(action, GameAction::UseAvatarAbility) {
                return apply_avatar_ability(state);
            }
            if matches!(action, GameAction::PauseMoveToPlay) {
                if !state.ruleset.mid_stride_play
                    || state.turn_played_card
                    || mv.controller_player_id != mv.target_player_id
                {
                    return Err(EngineError::InvalidAction("cannot pause move to play"));
                }
                let active_idx = state.active_player_index as usize;
                let hand = state.players[active_idx].hand.clone();
                if hand.is_empty() || !actions::has_any_placement_for_hand(state, &hand) {
                    return Err(EngineError::IllegalPlacement("no legal placement for mid-stride play"));
                }
                state.paused_move = Some(mv);
                state.rat_race_ready_coord = None;
                state.telemetry.mid_stride_pauses += 1;
                state.phase = GamePhase::PlayCard {
                    is_greed_bonus: false,
                    greed_depth: 0,
                };
                return Ok(());
            }
            if let GameAction::RatRaceRedirect { world_edge } = action {
                if !state.ruleset.rat_race_junction
                    || state.turn_used_rat_race
                    || mv.controller_player_id != mv.target_player_id
                    || world_edge >= 6
                {
                    return Err(EngineError::InvalidAction("rat race redirect unavailable"));
                }
                let m_idx = mv.target_player_id as usize;
                let Some(ex) = state.players[m_idx].explorer else {
                    return Err(EngineError::InvalidAction("explorer not on board"));
                };
                if state.rat_race_ready_coord != Some(ex.pos.coord)
                    || ex.facing != Facing::In
                    || world_edge == ex.pos.world_edge
                {
                    return Err(EngineError::IllegalTarget("invalid rat race redirect"));
                }
                let Some(placed) = state.board.get(&ex.pos.coord) else {
                    return Err(EngineError::IllegalTarget("missing card for rat race"));
                };
                let local_edge =
                    crate::hex::world_to_local_edge(world_edge, placed.rotation) as usize;
                if !state.card(placed.card_id).tiles[local_edge].has_outer_portal() {
                    return Err(EngineError::IllegalTarget("chosen exit has no outer portal"));
                }
                state.turn_used_rat_race = true;
                state.rat_race_ready_coord = None;
                state.telemetry.rat_race_redirects += 1;
                let next = ExplorerState {
                    pos: crate::types::TilePos {
                        coord: ex.pos.coord,
                        world_edge,
                        portal: crate::types::Portal::Outer,
                    },
                    facing: Facing::Out,
                };
                finish_valid_step(state, mv, next, None);
                return Ok(());
            }
            let GameAction::StepMove { branch } = action else {
                return Err(EngineError::InvalidPhase("expected StepMove"));
            };
            let m_idx = mv.target_player_id as usize;
            let Some(ex) = state.players[m_idx].explorer else {
                return Err(EngineError::InvalidAction("explorer not on board"));
            };

            let step = step_explorer(
                &state.board,
                &state.cards,
                ex,
                state.ruleset.effective_playmat_spec(),
            );

            match step {
                StepOutcome::DeadEnd => {
                    state.telemetry.dead_ends += 1;
                    if mv.target_player_id == state.active_player_index
                        && mv.controller_player_id == mv.target_player_id
                        && state.move_start_had_safe_neg_path
                        && state.ruleset.dead_end_penalty == 0
                    {
                        state.telemetry.dead_end_dodges += 1;
                        state.move_start_had_safe_neg_path = false;
                    }
                    let scorer_id = move_scorer_id(state, mv);
                    let s_idx = scorer_id as usize;
                    let raw_pen = state.ruleset.dead_end_penalty;
                    let pen = if (is_player_warded(state, scorer_id)
                        || is_command_penalty_shielded(state, mv.target_player_id))
                        && raw_pen < 0
                    {
                        0
                    } else {
                        raw_pen
                    };
                    if scorer_id == state.active_player_index {
                        state.turn_raw_score_delta = state.turn_raw_score_delta.saturating_add(pen);
                    } else if pen < 0 {
                        state.telemetry.command_damage_pts += (-pen) as u32;
                    }
                    let allow_neg = state.ruleset.allow_negative_scores;
                    let turn = state.turn;
                    adjust_score(&mut state.players[s_idx], pen, turn, allow_neg);
                    state.players[m_idx].explorer = Some(ExplorerState {
                        pos: ex.pos,
                        facing: ex.facing.flip(),
                    });
                    finish_hazard_step(state, mv, false);
                    Ok(())
                }
                StepOutcome::Void => {
                    state.telemetry.voids += 1;
                    let scorer_id = move_scorer_id(state, mv);
                    let s_idx = scorer_id as usize;
                    let is_hijack_command = scorer_id != mv.target_player_id;
                    if state.move_start_had_safe_path
                        && mv.target_player_id == state.active_player_index
                        && mv.controller_player_id == mv.target_player_id
                    {
                        let goal_matches = state
                            .board
                            .values()
                            .filter(|p| {
                                shares_power_with_goal(state, &state.players[m_idx], p.card_id)
                            })
                            .count();
                        if goal_matches >= 2 {
                            state.telemetry.voluntary_voids_live_goal += 1;
                            state.move_start_had_safe_path = false;
                        }
                    }
                    let raw_vp = state.ruleset.void_points;
                    if raw_vp != 0 {
                        let vp = if (is_player_warded(state, scorer_id)
                            || is_command_penalty_shielded(state, mv.target_player_id))
                            && raw_vp < 0
                        {
                            0
                        } else {
                            raw_vp
                        };
                        if scorer_id == state.active_player_index {
                            state.turn_raw_score_delta =
                                state.turn_raw_score_delta.saturating_add(vp);
                        } else if vp < 0 {
                            state.telemetry.command_damage_pts += (-vp) as u32;
                        }
                        let allow_neg = state.ruleset.allow_negative_scores;
                        let turn = state.turn;
                        adjust_score(&mut state.players[s_idx], vp, turn, allow_neg);
                        if check_victory_after_score(state, scorer_id) {
                            return Ok(());
                        }
                    }
                    state.players[m_idx].explorer = Some(ExplorerState {
                        pos: ex.pos,
                        facing: ex.facing.flip(),
                    });
                    if is_hijack_command {
                        finish_hazard_step(state, mv, true);
                        return Ok(());
                    }
                    match state.ruleset.void_behavior {
                        VoidBehavior::KeepGoal => {
                            finish_hazard_step(state, mv, true);
                            Ok(())
                        }
                        VoidBehavior::OptionalSwap => {
                            reshuffle_discard_if_needed(state);
                            let has_swap_pool = !state.draw_pile.is_empty()
                                || (state.ruleset.goal_swap_mode == GoalSwapMode::Crossroads3
                                    && !state.crossroads_cards.is_empty());
                            if has_swap_pool || !state.sudden_death {
                                state.phase = GamePhase::ChooseVoidGoal {
                                    player_id: mv.target_player_id,
                                    mv,
                                };
                            } else {
                                state.telemetry.void_goal_keeps += 1;
                                finish_hazard_step(state, mv, true);
                            }
                            Ok(())
                        }
                        VoidBehavior::ReplaceGoal => {
                            perform_void_goal_swap(state, mv);
                            Ok(())
                        }
                    }
                }
                StepOutcome::Move {
                    next,
                    entered_coord,
                } => {
                    finish_valid_step(state, mv, next, entered_coord);
                    Ok(())
                }
                StepOutcome::Choice { options } => {
                    let chosen = options
                        .into_iter()
                        .find(|o| Some(o.branch) == branch)
                        .ok_or(EngineError::InvalidAction("invalid fork branch"))?;
                    finish_valid_step(state, mv, chosen.next, chosen.entered_coord);
                    Ok(())
                }
            }
        }
        GamePhase::ChooseVoidGoal { mv, .. } => {
            let GameAction::ChooseVoidGoal { swap_goal } = action else {
                return Err(EngineError::InvalidPhase("expected ChooseVoidGoal"));
            };
            if swap_goal {
                state.telemetry.void_goal_swaps += 1;
                perform_void_goal_swap(state, mv);
            } else {
                state.telemetry.void_goal_keeps += 1;
                finish_hazard_step(state, mv, true);
            }
            Ok(())
        }
        GamePhase::SelectSwappedGoal {
            player_id,
            source,
            mv,
        } => {
            let GameAction::SelectSwappedGoal { card_id } = action else {
                return Err(EngineError::InvalidPhase("expected SelectSwappedGoal"));
            };
            let m_idx = player_id as usize;
            match source {
                GoalSwapSource::Crossroads => {
                    let Some(cpos) = state.crossroads_cards.iter().position(|&c| c == card_id)
                    else {
                        return Err(EngineError::IllegalTarget("card not in crossroads"));
                    };
                    state.crossroads_cards.remove(cpos);
                    if let Some(old) = state.players[m_idx].goal_card_id {
                        state.discard_pile.push(old);
                    }
                    state.players[m_idx].goal_card_id = Some(card_id);
                    refill_crossroads_if_available(state);
                    finish_hazard_step(state, mv, true);
                }
                GoalSwapSource::Drawn(mut cands) => {
                    let Some(cpos) = cands.iter().position(|&c| c == card_id) else {
                        return Err(EngineError::IllegalTarget("card not in drawn goal choices"));
                    };
                    cands.remove(cpos);
                    if let Some(old) = state.players[m_idx].goal_card_id {
                        state.discard_pile.push(old);
                    }
                    state.discard_pile.extend(cands);
                    state.players[m_idx].goal_card_id = Some(card_id);
                    if mv.after_move == AfterMove::ChapterPivotEndTurn {
                        scoring::finish_advance_turn(state);
                    } else {
                        finish_hazard_step(state, mv, true);
                    }
                }
            }
            Ok(())
        }
        GamePhase::PlayCard {
            is_greed_bonus,
            greed_depth,
        } => {
            if matches!(action, GameAction::UseAvatarAbility) {
                return apply_avatar_ability(state);
            }
            if let GameAction::GreedReinventGoal { card_id } = action {
                if !is_greed_bonus || !state.ruleset.greed_reinvention {
                    return Err(EngineError::InvalidAction("greed reinvention not active"));
                }
                let a_idx = state.active_player_index as usize;
                let Some(hpos) = state.players[a_idx].hand.iter().position(|&c| c == card_id)
                else {
                    return Err(EngineError::InvalidAction("reinvention card not in hand"));
                };
                state.players[a_idx].hand.remove(hpos);
                if let Some(old_goal) = state.players[a_idx].goal_card_id {
                    state.discard_pile.push(old_goal);
                }
                state.players[a_idx].goal_card_id = Some(card_id);
                let reinv_powers = state.card(card_id).powers;
                state.telemetry.hand_cards_played[reinv_powers[0].index()] += 1;
                state.telemetry.hand_cards_played[reinv_powers[1].index()] += 1;
                state.telemetry.greed_reinventions += 1;
                state.side_hustle_followup = None;
                powers::finish_after_power(state, true);
                return Ok(());
            }
            let GameAction::PlayCard {
                card_id,
                coord,
                rotation,
            } = action
            else {
                return Err(EngineError::InvalidPhase("expected PlayCard"));
            };
            let a_idx = state.active_player_index as usize;
            let Some(hpos) = state.players[a_idx].hand.iter().position(|&c| c == card_id) else {
                return Err(EngineError::InvalidAction("card not in hand"));
            };
            let Some(slot) = validate_single_placement(state, card_id, coord, rotation, false)
            else {
                return Err(EngineError::IllegalPlacement("illegal play-card placement"));
            };
            let overflow = state.ruleset.placement_overflow_mode;
            if let Some(disc) = place_card_in_board(
                &mut state.board,
                card_id,
                coord,
                rotation,
                slot.is_skyscraper,
                overflow,
            ) {
                state.discard_pile.push(disc);
            }
            update_max_board(state);
            state.players[a_idx].hand.remove(hpos);
            let played_powers = state.card(card_id).powers;
            state.telemetry.hand_cards_played[played_powers[0].index()] += 1;
            state.telemetry.hand_cards_played[played_powers[1].index()] += 1;
            state.turn_played_card = true;
            state.phase = GamePhase::ChoosePower {
                played_card_id: card_id,
                is_greed_bonus,
                greed_depth,
                luck_chain: None,
            };
            Ok(())
        }
        GamePhase::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
            luck_chain,
        } => {
            if matches!(action, GameAction::DeclinePower) {
                if !state.ruleset.optional_power {
                    return Err(EngineError::InvalidAction("power use is mandatory"));
                }
                if luck_chain.is_none() {
                    let card_powers = state.card(played_card_id).powers;
                    state.telemetry.power_offered[card_powers[0].index()] += 1;
                    state.telemetry.power_offered[card_powers[1].index()] += 1;
                }
                state.telemetry.powers_declined += 1;
                powers::finish_after_power(state, is_greed_bonus);
                return Ok(());
            }
            let GameAction::ChoosePower { power } = action else {
                return Err(EngineError::InvalidPhase("expected ChoosePower"));
            };
            let card_powers = state.card(played_card_id).powers;
            if !state.card(played_card_id).has_power(power) {
                return Err(EngineError::InvalidAction("power not on played card"));
            }
            if let Some(lc) = luck_chain {
                let is_side_hustle = lc
                    .chain_sources
                    .contains(&PowerSourceKey::Played(played_card_id));
                let src = PowerSourceKey::Luck(played_card_id);
                let pseudo_parent = PendingPowerContext {
                    power: Power::Luck,
                    source_key: src,
                    chain_sources: lc.chain_sources.clone(),
                    chain_powers_mask: lc.chain_powers_mask,
                    greed_depth,
                };
                if is_side_hustle {
                    if state.ruleset.is_power_disabled(power)
                        || (lc.chain_powers_mask & power.bit()) != 0
                    {
                        return Err(EngineError::IllegalTarget(
                            "side hustle cannot repeat first power or use disabled power",
                        ));
                    }
                } else if !actions::can_chain_into_power(&state.ruleset, &pseudo_parent, src, power)
                {
                    return Err(EngineError::IllegalTarget("illegal top-deck luck chain"));
                }
                let mut chain_sources = lc.chain_sources;
                chain_sources.push(src);
                let child = PendingPowerContext {
                    power,
                    source_key: src,
                    chain_sources,
                    chain_powers_mask: lc.chain_powers_mask | power.bit(),
                    greed_depth,
                };
                if !actions::power_is_live(state, &child) {
                    return Err(EngineError::IllegalTarget("top-deck luck power is dead"));
                }
                state.phase = GamePhase::ResolvePower {
                    pending: child,
                    is_greed_bonus,
                };
                return Ok(());
            }
            state.telemetry.power_offered[card_powers[0].index()] += 1;
            state.telemetry.power_offered[card_powers[1].index()] += 1;
            state.telemetry.power_chosen[power.index()] += 1;
            if !is_greed_bonus && state.side_hustle_followup.is_none() {
                let side_ok = match state.ruleset.side_hustle_mode {
                    crate::types::SideHustleMode::Off => false,
                    crate::types::SideHustleMode::LuckOnly => power == Power::Luck,
                    crate::types::SideHustleMode::KnowHowOnly => power == Power::KnowHow,
                    crate::types::SideHustleMode::GreedOnly => power == Power::Greed,
                };
                if side_ok {
                    let other = if card_powers[0] == power {
                        card_powers[1]
                    } else {
                        card_powers[0]
                    };
                    state.side_hustle_followup = Some((played_card_id, other, power.bit()));
                }
            }
            if power == Power::Luck {
                ensure_draw_pile_for_luck(state);
            }
            let src = PowerSourceKey::Played(played_card_id);
            state.phase = GamePhase::ResolvePower {
                pending: PendingPowerContext {
                    power,
                    source_key: src,
                    chain_sources: vec![src],
                    chain_powers_mask: power.bit(),
                    greed_depth,
                },
                is_greed_bonus,
            };
            Ok(())
        }
        GamePhase::ResolvePower {
            pending,
            is_greed_bonus,
        } => apply_power_action(state, &pending, is_greed_bonus, action),
        GamePhase::TrimHand { max_hand, resume } => {
            let GameAction::DiscardHandCard { card_id } = action else {
                return Err(EngineError::InvalidPhase("expected DiscardHandCard"));
            };
            let a_idx = state.active_player_index as usize;
            let Some(hpos) = state.players[a_idx].hand.iter().position(|&c| c == card_id) else {
                return Err(EngineError::IllegalTarget("discard card not in hand"));
            };
            state.players[a_idx].hand.remove(hpos);
            state.discard_pile.push(card_id);
            if state.players[a_idx].hand.len() <= max_hand as usize {
                scoring::complete_post_draw_resume(state, resume);
            }
            Ok(())
        }
        GamePhase::DrawExhausted { resume, .. } => {
            let GameAction::ChooseExhaustion { mode } = action else {
                return Err(EngineError::InvalidPhase("expected ChooseExhaustion"));
            };
            match mode {
                ExhaustionChoice::Armageddon => {
                    if !can_invoke_armageddon(state) {
                        return Err(EngineError::InvalidAction("armageddon unavailable"));
                    }
                    invoke_armageddon(state, resume);
                }
                ExhaustionChoice::SuddenDeath => invoke_sudden_death(state, resume),
            }
            Ok(())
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


pub fn validate_invariants(state: &GameState) -> Vec<String> {
    let mut violations = Vec::new();
    let total_cards = state.cards.len();
    let mut seen = vec![false; total_cards];
    let mut seen_count = 0usize;

    let mut mark = |id: CardId, zone: &str, violations: &mut Vec<String>| {
        if id == 0 || (id as usize) > total_cards {
            violations.push(format!("Invalid card id {id} in {zone}"));
            return;
        }
        let idx = (id - 1) as usize;
        if seen[idx] {
            violations.push(format!("Duplicate card {id} in {zone}"));
        } else {
            seen[idx] = true;
            seen_count += 1;
        }
    };

    for &id in &state.draw_pile {
        mark(id, "draw_pile", &mut violations);
    }
    for &id in &state.discard_pile {
        mark(id, "discard_pile", &mut violations);
    }
    for &id in &state.crossroads_cards {
        mark(id, "crossroads_cards", &mut violations);
    }
    if let GamePhase::SelectSwappedGoal {
        source: GoalSwapSource::Drawn(ref cands),
        ..
    } = state.phase
    {
        for &id in cands {
            mark(id, "drawn_goal_candidates", &mut violations);
        }
    }
    for placed in state.board.values() {
        mark(placed.card_id, "board", &mut violations);
        for &u in placed.under_stack_slice() {
            mark(u, "under_stack", &mut violations);
        }
    }
    let is_setup = matches!(
        state.phase,
        GamePhase::SetupGoal { .. }
            | GamePhase::SetupPlace { .. }
            | GamePhase::SetupExplorer { .. }
    );
    let active_max_hand: usize = match state.phase {
        GamePhase::TrimHand { .. } | GamePhase::DrawExhausted { .. } => usize::MAX,
        GamePhase::PlayCard {
            is_greed_bonus: true,
            ..
        } => 4,
        GamePhase::SetupGoal { .. }
        | GamePhase::SetupPlace { .. }
        | GamePhase::SetupExplorer { .. }
        | GamePhase::ChooseTurnOrder
        | GamePhase::Move(_)
        | GamePhase::ChooseVoidGoal { .. }
        | GamePhase::SelectSwappedGoal { .. }
        | GamePhase::PlayCard {
            is_greed_bonus: false,
            ..
        }
        | GamePhase::ChoosePower { .. }
        | GamePhase::ResolvePower { .. }
        | GamePhase::GameOver { .. } => 3,
    };
    if let GamePhase::ResolvePower { ref pending, .. } = state.phase
        && state.ruleset.is_power_disabled(pending.power)
    {
        violations.push(format!(
            "Disabled power {:?} entered ResolvePower",
            pending.power
        ));
    }
    for (coord, placed) in state.board.iter() {
        match state.board.get(coord) {
            Some(found) if found.card_id == placed.card_id => {}
            _ => violations.push(format!("BoardMap grid/entries mismatch at {coord:?}")),
        }
    }
    for p in &state.players {
        if let Some(gid) = p.goal_card_id {
            mark(gid, "goal", &mut violations);
        }
        for &cid in &p.hand {
            mark(cid, "hand", &mut violations);
        }
        let mut max_allowed = if p.id == state.active_player_index {
            active_max_hand
        } else {
            3
        };
        if p.id == state.active_player_index
            && state.turn_used_avatar
            && p.avatar_ability == AvatarAbility::CycleHand
            && max_allowed < 6
        {
            max_allowed += 2;
        }
        if !is_setup && p.hand.len() > max_allowed {
            violations.push(format!(
                "Player {} exceeded {max_allowed}-card hand cap ({}) in phase {:?}",
                p.id,
                p.hand.len(),
                state.phase
            ));
        }
        if let Some(ex) = p.explorer
            && !is_valid_tile_pos(&state.board, &state.cards, ex.pos)
        {
            violations.push(format!("Player {} stands on invalid tile", p.id));
        }
        if !state.ruleset.allow_negative_scores && p.score < 0 {
            violations.push(format!("Player {} negative score {}", p.id, p.score));
        }
    }

    if seen_count != total_cards {
        violations.push(format!("Card conservation: saw {seen_count}/{total_cards}"));
    }
    if !matches!(state.phase, GamePhase::GameOver { .. }) && get_legal_actions(state, 1).is_empty()
    {
        violations.push(format!("Deadlock: 0 legal actions in {:?}", state.phase));
    }

    violations
}

