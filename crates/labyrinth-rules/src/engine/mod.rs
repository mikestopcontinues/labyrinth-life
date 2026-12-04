mod actions;
mod powers;
mod scoring;

pub use actions::get_legal_actions;

use crate::graph::{is_valid_tile_pos, step_explorer, StepOutcome};
use crate::types::{
    default_canonical_deck, ActiveMoveContext, AfterMove, CardDef, DeadlockMode,
    DeckExhaustionMode, EngineError, ExhaustionChoice, ExhaustionResume, ExplorerState, GameAction,
    GameOverReason, GamePhase, GameState, GameTelemetry, HexCoord, PendingPowerContext, PlacedCard,
    PlacementOverflowMode, PlayerId, PlayerState, PowerSourceKey, RulesetConfig,
};
use actions::{get_legal_placements_for_card, has_any_placement_for_hand};
use labyrinth_deck::{hash_seed, shuffle_with_rng, CardId, DeckGenerationConfig, EdgeIdx};
use powers::apply_power_action;
use scoring::{
    adjust_score, can_invoke_armageddon, end_in_draw, finish_move_phase, finish_valid_step,
    invoke_armageddon, invoke_sudden_death, reshuffle_discard_if_needed,
    resolve_void_on_empty_deck,
};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

pub const DEFAULT_TARGET_POINTS: i16 = 7;

pub fn create_game(
    seed: &str,
    player_count: usize,
    target_points: i16,
    ruleset: RulesetConfig,
    prebuilt_deck: Option<Arc<[CardDef]>>,
) -> GameState {
    assert!(
        (2..=6).contains(&player_count),
        "player_count must be 2..=6, got {player_count}"
    );

    let cards = prebuilt_deck
        .unwrap_or_else(|| default_canonical_deck(seed, DeckGenerationConfig::default()).0);

    let ids: Vec<CardId> = (1..=(cards.len() as CardId)).collect();
    let (mut draw_pile, rng_state) = shuffle_with_rng(&ids, hash_seed(&format!("shuffle:{seed}")));

    let hand_size = ruleset.initial_hand_size as usize;
    let mut players = Vec::with_capacity(player_count);
    for idx in 0..player_count {
        let hand: Vec<CardId> = draw_pile.drain(0..hand_size).collect();
        players.push(PlayerState {
            id: idx as PlayerId,
            score: 0,
            goal_card_id: None,
            hand,
            explorer: None,
            last_score_change_turn: 0,
        });
    }

    GameState {
        rng_state,
        ruleset: Arc::new(ruleset),
        target_points,
        cards,
        draw_pile,
        discard_pile: Vec::new(),
        board: BTreeMap::new(),
        players,
        active_player_index: 0,
        turn: 0,
        sudden_death: false,
        phase: GamePhase::SetupGoal { player_index: 0 },
        telemetry: GameTelemetry::default(),
    }
}

#[inline]
pub fn get_acting_player_index(state: &GameState) -> Option<PlayerId> {
    match &state.phase {
        GamePhase::SetupGoal { player_index }
        | GamePhase::SetupPlace { player_index }
        | GamePhase::SetupExplorer { player_index } => Some(*player_index),
        GamePhase::Move(mv) => Some(mv.controller_player_id),
        GamePhase::PlayCard { .. }
        | GamePhase::ChoosePower { .. }
        | GamePhase::ResolvePower { .. } => Some(state.active_player_index),
        GamePhase::DrawExhausted {
            decider_player_id, ..
        } => Some(*decider_player_id),
        GamePhase::GameOver { .. } => None,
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
pub fn shares_power_with_goal(state: &GameState, player: &PlayerState, card_id: CardId) -> bool {
    let Some(goal_id) = player.goal_card_id else {
        return false;
    };
    (state.card(goal_id).power_mask() & state.card(card_id).power_mask()) != 0
}

#[inline]

pub(super) fn place_card_in_board(
    board: &mut BTreeMap<HexCoord, PlacedCard>,
    card_id: CardId,
    coord: HexCoord,
    rotation: EdgeIdx,
    is_skyscraper: bool,
    overflow_mode: PlacementOverflowMode,
) -> Option<CardId> {
    if is_skyscraper {
        if let Some(existing) = board.get_mut(&coord) {
            match overflow_mode {
                PlacementOverflowMode::ReplaceToDiscard => {
                    let old_id = existing.card_id;
                    existing.card_id = card_id;
                    existing.rotation = rotation;
                    return Some(old_id);
                }
                PlacementOverflowMode::Stack => {
                    let old_id = existing.card_id;
                    existing.under_stack.insert(0, old_id);
                    existing.card_id = card_id;
                    existing.rotation = rotation;
                    return None;
                }
            }
        }
    }
    board.insert(
        coord,
        PlacedCard {
            card_id,
            coord,
            rotation,
            under_stack: Vec::new(),
        },
    );
    None
}

pub(super) fn remove_card_from_board(board: &mut BTreeMap<HexCoord, PlacedCard>, coord: HexCoord) -> CardId {
    let existing = board.get_mut(&coord).expect("card must exist at coord");
    let removed = existing.card_id;
    if !existing.under_stack.is_empty() {
        existing.card_id = existing.under_stack.remove(0);
    } else {
        board.remove(&coord);
    }
    removed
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
    match phase {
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
            let legal = get_legal_placements_for_card(state, card_id, usize::MAX);
            let Some(slot) = legal
                .into_iter()
                .find(|s| s.coord == coord && s.rotation == rotation)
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
            } else {
                GamePhase::SetupExplorer { player_index: 0 }
            };
            state.phase = next_phase.clone();

            if let GamePhase::SetupPlace {
                player_index: next_p,
            } = next_phase
            {
                if state.ruleset.deadlock_mode == DeadlockMode::DrawTie {
                    let next_hand = state.players[next_p as usize].hand.clone();
                    if !has_any_placement_for_hand(state, &next_hand) {
                        end_in_draw(state, GameOverReason::DeadlockTie);
                    }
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
            let all_placed = p_idx + 1 >= state.players.len();
            if all_placed {
                state.active_player_index = 0;
                state.turn = 1;
                state.phase = GamePhase::Move(ActiveMoveContext {
                    target_player_id: 0,
                    controller_player_id: 0,
                    steps_remaining: state.ruleset.steps_per_move,
                    after_move: AfterMove::PlayCard,
                });
            } else {
                state.phase = GamePhase::SetupExplorer {
                    player_index: player_index + 1,
                };
            }
            Ok(())
        }
        GamePhase::Move(mv) => {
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
                state.ruleset.effective_playmat_radius(),
            );

            match step {
                StepOutcome::DeadEnd => {
                    state.telemetry.dead_ends += 1;
                    let pen = state.ruleset.dead_end_penalty;
                    let allow_neg = state.ruleset.allow_negative_scores;
                    let turn = state.turn;
                    adjust_score(&mut state.players[m_idx], pen, turn, allow_neg);
                    state.players[m_idx].explorer = Some(ExplorerState {
                        pos: ex.pos,
                        facing: ex.facing.flip(),
                    });
                    finish_move_phase(state, mv);
                    Ok(())
                }
                StepOutcome::Void => {
                    state.telemetry.voids += 1;
                    state.players[m_idx].explorer = Some(ExplorerState {
                        pos: ex.pos,
                        facing: ex.facing.flip(),
                    });
                    reshuffle_discard_if_needed(state);

                    if !state.draw_pile.is_empty() {
                        let new_goal = state.draw_pile.remove(0);
                        if let Some(old) = state.players[m_idx].goal_card_id {
                            state.discard_pile.push(old);
                        }
                        state.players[m_idx].goal_card_id = Some(new_goal);
                        finish_move_phase(state, mv);
                        return Ok(());
                    }

                    let void_resume = ExhaustionResume::VoidGoal {
                        player_id: mv.target_player_id,
                        mv,
                    };
                    if !state.sudden_death {
                        let decider = get_exhaustion_decider_id(state);
                        match state.ruleset.deck_exhaustion_mode {
                            DeckExhaustionMode::SuddenDeathOnly
                            | DeckExhaustionMode::ReshuffleThenSuddenDeath => {
                                invoke_sudden_death(state, void_resume);
                                return Ok(());
                            }
                            DeckExhaustionMode::ArmageddonOnly => {
                                if can_invoke_armageddon(state) {
                                    invoke_armageddon(state, void_resume);
                                } else {
                                    invoke_sudden_death(state, void_resume);
                                }
                                return Ok(());
                            }
                            DeckExhaustionMode::SuddenDeathOrArmageddon => {
                                state.phase = GamePhase::DrawExhausted {
                                    decider_player_id: decider,
                                    resume: void_resume,
                                };
                                return Ok(());
                            }
                            _ => {}
                        }
                    }

                    resolve_void_on_empty_deck(state, mv.target_player_id, mv);
                    Ok(())
                }
                StepOutcome::Move {
                    next,
                    entered_coord,
                } => finish_valid_step(state, mv, next, entered_coord),
                StepOutcome::Choice { options } => {
                    let chosen = options
                        .into_iter()
                        .find(|o| Some(o.branch) == branch)
                        .ok_or(EngineError::InvalidAction("invalid fork branch"))?;
                    finish_valid_step(state, mv, chosen.next, chosen.entered_coord)
                }
            }
        }
        GamePhase::PlayCard {
            is_greed_bonus,
            greed_depth,
        } => {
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
            let legal = get_legal_placements_for_card(state, card_id, usize::MAX);
            let Some(slot) = legal
                .into_iter()
                .find(|s| s.coord == coord && s.rotation == rotation)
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
            state.phase = GamePhase::ChoosePower {
                played_card_id: card_id,
                is_greed_bonus,
                greed_depth,
            };
            Ok(())
        }
        GamePhase::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
        } => {
            let GameAction::ChoosePower { power } = action else {
                return Err(EngineError::InvalidPhase("expected ChoosePower"));
            };
            if !state.card(played_card_id).has_power(power) {
                return Err(EngineError::InvalidAction("power not on played card"));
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
    }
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
    for placed in state.board.values() {
        mark(placed.card_id, "board", &mut violations);
        for &u in &placed.under_stack {
            mark(u, "under_stack", &mut violations);
        }
    }
    for p in &state.players {
        if let Some(gid) = p.goal_card_id {
            mark(gid, "goal", &mut violations);
        }
        for &cid in &p.hand {
            mark(cid, "hand", &mut violations);
        }
        if let Some(ex) = p.explorer {
            if !is_valid_tile_pos(&state.board, &state.cards, ex.pos) {
                violations.push(format!("Player {} stands on invalid tile", p.id));
            }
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

