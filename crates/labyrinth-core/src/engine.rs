use crate::deck::{DeckGenerationConfig, generate_canonical_deck, hash_seed, shuffle_with_rng};
use crate::graph::{
    StepOutcome, get_all_board_tiles, get_candidate_placement_coords, get_stealth_shortcuts,
    has_any_path_connection_at, is_board_connectivity_valid, is_valid_tile_pos, step_explorer,
};
use crate::hex::ALL_EDGES;
use crate::types::{
    ActiveMoveContext, AfterMove, CardDef, CardId, CommandController, ConnectivityMode,
    DeadlockMode, DeckExhaustionMode, EdgeIdx, EngineError, ExhaustionChoice, ExhaustionResume,
    ExplorerState, Facing, GameAction, GameOverReason, GamePhase, GameState, GameTelemetry,
    HexCoord, PendingPowerContext, PlacedCard, PlacementOverflowMode, PlayerId, PlayerState, Power,
    PowerChainMode, PowerSourceKey, RulesetConfig, StealthScoring, VoidOnEmptyDeck,
};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

pub const DEFAULT_TARGET_POINTS: i16 = 7;

pub fn create_game(
    seed: &str,
    player_count: usize,
    target_points: i16,
    ruleset: RulesetConfig,
    prebuilt_deck: Option<Arc<[CardDef; 120]>>,
) -> GameState {
    assert!(
        (2..=6).contains(&player_count),
        "player_count must be 2..=6, got {player_count}"
    );

    let cards = prebuilt_deck
        .unwrap_or_else(|| generate_canonical_deck(seed, DeckGenerationConfig::default()).0);

    let ids: Vec<CardId> = (1..=120).collect();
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
fn adjust_score(player: &mut PlayerState, delta: i16, turn: u32, allow_negative: bool) -> i16 {
    let raw = player.score + delta;
    let next = if allow_negative { raw } else { raw.max(0) };
    let applied = next - player.score;
    player.score = next;
    if applied != 0 {
        player.last_score_change_turn = turn;
    }
    applied
}

fn place_card_in_board(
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

fn remove_card_from_board(board: &mut BTreeMap<HexCoord, PlacedCard>, coord: HexCoord) -> CardId {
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
fn can_chain_into_power(
    ruleset: &RulesetConfig,
    pending: &PendingPowerContext,
    next_source: PowerSourceKey,
    next_power: Power,
) -> bool {
    if ruleset.is_power_disabled(next_power) {
        return false;
    }
    if let Some(max_d) = ruleset.max_chain_depth {
        if pending.chain_sources.len() >= max_d as usize {
            return false;
        }
    }
    match ruleset.power_chain_mode {
        PowerChainMode::NoRepeatSource => !pending.chain_sources.contains(&next_source),
        PowerChainMode::NoRepeatPower => (pending.chain_powers_mask & next_power.bit()) == 0,
        PowerChainMode::MaxDepth => true,
    }
}

#[inline]
fn can_invoke_armageddon(state: &GameState) -> bool {
    !get_uninhabited_coords(state).is_empty() || !state.discard_pile.is_empty()
}

fn reshuffle_discard_if_needed(state: &mut GameState) {
    let allows = matches!(
        state.ruleset.deck_exhaustion_mode,
        DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::ReshuffleThenSuddenDeath
    );
    if !allows || !state.draw_pile.is_empty() || state.discard_pile.is_empty() {
        return;
    }
    let (shuffled, next_rng) = shuffle_with_rng(&state.discard_pile, state.rng_state);
    state.rng_state = next_rng;
    state.draw_pile = shuffled;
    state.discard_pile.clear();
    state.telemetry.reshuffles += 1;
}

#[derive(Debug, Clone, Copy)]
struct PlacementSlot {
    coord: HexCoord,
    rotation: EdgeIdx,
    is_skyscraper: bool,
}

fn get_legal_placements_for_card(
    state: &GameState,
    card_id: CardId,
    limit: usize,
) -> Vec<PlacementSlot> {
    let inhabited = get_inhabited_coords(state);
    let effective_radius = state.ruleset.effective_board_radius();
    let playmat_radius = state.ruleset.effective_playmat_radius();
    let (coords, is_skyscraper) =
        get_candidate_placement_coords(&state.board, &inhabited, effective_radius);
    let board_empty = state.board.is_empty();
    let touched_only = state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly;

    let evaluate_coords = |candidate_coords: &[HexCoord], stack_mode: bool| -> Vec<PlacementSlot> {
        let mut found = Vec::new();
        for &coord in candidate_coords {
            for rotation in ALL_EDGES {
                let valid = if board_empty {
                    true
                } else if touched_only {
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
                };
                if valid {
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

    let primary = evaluate_coords(&coords, is_skyscraper);
    if !primary.is_empty() || is_skyscraper {
        return primary;
    }

    if effective_radius.is_some() {
        let stackable: Vec<HexCoord> = state
            .board
            .keys()
            .copied()
            .filter(|c| !inhabited.contains(c))
            .collect();
        let stacked = evaluate_coords(&stackable, true);
        if !stacked.is_empty() {
            return stacked;
        }
    }

    if state.ruleset.deadlock_mode == DeadlockMode::FallbackPlace && !coords.is_empty() {
        let mut reopen = Vec::new();
        for &coord in &coords {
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

fn has_any_placement_for_hand(state: &GameState, hand: &[CardId]) -> bool {
    hand.iter()
        .any(|&cid| !get_legal_placements_for_card(state, cid, 1).is_empty())
}

fn is_maze_sealed_deadlock(state: &GameState) -> bool {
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

fn get_legal_power_actions(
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
    let playmat_radius = state.ruleset.effective_playmat_radius();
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
                if other.id == active.id {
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
                if other.id == active.id || other.explorer.is_none() {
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
            for coord in get_uninhabited_coords(state) {
                let placed = &state.board[&coord];
                for rotation in ALL_EDGES {
                    if rotation == placed.rotation {
                        continue;
                    }
                    let valid = if touched_only {
                        has_any_path_connection_at(
                            &state.board,
                            &state.cards,
                            placed.card_id,
                            coord,
                            rotation,
                            None,
                            None,
                            playmat_radius,
                        )
                    } else {
                        let mut nb = state.board.clone();
                        nb.get_mut(&coord).unwrap().rotation = rotation;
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
            let uninhabited = get_uninhabited_coords(state);
            let inhabited = get_inhabited_coords(state);
            'outer_brawn: for from in uninhabited {
                let from_placed = &state.board[&from];
                let has_under = !from_placed.under_stack.is_empty();
                let mut without = state.board.clone();
                let removed_id = remove_card_from_board(&mut without, from);
                let (coords, is_sky) =
                    get_candidate_placement_coords(&without, &inhabited, effective_radius);
                for to in coords {
                    if to == from {
                        continue;
                    }
                    for rotation in ALL_EDGES {
                        let valid = if touched_only && !has_under {
                            has_any_path_connection_at(
                                &state.board,
                                &state.cards,
                                removed_id,
                                to,
                                rotation,
                                Some(from),
                                None,
                                playmat_radius,
                            )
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
            let uninhabited = get_uninhabited_coords(state);
            'outer_dev: for i in 0..uninhabited.len() {
                let ca = uninhabited[i];
                let pa = &state.board[&ca];
                for j in (i + 1)..uninhabited.len() {
                    let cb = uninhabited[j];
                    let pb = &state.board[&cb];
                    for rot_a in ALL_EDGES {
                        for rot_b in ALL_EDGES {
                            let valid = if touched_only {
                                has_any_path_connection_at(
                                    &state.board,
                                    &state.cards,
                                    pb.card_id,
                                    ca,
                                    rot_a,
                                    None,
                                    Some((cb, pa.card_id, rot_b)),
                                    playmat_radius,
                                ) && has_any_path_connection_at(
                                    &state.board,
                                    &state.cards,
                                    pa.card_id,
                                    cb,
                                    rot_b,
                                    None,
                                    Some((ca, pb.card_id, rot_a)),
                                    playmat_radius,
                                )
                            } else {
                                let mut nb = state.board.clone();
                                nb.get_mut(&ca).unwrap().card_id = pb.card_id;
                                nb.get_mut(&ca).unwrap().rotation = rot_a;
                                nb.get_mut(&cb).unwrap().card_id = pa.card_id;
                                nb.get_mut(&cb).unwrap().rotation = rot_b;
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
        Power::Creativity => {
            let uninhabited = get_uninhabited_coords(state);
            'outer_creat: for &hand_card_id in &active.hand {
                for &target in &uninhabited {
                    for rotation in ALL_EDGES {
                        let valid = if touched_only {
                            has_any_path_connection_at(
                                &state.board,
                                &state.cards,
                                hand_card_id,
                                target,
                                rotation,
                                None,
                                None,
                                playmat_radius,
                            )
                        } else {
                            let mut nb = state.board.clone();
                            let entry = nb.get_mut(&target).unwrap();
                            entry.card_id = hand_card_id;
                            entry.rotation = rotation;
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
            for coord in get_uninhabited_coords(state) {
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
        Power::Luck => {
            if !active.hand.is_empty()
                || !state.draw_pile.is_empty()
                || !state.discard_pile.is_empty()
                || !state.sudden_death
            {
                actions.push(GameAction::PowerLuck);
            }
        }
        Power::Philosophy => {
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
                for p in goal.powers {
                    if can_chain_into_power(&state.ruleset, pending, src, p) {
                        actions.push(GameAction::PowerFaith { power: p });
                    }
                }
            }
        }
        Power::Wit => {
            if let Some(ex) = active.explorer {
                if let Some(placed) = state.board.get(&ex.pos.coord) {
                    let card = state.card(placed.card_id);
                    let src = PowerSourceKey::Wit(ex.pos.coord);
                    for p in card.powers {
                        if can_chain_into_power(&state.ruleset, pending, src, p) {
                            actions.push(GameAction::PowerWit { power: p });
                        }
                    }
                }
            }
        }
        Power::Greed => {
            let can_play = !active.hand.is_empty()
                || !state.draw_pile.is_empty()
                || (matches!(
                    state.ruleset.deck_exhaustion_mode,
                    DeckExhaustionMode::ReshuffleDiscard
                        | DeckExhaustionMode::ReshuffleThenSuddenDeath
                ) && !state.discard_pile.is_empty())
                || (state.ruleset.deck_exhaustion_mode == DeckExhaustionMode::ArmageddonOnly
                    && can_invoke_armageddon(state))
                || (state.ruleset.deck_exhaustion_mode
                    == DeckExhaustionMode::SuddenDeathOrArmageddon
                    && !state.sudden_death);
            let within = state
                .ruleset
                .greed_chain_limit
                .map_or(true, |lim| pending.greed_depth < lim);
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
                        actions.push(GameAction::PowerLust {
                            hand_card_id: cid,
                            power: p,
                        });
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
            for &card_id in &player.hand {
                let rem = limit.saturating_sub(actions.len());
                if rem == 0 {
                    break;
                }
                for slot in get_legal_placements_for_card(state, card_id, rem) {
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
        GamePhase::Move(mv) => {
            let Some(ex) = state.players[mv.target_player_id as usize].explorer else {
                return Vec::new();
            };
            match step_explorer(
                &state.board,
                &state.cards,
                ex,
                state.ruleset.effective_playmat_radius(),
            ) {
                StepOutcome::Choice { options } => vec![
                    GameAction::StepMove {
                        branch: Some(options[0].branch),
                    },
                    GameAction::StepMove {
                        branch: Some(options[1].branch),
                    },
                ],
                _ => vec![GameAction::StepMove { branch: None }],
            }
        }
        GamePhase::PlayCard { .. } => {
            let active = &state.players[state.active_player_index as usize];
            let mut actions = Vec::new();
            for &card_id in &active.hand {
                let rem = limit.saturating_sub(actions.len());
                if rem == 0 {
                    break;
                }
                for slot in get_legal_placements_for_card(state, card_id, rem) {
                    actions.push(GameAction::PlayCard {
                        card_id,
                        coord: slot.coord,
                        rotation: slot.rotation,
                    });
                }
            }
            actions
        }
        GamePhase::ChoosePower { played_card_id, .. } => {
            let card = state.card(*played_card_id);
            vec![
                GameAction::ChoosePower {
                    power: card.powers[0],
                },
                GameAction::ChoosePower {
                    power: card.powers[1],
                },
            ]
        }
        GamePhase::ResolvePower { pending, .. } => get_legal_power_actions(state, pending, limit),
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

fn end_in_draw(state: &mut GameState, reason: GameOverReason) {
    if reason == GameOverReason::DeadlockTie {
        state.telemetry.deadlock_tie = true;
    }
    state.phase = GamePhase::GameOver {
        winner_ids: Vec::new(),
        reason,
    };
}

fn advance_turn(state: &mut GameState) {
    if state.ruleset.deck_exhaustion_mode == DeckExhaustionMode::ReshuffleDiscard
        && state.draw_pile.is_empty()
        && state.discard_pile.is_empty()
        && state.players.iter().all(|p| p.hand.is_empty())
    {
        end_in_draw(state, GameOverReason::DrawExhausted);
        return;
    }

    if state.ruleset.deck_exhaustion_mode == DeckExhaustionMode::NoReshuffleDraw
        && state.draw_pile.is_empty()
        && state
            .players
            .iter()
            .all(|p| p.hand.is_empty() || !has_any_placement_for_hand(state, &p.hand))
    {
        end_in_draw(state, GameOverReason::DrawExhausted);
        return;
    }

    if state.sudden_death
        && state
            .players
            .iter()
            .all(|p| p.hand.is_empty() || !has_any_placement_for_hand(state, &p.hand))
    {
        let winners = get_leader_ids(state);
        state.phase = GamePhase::GameOver {
            winner_ids: winners,
            reason: GameOverReason::SuddenDeathEnded,
        };
        return;
    }

    let next_idx = ((state.active_player_index as usize + 1) % state.players.len()) as PlayerId;
    state.active_player_index = next_idx;
    state.turn += 1;
    state.phase = GamePhase::Move(ActiveMoveContext {
        target_player_id: next_idx,
        controller_player_id: next_idx,
        steps_remaining: state.ruleset.steps_per_move,
        after_move: AfterMove::PlayCard,
    });
}

fn invoke_armageddon(state: &mut GameState, resume: ExhaustionResume) {
    let uninhabited = get_uninhabited_coords(state);
    let mut reclaimed = std::mem::take(&mut state.discard_pile);
    for coord in uninhabited {
        if let Some(placed) = state.board.remove(&coord) {
            reclaimed.push(placed.card_id);
            reclaimed.extend(placed.under_stack);
        }
    }
    let (shuffled, next_rng) = shuffle_with_rng(&reclaimed, state.rng_state);
    state.rng_state = next_rng;
    state.draw_pile = shuffled;
    state.telemetry.armageddons += 1;
    resume_after_exhaustion(state, resume);
}

fn invoke_sudden_death(state: &mut GameState, resume: ExhaustionResume) {
    state.sudden_death = true;
    state.telemetry.sudden_death_triggered = true;
    resume_after_exhaustion(state, resume);
}

fn resolve_void_on_empty_deck(state: &mut GameState, player_id: PlayerId, mv: ActiveMoveContext) {
    let p_idx = player_id as usize;
    match state.ruleset.void_on_empty_deck {
        VoidOnEmptyDeck::KeepGoal => {
            finish_move_phase(state, mv);
        }
        VoidOnEmptyDeck::DrawDiscard if !state.discard_pile.is_empty() => {
            let (mut shuffled, next_rng) = shuffle_with_rng(&state.discard_pile, state.rng_state);
            state.rng_state = next_rng;
            let new_goal = shuffled.remove(0);
            if let Some(old) = state.players[p_idx].goal_card_id {
                shuffled.push(old);
            }
            state.discard_pile = shuffled;
            state.players[p_idx].goal_card_id = Some(new_goal);
            finish_move_phase(state, mv);
        }
        _ => {
            if let Some(old) = state.players[p_idx].goal_card_id.take() {
                state.discard_pile.push(old);
            }
            finish_move_phase(state, mv);
        }
    }
}

fn resume_after_exhaustion(state: &mut GameState, resume: ExhaustionResume) {
    match resume {
        ExhaustionResume::VoidGoal { player_id, mv } => {
            if !state.draw_pile.is_empty() {
                let new_goal = state.draw_pile.remove(0);
                let p_idx = player_id as usize;
                if let Some(old) = state.players[p_idx].goal_card_id {
                    state.discard_pile.push(old);
                }
                state.players[p_idx].goal_card_id = Some(new_goal);
                finish_move_phase(state, mv);
            } else {
                resolve_void_on_empty_deck(state, player_id, mv);
            }
        }
        _ => draw_card_for_active_or_exhaust(state, resume),
    }
}

fn enter_greed_play(state: &mut GameState, greed_depth: u8) {
    let active_idx = state.active_player_index as usize;
    if !state.players[active_idx].hand.is_empty() {
        let hand = state.players[active_idx].hand.clone();
        if has_any_placement_for_hand(state, &hand) {
            state.phase = GamePhase::PlayCard {
                is_greed_bonus: true,
                greed_depth,
            };
            return;
        }
        if is_maze_sealed_deadlock(state) {
            end_in_draw(state, GameOverReason::DeadlockTie);
            return;
        }
    }
    advance_turn(state);
}

fn finish_after_power(state: &mut GameState, is_greed_bonus: bool) {
    if is_greed_bonus {
        advance_turn(state);
    } else {
        draw_card_for_active_or_exhaust(state, ExhaustionResume::EndTurn);
    }
}

fn draw_card_for_active_or_exhaust(state: &mut GameState, resume: ExhaustionResume) {
    reshuffle_discard_if_needed(state);

    if state.draw_pile.is_empty() {
        let mode = state.ruleset.deck_exhaustion_mode;
        let skip = state.sudden_death
            || matches!(
                mode,
                DeckExhaustionMode::ReshuffleDiscard | DeckExhaustionMode::NoReshuffleDraw
            );

        if skip {
            match resume {
                ExhaustionResume::EndTurn => advance_turn(state),
                ExhaustionResume::PhilosophyDraw { is_greed_bonus } => {
                    if is_greed_bonus {
                        advance_turn(state);
                    } else {
                        finish_after_power(state, false);
                    }
                }
                ExhaustionResume::LuckDraw { is_greed_bonus, .. } => {
                    finish_after_power(state, is_greed_bonus);
                }
                ExhaustionResume::GreedBonus { greed_depth } => {
                    enter_greed_play(state, greed_depth);
                }
                ExhaustionResume::VoidGoal { .. } => advance_turn(state),
            }
            return;
        }

        let decider = get_exhaustion_decider_id(state);
        match mode {
            DeckExhaustionMode::SuddenDeathOnly | DeckExhaustionMode::ReshuffleThenSuddenDeath => {
                invoke_sudden_death(state, resume);
            }
            DeckExhaustionMode::ArmageddonOnly => {
                if can_invoke_armageddon(state) {
                    invoke_armageddon(state, resume);
                } else {
                    invoke_sudden_death(state, resume);
                }
            }
            DeckExhaustionMode::SuddenDeathOrArmageddon => {
                state.phase = GamePhase::DrawExhausted {
                    decider_player_id: decider,
                    resume,
                };
            }
            _ => advance_turn(state),
        }
        return;
    }

    let drawn = state.draw_pile.remove(0);
    state.players[state.active_player_index as usize]
        .hand
        .push(drawn);

    match resume {
        ExhaustionResume::EndTurn => advance_turn(state),
        ExhaustionResume::PhilosophyDraw { is_greed_bonus } => {
            finish_after_power(state, is_greed_bonus);
        }
        ExhaustionResume::LuckDraw {
            remaining,
            is_greed_bonus,
        } => {
            if remaining > 1 {
                draw_card_for_active_or_exhaust(
                    state,
                    ExhaustionResume::LuckDraw {
                        remaining: remaining - 1,
                        is_greed_bonus,
                    },
                );
            } else {
                finish_after_power(state, is_greed_bonus);
            }
        }
        ExhaustionResume::GreedBonus { greed_depth } => enter_greed_play(state, greed_depth),
        ExhaustionResume::VoidGoal { .. } => advance_turn(state),
    }
}

fn finish_move_phase(state: &mut GameState, mv: ActiveMoveContext) {
    match mv.after_move {
        AfterMove::PlayCard => {
            let active_idx = state.active_player_index as usize;
            if state.players[active_idx].hand.is_empty() {
                draw_card_for_active_or_exhaust(state, ExhaustionResume::EndTurn);
                return;
            }
            let hand = state.players[active_idx].hand.clone();
            if !has_any_placement_for_hand(state, &hand) {
                if is_maze_sealed_deadlock(state) {
                    end_in_draw(state, GameOverReason::DeadlockTie);
                    return;
                }
                draw_card_for_active_or_exhaust(state, ExhaustionResume::EndTurn);
                return;
            }
            state.phase = GamePhase::PlayCard {
                is_greed_bonus: false,
                greed_depth: 0,
            };
        }
        AfterMove::FinishPower => finish_after_power(state, false),
        AfterMove::EndTurn => advance_turn(state),
    }
}

fn check_victory_after_score(state: &mut GameState, player_id: PlayerId) -> bool {
    if state.players[player_id as usize].score < state.target_points {
        return false;
    }
    if player_id != state.active_player_index && !state.ruleset.command_can_win_on_other_turn {
        return false;
    }
    state.phase = GamePhase::GameOver {
        winner_ids: vec![player_id],
        reason: GameOverReason::TargetReached,
    };
    true
}

fn update_max_board(state: &mut GameState) {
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

fn finish_valid_step(
    state: &mut GameState,
    mv: ActiveMoveContext,
    next: ExplorerState,
    entered_coord: Option<HexCoord>,
) -> Result<(), EngineError> {
    let m_idx = mv.target_player_id as usize;
    state.players[m_idx].explorer = Some(next);

    if let Some(coord) = entered_coord {
        let entered_card_id = state.board[&coord].card_id;
        let matches = shares_power_with_goal(state, &state.players[m_idx], entered_card_id);
        let delta = if matches {
            state.ruleset.match_points
        } else {
            state.ruleset.mismatch_points
        };
        let allow_neg = state.ruleset.allow_negative_scores;
        let turn = state.turn;
        adjust_score(&mut state.players[m_idx], delta, turn, allow_neg);
    }

    if check_victory_after_score(state, mv.target_player_id) {
        return Ok(());
    }

    if mv.steps_remaining > 1 {
        state.phase = GamePhase::Move(ActiveMoveContext {
            steps_remaining: mv.steps_remaining - 1,
            ..mv
        });
    } else {
        finish_move_phase(state, mv);
    }
    Ok(())
}

fn apply_power_action(
    state: &mut GameState,
    pending: &PendingPowerContext,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    let legal = get_legal_power_actions(state, pending, 1);
    let only_fizzle = legal.len() == 1 && matches!(legal[0], GameAction::PowerFizzle);

    if matches!(action, GameAction::PowerFizzle) {
        if !only_fizzle {
            return Err(EngineError::InvalidAction("power cannot fizzle"));
        }
        state.telemetry.power_fizzles[pending.power.index()] += 1;
        finish_after_power(state, is_greed_bonus);
        return Ok(());
    }

    if only_fizzle {
        return Err(EngineError::IllegalTarget("power must fizzle"));
    }

    state.telemetry.total_powers += 1;
    state.telemetry.power_usage[pending.power.index()] += 1;
    if pending.power.is_sabotage() {
        state.telemetry.sabotage_powers += 1;
    }

    let a_idx = state.active_player_index as usize;
    let playmat_radius = state.ruleset.effective_playmat_radius();
    let effective_radius = state.ruleset.effective_board_radius();

    match pending.power {
        Power::Curiosity => {
            let GameAction::PowerCuriosity { facing } = action else {
                return Err(EngineError::InvalidAction("expected PowerCuriosity"));
            };
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget("no explorer"));
            };
            if state.ruleset.reorient_must_flip && facing == ex.facing {
                return Err(EngineError::IllegalTarget("must flip facing"));
            }
            state.players[a_idx].explorer = Some(ExplorerState { pos: ex.pos, facing });
            finish_after_power(state, is_greed_bonus);
            Ok(())
        }
        Power::Charm => {
            let GameAction::PowerCharm {
                target_player_id,
                facing,
            } = action
            else {
                return Err(EngineError::InvalidAction("expected PowerCharm"));
            };
            let t_idx = target_player_id as usize;
            if t_idx >= state.players.len() || t_idx == a_idx {
                return Err(EngineError::IllegalTarget("invalid charm target"));
            }
            let Some(ex) = state.players[t_idx].explorer else {
                return Err(EngineError::IllegalTarget("target has no explorer"));
            };
            if state.ruleset.reorient_must_flip && facing == ex.facing {
                return Err(EngineError::IllegalTarget("charm must flip facing"));
            }
            state.players[t_idx].explorer = Some(ExplorerState { pos: ex.pos, facing });
            finish_after_power(state, is_greed_bonus);
            Ok(())
        }
        Power::Gusto => {
            if !matches!(action, GameAction::PowerGusto) {
                return Err(EngineError::InvalidAction("expected PowerGusto"));
            }
            state.phase = GamePhase::Move(ActiveMoveContext {
                target_player_id: state.active_player_index,
                controller_player_id: state.active_player_index,
                steps_remaining: state.ruleset.gusto_steps,
                after_move: if is_greed_bonus {
                    AfterMove::EndTurn
                } else {
                    AfterMove::FinishPower
                },
            });
            Ok(())
        }
        Power::Command => {
            let GameAction::PowerCommand { target_player_id } = action else {
                return Err(EngineError::InvalidAction("expected PowerCommand"));
            };
            let t_idx = target_player_id as usize;
            if t_idx >= state.players.len() || t_idx == a_idx || state.players[t_idx].explorer.is_none()
            {
                return Err(EngineError::IllegalTarget("invalid command target"));
            }
            let controller = match state.ruleset.command_controller {
                CommandController::ActivePlayer => state.active_player_index,
                CommandController::TargetPlayer => target_player_id,
            };
            state.phase = GamePhase::Move(ActiveMoveContext {
                target_player_id,
                controller_player_id: controller,
                steps_remaining: state.ruleset.command_steps,
                after_move: if is_greed_bonus {
                    AfterMove::EndTurn
                } else {
                    AfterMove::FinishPower
                },
            });
            Ok(())
        }
        Power::Stealth => {
            let GameAction::PowerStealth { dest, facing } = action else {
                return Err(EngineError::InvalidAction("expected PowerStealth"));
            };
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget("no explorer"));
            };
            let shortcuts = get_stealth_shortcuts(
                &state.board,
                &state.cards,
                ex.pos,
                state.ruleset.stealth_allow_revisit_card,
            );
            let Some(sc) = shortcuts.into_iter().find(|s| s.dest == dest) else {
                return Err(EngineError::IllegalTarget("unreachable stealth dest"));
            };
            let scored_coords: Vec<HexCoord> = match state.ruleset.stealth_scoring {
                StealthScoring::AllEntered => sc.entered_coords,
                StealthScoring::DestinationOnly => {
                    if sc.dest.coord != ex.pos.coord {
                        vec![sc.dest.coord]
                    } else {
                        Vec::new()
                    }
                }
            };
            state.players[a_idx].explorer = Some(ExplorerState { pos: dest, facing });
            let match_pts = state.ruleset.match_points;
            let mismatch_pts = state.ruleset.mismatch_points;
            let allow_neg = state.ruleset.allow_negative_scores;
            let turn = state.turn;
            for coord in scored_coords {
                let cid = state.board[&coord].card_id;
                let matches = shares_power_with_goal(state, &state.players[a_idx], cid);
                let delta = if matches { match_pts } else { mismatch_pts };
                adjust_score(&mut state.players[a_idx], delta, turn, allow_neg);
            }
            if !check_victory_after_score(state, state.active_player_index) {
                finish_after_power(state, is_greed_bonus);
            }
            Ok(())
        }
        Power::Logic => {
            let GameAction::PowerLogic { coord, rotation } = action else {
                return Err(EngineError::InvalidAction("expected PowerLogic"));
            };
            let inhabited = get_inhabited_coords(state);
            let Some(placed) = state.board.get(&coord) else {
                return Err(EngineError::IllegalTarget("missing logic card"));
            };
            if inhabited.contains(&coord) || placed.rotation == rotation {
                return Err(EngineError::IllegalTarget("invalid logic target"));
            }
            let mut nb = state.board.clone();
            nb.get_mut(&coord).unwrap().rotation = rotation;
            if !is_board_connectivity_valid(
                &nb,
                &state.cards,
                &[coord],
                state.ruleset.connectivity_mode,
                playmat_radius,
            ) {
                return Err(EngineError::IllegalPlacement("logic breaks connectivity"));
            }
            state.board = nb;
            finish_after_power(state, is_greed_bonus);
            Ok(())
        }
        Power::Brawn => {
            let GameAction::PowerBrawn { from, to, rotation } = action else {
                return Err(EngineError::InvalidAction("expected PowerBrawn"));
            };
            let inhabited = get_inhabited_coords(state);
            if !state.board.contains_key(&from) || inhabited.contains(&from) || from == to {
                return Err(EngineError::IllegalTarget("invalid brawn target"));
            }
            let mut without = state.board.clone();
            let removed_id = remove_card_from_board(&mut without, from);
            let (coords, is_sky) =
                get_candidate_placement_coords(&without, &inhabited, effective_radius);
            if !coords.contains(&to) {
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
            if !is_board_connectivity_valid(
                &nb,
                &state.cards,
                &touched,
                state.ruleset.connectivity_mode,
                playmat_radius,
            ) {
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
        Power::Deviance => {
            let GameAction::PowerDeviance {
                coord_a,
                coord_b,
                rotation_a,
                rotation_b,
            } = action
            else {
                return Err(EngineError::InvalidAction("expected PowerDeviance"));
            };
            let inhabited = get_inhabited_coords(state);
            if coord_a == coord_b
                || !state.board.contains_key(&coord_a)
                || !state.board.contains_key(&coord_b)
                || inhabited.contains(&coord_a)
                || inhabited.contains(&coord_b)
            {
                return Err(EngineError::IllegalTarget("invalid deviance targets"));
            }
            let cid_a = state.board[&coord_a].card_id;
            let cid_b = state.board[&coord_b].card_id;
            let mut nb = state.board.clone();
            nb.get_mut(&coord_a).unwrap().card_id = cid_b;
            nb.get_mut(&coord_a).unwrap().rotation = rotation_a;
            nb.get_mut(&coord_b).unwrap().card_id = cid_a;
            nb.get_mut(&coord_b).unwrap().rotation = rotation_b;
            if !is_board_connectivity_valid(
                &nb,
                &state.cards,
                &[coord_a, coord_b],
                state.ruleset.connectivity_mode,
                playmat_radius,
            ) {
                return Err(EngineError::IllegalPlacement("deviance breaks connectivity"));
            }
            state.board = nb;
            finish_after_power(state, is_greed_bonus);
            Ok(())
        }
        Power::Creativity => {
            let GameAction::PowerCreativity {
                hand_card_id,
                target,
                rotation,
            } = action
            else {
                return Err(EngineError::InvalidAction("expected PowerCreativity"));
            };
            let inhabited = get_inhabited_coords(state);
            if !state.board.contains_key(&target) || inhabited.contains(&target) {
                return Err(EngineError::IllegalTarget("invalid creativity target"));
            }
            let Some(hpos) = state.players[a_idx]
                .hand
                .iter()
                .position(|&c| c == hand_card_id)
            else {
                return Err(EngineError::IllegalTarget("hand card missing"));
            };
            let old_board_card = state.board[&target].card_id;
            let mut nb = state.board.clone();
            let entry = nb.get_mut(&target).unwrap();
            entry.card_id = hand_card_id;
            entry.rotation = rotation;
            if !is_board_connectivity_valid(
                &nb,
                &state.cards,
                &[target],
                state.ruleset.connectivity_mode,
                playmat_radius,
            ) {
                return Err(EngineError::IllegalPlacement("creativity breaks connectivity"));
            }
            state.board = nb;
            state.players[a_idx].hand.remove(hpos);
            state.players[a_idx].hand.push(old_board_card);
            finish_after_power(state, is_greed_bonus);
            Ok(())
        }
        Power::KnowHow => {
            let GameAction::PowerKnowHow { coord } = action else {
                return Err(EngineError::InvalidAction("expected PowerKnowHow"));
            };
            let inhabited = get_inhabited_coords(state);
            if !state.board.contains_key(&coord) || inhabited.contains(&coord) {
                return Err(EngineError::IllegalTarget("invalid know-how target"));
            }
            let mut nb = state.board.clone();
            let removed_id = remove_card_from_board(&mut nb, coord);
            if !is_board_connectivity_valid(
                &nb,
                &state.cards,
                &[coord],
                state.ruleset.connectivity_mode,
                playmat_radius,
            ) {
                return Err(EngineError::IllegalPlacement("know-how breaks connectivity"));
            }
            state.board = nb;
            state.discard_pile.push(removed_id);
            finish_after_power(state, is_greed_bonus);
            Ok(())
        }
        Power::Luck => {
            if !matches!(action, GameAction::PowerLuck) {
                return Err(EngineError::InvalidAction("expected PowerLuck"));
            }
            let discarded = std::mem::take(&mut state.players[a_idx].hand);
            state.discard_pile.extend(discarded);
            draw_card_for_active_or_exhaust(
                state,
                ExhaustionResume::LuckDraw {
                    remaining: 3,
                    is_greed_bonus,
                },
            );
            Ok(())
        }
        Power::Philosophy => {
            let GameAction::PowerPhilosophy { new_goal_card_id } = action else {
                return Err(EngineError::InvalidAction("expected PowerPhilosophy"));
            };
            let Some(hpos) = state.players[a_idx]
                .hand
                .iter()
                .position(|&c| c == new_goal_card_id)
            else {
                return Err(EngineError::IllegalTarget("invalid philosophy goal"));
            };
            if let Some(old_goal) = state.players[a_idx].goal_card_id {
                state.discard_pile.push(old_goal);
            }
            state.players[a_idx].hand.remove(hpos);
            state.players[a_idx].goal_card_id = Some(new_goal_card_id);
            draw_card_for_active_or_exhaust(
                state,
                ExhaustionResume::PhilosophyDraw { is_greed_bonus },
            );
            Ok(())
        }
        Power::Faith => {
            let GameAction::PowerFaith { power } = action else {
                return Err(EngineError::InvalidAction("expected PowerFaith"));
            };
            let Some(goal_id) = state.players[a_idx].goal_card_id else {
                return Err(EngineError::IllegalTarget("no goal card"));
            };
            let src = PowerSourceKey::Faith(goal_id);
            if !state.card(goal_id).has_power(power)
                || !can_chain_into_power(&state.ruleset, pending, src, power)
            {
                return Err(EngineError::IllegalTarget("illegal faith chain"));
            }
            let mut chain_sources = pending.chain_sources.clone();
            chain_sources.push(src);
            state.phase = GamePhase::ResolvePower {
                pending: PendingPowerContext {
                    power,
                    source_key: src,
                    chain_sources,
                    chain_powers_mask: pending.chain_powers_mask | power.bit(),
                    greed_depth: pending.greed_depth,
                },
                is_greed_bonus,
            };
            Ok(())
        }
        Power::Wit => {
            let GameAction::PowerWit { power } = action else {
                return Err(EngineError::InvalidAction("expected PowerWit"));
            };
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget("no explorer"));
            };
            let Some(placed) = state.board.get(&ex.pos.coord) else {
                return Err(EngineError::IllegalTarget("missing explorer card"));
            };
            let src = PowerSourceKey::Wit(ex.pos.coord);
            if !state.card(placed.card_id).has_power(power)
                || !can_chain_into_power(&state.ruleset, pending, src, power)
            {
                return Err(EngineError::IllegalTarget("illegal wit chain"));
            }
            let mut chain_sources = pending.chain_sources.clone();
            chain_sources.push(src);
            state.phase = GamePhase::ResolvePower {
                pending: PendingPowerContext {
                    power,
                    source_key: src,
                    chain_sources,
                    chain_powers_mask: pending.chain_powers_mask | power.bit(),
                    greed_depth: pending.greed_depth,
                },
                is_greed_bonus,
            };
            Ok(())
        }
        Power::Greed => {
            if !matches!(action, GameAction::PowerGreed) {
                return Err(EngineError::InvalidAction("expected PowerGreed"));
            }
            let next_depth = pending.greed_depth.saturating_add(1);
            if is_greed_bonus {
                draw_card_for_active_or_exhaust(
                    state,
                    ExhaustionResume::GreedBonus {
                        greed_depth: next_depth,
                    },
                );
                return Ok(());
            }
            reshuffle_discard_if_needed(state);
            if !state.draw_pile.is_empty() {
                let first_draw = state.draw_pile.remove(0);
                state.players[a_idx].hand.push(first_draw);
            }
            draw_card_for_active_or_exhaust(
                state,
                ExhaustionResume::GreedBonus {
                    greed_depth: next_depth,
                },
            );
            Ok(())
        }
        Power::Lust => {
            let GameAction::PowerLust {
                hand_card_id,
                power,
            } = action
            else {
                return Err(EngineError::InvalidAction("expected PowerLust"));
            };
            if !state.players[a_idx].hand.contains(&hand_card_id) {
                return Err(EngineError::IllegalTarget("lust hand card missing"));
            }
            let src = PowerSourceKey::Lust(hand_card_id);
            if !state.card(hand_card_id).has_power(power)
                || !can_chain_into_power(&state.ruleset, pending, src, power)
            {
                return Err(EngineError::IllegalTarget("illegal lust chain"));
            }
            let mut chain_sources = pending.chain_sources.clone();
            chain_sources.push(src);
            state.phase = GamePhase::ResolvePower {
                pending: PendingPowerContext {
                    power,
                    source_key: src,
                    chain_sources,
                    chain_powers_mask: pending.chain_powers_mask | power.bit(),
                    greed_depth: pending.greed_depth,
                },
                is_greed_bonus,
            };
            Ok(())
        }
    }
}

pub fn validate_invariants(state: &GameState) -> Vec<String> {
    let mut violations = Vec::new();
    let mut seen = [false; 120];
    let mut seen_count = 0usize;

    let mut mark = |id: CardId, zone: &str, violations: &mut Vec<String>| {
        if id == 0 || id > 120 {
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

    if seen_count != 120 {
        violations.push(format!("Card conservation: saw {seen_count}/120"));
    }
    if !matches!(state.phase, GamePhase::GameOver { .. }) && get_legal_actions(state, 1).is_empty()
    {
        violations.push(format!("Deadlock: 0 legal actions in {:?}", state.phase));
    }

    violations
}
