use crate::heuristic::{
    count_board_goal_matches, evaluate_move_outlook, measure_safe_runway, opponent_threat_weight,
    power_base_utility, prune_candidate_actions,
};
use labyrinth_deck::TileType;
use labyrinth_rules::engine::{
    active_goal_power_mask, apply_action, get_acting_player_index, get_legal_actions,
    is_player_sabotage_protected, shares_power_with_goal,
};
use labyrinth_rules::graph::{step_explorer, StepOutcome};
use labyrinth_rules::hex::{hex_distance, neighbor_coord, ALL_EDGES, INFINITE_PLAYMAT_RADIUS};
use labyrinth_rules::types::{
    AvatarAbility, BoardModifyScope, CommandController, ConnectivityMode, DeadlockMode,
    DeckExhaustionMode, Facing, GameAction, GamePhase, GameState, HexCoord, PlacementOverflowMode,
    PlayerId, Power, PowerChainMode, StealthScoring, TurnOrderChoice, TurnOrderMode,
    VoidOnEmptyDeck,
};
use std::collections::HashSet;

pub const STATE_DIM: usize = 352;
pub const ACTION_DIM: usize = 84;
pub const MAX_CANDIDATE_ACTIONS: usize = 64;
pub const MAX_PLAYERS: usize = 6;

/// 12-dim semantic effect descriptor for any Labyrinth Life power, enabling zero-shot transfer
/// across arbitrary power subsets and future variant/swapped powers.
#[inline]
pub const fn power_semantic_tags(p: Power) -> [f32; 12] {
    match p {
        // [moves_self, moves_opp, reorient_self, reorient_opp, mutates_board, removes_swaps,
        //  chains_power, extra_turn, cycles_cards, targets_opp, shortcut, is_sabotage]
        Power::Deviance => [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        Power::Charm => [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0],
        Power::Philosophy => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
        Power::Brawn => [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        Power::Logic => [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        Power::Creativity => [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
        Power::Wit => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        Power::Greed => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
        Power::Luck => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
        Power::Gusto => [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        Power::KnowHow => [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        Power::Command => [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0],
        Power::Stealth => [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        Power::Faith => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        Power::Curiosity => [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        Power::Lust => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    }
}

#[inline]
fn find_top_threats(state: &GameState, actor_id: PlayerId) -> (Option<PlayerId>, Option<PlayerId>) {
    let my_score = state.players[actor_id as usize].score;
    let mut best1: Option<(PlayerId, f32)> = None;
    let mut best2: Option<(PlayerId, f32)> = None;
    for p in &state.players {
        if p.id == actor_id {
            continue;
        }
        let w = opponent_threat_weight(state, p, my_score) + (p.score as f32) * 0.05;
        if best1.map_or(true, |(_, bw)| w > bw) {
            best2 = best1;
            best1 = Some((p.id, w));
        } else if best2.map_or(true, |(_, bw)| w > bw) {
            best2 = Some((p.id, w));
        }
    }
    (best1.map(|x| x.0), best2.map(|x| x.0))
}

#[inline]
fn local_neighborhood_stats(
    state: &GameState,
    player_id: PlayerId,
    coord: HexCoord,
) -> (f32, f32, f32) {
    let player = &state.players[player_id as usize];
    let mut occ = 0.0f32;
    let mut matches = 0.0f32;
    for e in ALL_EDGES {
        let nc = neighbor_coord(coord, e);
        if let Some(placed) = state.board.get(&nc) {
            occ += 1.0;
            if shares_power_with_goal(state, player, placed.card_id) {
                matches += 1.0;
            }
        }
    }
    let on_match = state
        .board
        .get(&coord)
        .map_or(0.0, |p| if shares_power_with_goal(state, player, p.card_id) { 1.0 } else { 0.0 });
    (occ / 6.0, matches / 6.0, on_match)
}

/// Extracts a 352-dim generalist, rule-conditioned, multi-opponent, spatial-aware state vector.
/// Seat 0 in the player block & goal matrix is ALWAYS the currently acting player (`actor_id`),
/// seats 1..N-1 follow clockwise, and unused seats are zero-masked.
/// Uses ONLY public information + actor's own hand.
pub fn encode_state(state: &GameState) -> [f32; STATE_DIM] {
    let mut f = [0.0f32; STATE_DIM];
    let n = state.players.len();
    let actor_id = get_acting_player_index(state).unwrap_or(state.active_player_index);
    let target = (state.effective_target_points().max(1)) as f32;
    let rs = &state.ruleset;
    let deck_total = (state.cards.len().max(1)) as f32;
    let board_len = state.board.len() as f32;
    let board_denom = board_len.max(1.0);

    let mut deck_power_counts = [0u16; 16];
    for c in state.cards.iter() {
        let (plist, plen) = c.power_list();
        for &p in &plist[..plen] {
            deck_power_counts[p.index()] += 1;
        }
    }
    let mut active_power_count = 0.0f32;
    for p in Power::ALL {
        if deck_power_counts[p.index()] > 0 && !rs.is_power_disabled(p) {
            active_power_count += 1.0;
        }
    }

    let mut idx = 0usize;

    // --- 1. Ruleset & Variant Conditioning (44 dims: 0..44) ---
    if (2..=6).contains(&n) {
        f[idx + (n - 2)] = 1.0;
    }
    idx += 5;

    f[idx] = (target / 15.0).clamp(0.0, 2.0);
    f[idx + 1] = (1.0 / target).clamp(0.0, 1.0);
    f[idx + 2] = (rs.steps_per_move as f32) / 5.0;
    f[idx + 3] = (rs.gusto_steps as f32) / 5.0;
    f[idx + 4] = (rs.command_steps as f32) / 5.0;
    f[idx + 5] = (state.effective_match_points() as f32) / 2.0;
    f[idx + 6] = (rs.mismatch_points as f32) / 2.0;
    f[idx + 7] = (rs.dead_end_penalty as f32) / 2.0;
    f[idx + 8] = (rs.void_points as f32) / 2.0;
    f[idx + 9] = if rs.allow_negative_scores { 1.0 } else { 0.0 };
    idx += 10;

    let exhaust_idx = match rs.deck_exhaustion_mode {
        DeckExhaustionMode::ReshuffleThenSuddenDeath => 0,
        DeckExhaustionMode::ReshuffleDiscard => 1,
        DeckExhaustionMode::NoReshuffleDraw => 2,
        DeckExhaustionMode::SuddenDeathOnly => 3,
        DeckExhaustionMode::ArmageddonOnly => 4,
        DeckExhaustionMode::SuddenDeathOrArmageddon => 5,
    };
    f[idx + exhaust_idx] = 1.0;
    idx += 6;

    let conn_idx = match rs.connectivity_mode {
        ConnectivityMode::TouchedOnly => 0,
        ConnectivityMode::AllCards => 1,
        ConnectivityMode::SingleComponent => 2,
    };
    f[idx + conn_idx] = 1.0;
    idx += 3;

    f[idx] = if rs.infinite_playmat { 1.0 } else { 0.0 };
    f[idx + 1] = if rs.board_radius_limit.is_some() { 1.0 } else { 0.0 };
    f[idx + 2] = if state.sudden_death { 1.0 } else { 0.0 };
    f[idx + 3] = if rs.reorient_must_flip { 1.0 } else { 0.0 };
    f[idx + 4] = if rs.command_can_win_on_other_turn { 1.0 } else { 0.0 };
    f[idx + 5] = (deck_total / 120.0).clamp(0.0, 2.0);
    f[idx + 6] = active_power_count / 16.0;
    f[idx + 7] = (rs.initial_hand_size as f32) / 5.0;
    f[idx + 8] = (rs.luck_draw_count as f32) / 5.0;
    f[idx + 9] = (rs.sabotage_cooldown_turns as f32 / 3.0).clamp(0.0, 1.0);
    idx += 10;

    f[idx] = if rs.placement_overflow_mode == PlacementOverflowMode::Stack { 1.0 } else { 0.0 };
    match rs.power_chain_mode {
        PowerChainMode::NoRepeatPower => f[idx + 1] = 1.0,
        PowerChainMode::NoRepeatSource => f[idx + 2] = 1.0,
        PowerChainMode::MaxDepth => f[idx + 3] = 1.0,
    }
    f[idx + 4] = if rs.stealth_scoring == StealthScoring::DestinationOnly { 1.0 } else { 0.0 };
    f[idx + 5] = if rs.stealth_allow_revisit_card { 1.0 } else { 0.0 };
    f[idx + 6] = if rs.command_controller == CommandController::TargetPlayer { 1.0 } else { 0.0 };
    f[idx + 7] = if rs.deadlock_mode == DeadlockMode::DrawTie { 1.0 } else { 0.0 };
    f[idx + 8] = match rs.void_on_empty_deck {
        VoidOnEmptyDeck::KeepGoal => 0.0,
        VoidOnEmptyDeck::DrawDiscard => 0.5,
        VoidOnEmptyDeck::NoGoal => 1.0,
    };
    f[idx + 9] = rs
        .effective_board_radius()
        .map(|r| (r as f32 / 6.0).clamp(0.0, 2.0))
        .unwrap_or(0.0);
    idx += 10;
    debug_assert_eq!(idx, 44);

    // --- 2. Extended v4 Mechanics & Phase (28 dims: 44..72) ---
    match rs.turn_order_mode {
        TurnOrderMode::MoveThenPlay => f[idx] = 1.0,
        TurnOrderMode::PlayThenMove => f[idx + 1] = 1.0,
        TurnOrderMode::ChoicePerTurn => f[idx + 2] = 1.0,
    }
    match rs.board_modify_scope {
        BoardModifyScope::AnyBoard => f[idx + 3] = 1.0,
        BoardModifyScope::AdjacentToAnyPlayer => f[idx + 4] = 1.0,
        BoardModifyScope::AdjacentToSelf => f[idx + 5] = 1.0,
    }
    match rs.placement_scope {
        BoardModifyScope::AnyBoard => f[idx + 6] = 1.0,
        BoardModifyScope::AdjacentToAnyPlayer => f[idx + 7] = 1.0,
        BoardModifyScope::AdjacentToSelf => f[idx + 8] = 1.0,
    }
    f[idx + 9] = if rs.avatar_single_power_goal { 1.0 } else { 0.0 };
    f[idx + 10] = (rs.avatar_ability_charges as f32 / 2.0).clamp(0.0, 1.5);
    idx += 11;

    f[idx] = (state.draw_pile.len() as f32) / deck_total;
    f[idx + 1] = (state.discard_pile.len() as f32) / deck_total;
    f[idx + 2] = board_len / deck_total;
    f[idx + 3] = ((state.turn as f32) / 100.0).clamp(0.0, 2.0);
    idx += 4;

    let (phase_i, steps_rem, is_greed_b, greed_d) = match &state.phase {
        GamePhase::SetupGoal { .. } => (0, 0.0, 0.0, 0.0),
        GamePhase::SetupPlace { .. } => (1, 0.0, 0.0, 0.0),
        GamePhase::SetupExplorer { .. } => (2, 0.0, 0.0, 0.0),
        GamePhase::ChooseTurnOrder => (3, 0.0, 0.0, 0.0),
        GamePhase::Move(mv) => (
            4,
            (mv.steps_remaining as f32) / (rs.steps_per_move.max(1) as f32),
            0.0,
            0.0,
        ),
        GamePhase::PlayCard {
            is_greed_bonus,
            greed_depth,
        } => (
            5,
            0.0,
            if *is_greed_bonus { 1.0 } else { 0.0 },
            (*greed_depth as f32 / 4.0).clamp(0.0, 1.0),
        ),
        GamePhase::ChoosePower {
            is_greed_bonus,
            greed_depth,
            ..
        } => (
            6,
            0.0,
            if *is_greed_bonus { 1.0 } else { 0.0 },
            (*greed_depth as f32 / 4.0).clamp(0.0, 1.0),
        ),
        GamePhase::ResolvePower {
            pending,
            is_greed_bonus,
        } => (
            7,
            0.0,
            if *is_greed_bonus { 1.0 } else { 0.0 },
            (pending.greed_depth as f32 / 4.0).clamp(0.0, 1.0),
        ),
        GamePhase::DrawExhausted { .. } | GamePhase::GameOver { .. } => (8, 0.0, 0.0, 0.0),
    };
    f[idx + phase_i] = 1.0;
    idx += 9;

    f[idx] = steps_rem;
    f[idx + 1] = is_greed_b;
    f[idx + 2] = if state.turn_moved { 1.0 } else { 0.0 };
    f[idx + 3] = if state.turn_used_avatar { 1.0 } else { 0.0 };
    idx += 4;
    debug_assert_eq!(idx, 72);

    // --- 3. Ego-Centric 6-Player Tactical & Avatar Block (6 * 18 = 108 dims: 72..180) ---
    let best_score = state.players.iter().map(|p| p.score).max().unwrap_or(0);
    let playmat_rad = rs.effective_playmat_spec();
    let mut max_opp_outlook = f32::NEG_INFINITY;
    let mut opp_score_sum = 0.0f32;

    for rel in 0..MAX_PLAYERS {
        if rel < n {
            let pid = ((actor_id as usize + rel) % n) as PlayerId;
            let p = &state.players[pid as usize];
            f[idx] = 1.0;
            f[idx + 1] = ((p.score as f32) / target).clamp(-0.5, 1.5);
            f[idx + 2] = (((state.target_points - p.score).max(0) as f32) / target).clamp(0.0, 1.5);
            f[idx + 3] = (((p.score - best_score) as f32) / target).clamp(-1.5, 0.5);
            f[idx + 4] = if p.score == best_score { 1.0 } else { 0.0 };
            f[idx + 5] = (p.hand.len() as f32) / 5.0;
            f[idx + 6] = if p.goal_card_id.is_some() { 1.0 } else { 0.0 };
            f[idx + 7] = (count_board_goal_matches(state, p) as f32) / board_denom;
            if let Some(ex) = p.explorer {
                let outlook = evaluate_move_outlook(state, pid, ex, rs.steps_per_move, true, 2);
                let runway = measure_safe_runway(state, ex, rs.steps_per_move) as f32;
                let step = step_explorer(&state.board, &state.cards, ex, playmat_rad);
                let void_or_dead = matches!(step, StepOutcome::Void | StepOutcome::DeadEnd);
                let on_rim = hex_distance(HexCoord::ORIGIN, ex.pos.coord) >= INFINITE_PLAYMAT_RADIUS;
                f[idx + 8] = (outlook / 5.0).clamp(-1.5, 2.0);
                f[idx + 9] = runway / (rs.steps_per_move.max(1) as f32);
                f[idx + 10] = if void_or_dead { 1.0 } else { 0.0 };
                f[idx + 11] = if on_rim { 1.0 } else { 0.0 };
                if rel > 0 && outlook > max_opp_outlook {
                    max_opp_outlook = outlook;
                }
            }
            if rel > 0 {
                opp_score_sum += p.score as f32;
            }
            f[idx + 12] = (p.avatar_charges as f32 / 2.0).clamp(0.0, 1.5);
            f[idx + 13 + p.avatar_ability.index()] = 1.0;
            f[idx + 17] = if is_player_sabotage_protected(state, pid) {
                1.0
            } else {
                0.0
            };
        }
        idx += 18;
    }
    debug_assert_eq!(idx, 180);

    // --- 4. Per-Seat Public Goal Power Matrix (6 * 16 = 96 dims: 180..276) ---
    for rel in 0..MAX_PLAYERS {
        if rel < n {
            let pid = ((actor_id as usize + rel) % n) as PlayerId;
            let mask = active_goal_power_mask(state, &state.players[pid as usize]);
            for p in Power::ALL {
                if (mask & p.bit()) != 0 {
                    f[idx + p.index()] = 1.0;
                }
            }
        }
        idx += 16;
    }
    debug_assert_eq!(idx, 276);

    // --- 5. Power Histograms (48 dims: 276..324) ---
    let me = &state.players[actor_id as usize];
    for &cid in &me.hand {
        let card = state.card(cid);
        let (plist, plen) = card.power_list();
        for &p in &plist[..plen] {
            f[idx + p.index()] += 0.25;
        }
    }
    idx += 16;

    for p in Power::ALL {
        if deck_power_counts[p.index()] > 0 && !rs.is_power_disabled(p) {
            f[idx + p.index()] = 1.0;
        }
    }
    idx += 16;

    let mut seen_counts = [0u16; 16];
    for placed in state.board.values() {
        let c = state.card(placed.card_id);
        let (plist, plen) = c.power_list();
        for &p in &plist[..plen] {
            seen_counts[p.index()] += 1;
        }
        for &u in &placed.under_stack {
            let uc = state.card(u);
            let (uplist, uplen) = uc.power_list();
            for &p in &uplist[..uplen] {
                seen_counts[p.index()] += 1;
            }
        }
    }
    for &cid in &state.discard_pile {
        let c = state.card(cid);
        let (plist, plen) = c.power_list();
        for &p in &plist[..plen] {
            seen_counts[p.index()] += 1;
        }
    }
    for p in &state.players {
        if let Some(gid) = p.goal_card_id {
            let g = state.card(gid);
            let (plist, plen) = g.power_list();
            for &pw in &plist[..plen] {
                seen_counts[pw.index()] += 1;
            }
        }
    }
    for p in Power::ALL {
        let tot = deck_power_counts[p.index()];
        if tot > 0 {
            f[idx + p.index()] = ((seen_counts[p.index()] as f32) / (tot as f32)).clamp(0.0, 1.0);
        }
    }
    idx += 16;
    debug_assert_eq!(idx, 324);

    // --- 6. Local Spatial & Phase Tactical Context (28 dims: 324..352) ---
    let (t1_opt, t2_opt) = find_top_threats(state, actor_id);
    let my_coord = me.explorer.map(|e| e.pos.coord);
    let t1_coord = t1_opt.and_then(|id| state.players[id as usize].explorer.map(|e| e.pos.coord));
    let t2_coord = t2_opt.and_then(|id| state.players[id as usize].explorer.map(|e| e.pos.coord));

    let (my_occ, my_nmatch, my_on_match) = my_coord
        .map(|c| local_neighborhood_stats(state, actor_id, c))
        .unwrap_or((0.0, 0.0, 0.0));
    let (t1_occ, t1_nmatch, t1_on_match) = match (t1_opt, t1_coord) {
        (Some(id), Some(c)) => local_neighborhood_stats(state, id, c),
        _ => (0.0, 0.0, 0.0),
    };
    let (t2_occ, t2_nmatch, _) = match (t2_opt, t2_coord) {
        (Some(id), Some(c)) => local_neighborhood_stats(state, id, c),
        _ => (0.0, 0.0, 0.0),
    };

    let t1_score = t1_opt.map(|id| state.players[id as usize].score).unwrap_or(0);
    let t2_score = t2_opt.map(|id| state.players[id as usize].score).unwrap_or(0);

    f[idx] = my_occ;
    f[idx + 1] = my_nmatch;
    f[idx + 2] = my_coord
        .map(|c| (hex_distance(HexCoord::ORIGIN, c) as f32 / 6.0).clamp(0.0, 1.5))
        .unwrap_or(0.0);
    f[idx + 3] = match (my_coord, t1_coord) {
        (Some(a), Some(b)) => 1.0 / (1.0 + hex_distance(a, b) as f32),
        _ => 0.0,
    };
    f[idx + 4] = match (my_coord, t2_coord) {
        (Some(a), Some(b)) => 1.0 / (1.0 + hex_distance(a, b) as f32),
        _ => 0.0,
    };
    f[idx + 5] = ((t1_score - me.score) as f32 / target).clamp(-1.5, 1.5);
    idx += 6;

    f[idx] = t1_occ;
    f[idx + 1] = t1_nmatch;
    f[idx + 2] = t2_occ;
    f[idx + 3] = t2_nmatch;
    f[idx + 4] = if t1_score >= state.target_points - 2 { 1.0 } else { 0.0 };
    f[idx + 5] = if t2_score >= state.target_points - 2 { 1.0 } else { 0.0 };
    idx += 6;

    match &state.phase {
        GamePhase::ResolvePower { pending, .. } => {
            f[idx] = power_base_utility(pending.power) / 5.0;
            f[idx + 1] = if pending.power.is_sabotage() { 1.0 } else { 0.0 };
            f[idx + 2] = (pending.chain_sources.len() as f32 / 4.0).clamp(0.0, 1.0);
            f[idx + 3] = (pending.power.index() as f32) / 15.0;
        }
        GamePhase::ChoosePower { played_card_id, .. } => {
            let c = state.card(*played_card_id);
            f[idx + 4] = power_base_utility(c.powers[0]) / 5.0;
            f[idx + 5] = power_base_utility(c.powers[1]) / 5.0;
            f[idx + 1] = if c.powers[0].is_sabotage() || c.powers[1].is_sabotage() {
                1.0
            } else {
                0.0
            };
        }
        _ => {}
    }
    let hand_goal_matches = me
        .hand
        .iter()
        .filter(|&&cid| shares_power_with_goal(state, me, cid))
        .count() as f32;
    f[idx + 6] = hand_goal_matches / 5.0;
    f[idx + 7] = (state.bonus_move_steps as f32 / 4.0).clamp(0.0, 1.0);
    idx += 8;

    f[idx] = (state.telemetry.reshuffles as f32 / 5.0).clamp(0.0, 1.0);
    f[idx + 1] = (state.telemetry.dead_ends as f32 / 30.0).clamp(0.0, 1.0);
    f[idx + 2] = (state.telemetry.voids as f32 / 15.0).clamp(0.0, 1.0);
    let opp_cnt = (n.saturating_sub(1)).max(1) as f32;
    f[idx + 3] = ((opp_score_sum / opp_cnt) / target).clamp(-0.5, 1.5);
    f[idx + 4] = if max_opp_outlook.is_finite() {
        (max_opp_outlook / 5.0).clamp(-1.5, 2.0)
    } else {
        0.0
    };
    f[idx + 5] = my_on_match;
    f[idx + 6] = t1_on_match;
    f[idx + 7] = greed_d;
    idx += 8;
    debug_assert_eq!(idx, STATE_DIM);

    f
}

/// Deterministic, stratified high-recall candidate action selector (up to `MAX_CANDIDATE_ACTIONS = 64`).
/// Deterministic ordering enables exact MCTS within-turn subtree reuse while covering:
/// 1) Always-included special actions (`UseAvatarAbility`, `ChooseTurnOrder`),
/// 2) Top 44 spatial/tactical candidates,
/// 3) Guaranteed coverage of every distinct hand card,
/// 4) Deterministic strided exploratory coverage across all remaining legal actions.
pub fn get_candidate_actions(state: &GameState, _rng_state: &mut u32) -> Vec<GameAction> {
    let raw_limit = if state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly {
        360
    } else {
        120
    };
    let raw = get_legal_actions(state, raw_limit);
    if raw.len() <= MAX_CANDIDATE_ACTIONS {
        return raw;
    }
    let actor_id = get_acting_player_index(state).unwrap_or(state.active_player_index);
    let mut det_rng = 0x9E37_79B9u32 ^ state.turn.wrapping_mul(0x85EB_CA6B);

    let mut selected = Vec::with_capacity(MAX_CANDIDATE_ACTIONS);
    let mut seen: HashSet<GameAction> = HashSet::with_capacity(MAX_CANDIDATE_ACTIONS * 2);

    // 0. Always include AvatarAbility / ChooseTurnOrder if legal
    for &a in &raw {
        if matches!(
            a,
            GameAction::UseAvatarAbility | GameAction::ChooseTurnOrder { .. }
        ) && seen.insert(a)
        {
            selected.push(a);
        }
    }

    // 1. For PlayCard / SetupPlace, stratify fairly across EVERY hand card so all 5 cards
    //    get equal top explorer-adjacent placement coverage (instead of 1 card hogging all 44 slots)!
    if matches!(
        state.phase,
        GamePhase::PlayCard { .. } | GamePhase::SetupPlace { .. }
    ) {
        let mut by_card: Vec<(labyrinth_deck::CardId, Vec<GameAction>)> = Vec::with_capacity(6);
        for &a in &raw {
            if let GameAction::PlayCard { card_id, .. } | GameAction::SetupPlace { card_id, .. } = a
            {
                if let Some((_, list)) = by_card.iter_mut().find(|(cid, _)| *cid == card_id) {
                    list.push(a);
                } else {
                    by_card.push((card_id, vec![a]));
                }
            }
        }
        let n_cards = by_card.len().max(1);
        let budget = MAX_CANDIDATE_ACTIONS.saturating_sub(selected.len());
        let per_card = (budget / n_cards).max(1);
        let mut extra_budget = budget.saturating_sub(per_card * n_cards);
        for (_, list) in by_card {
            let take = per_card + if extra_budget > 0 { extra_budget -= 1; 1 } else { 0 };
            // Since `get_legal_actions` already yields proximity-sorted placements per card,
            // take the top proximity-sorted slots plus deterministic strided coverage of the rest.
            let near_take = ((take * 3) / 4).max(1).min(list.len());
            for &a in &list[..near_take] {
                if selected.len() < MAX_CANDIDATE_ACTIONS && seen.insert(a) {
                    selected.push(a);
                }
            }
            let rem_take = take.saturating_sub(near_take);
            if rem_take > 0 && list.len() > near_take {
                let tail = &list[near_take..];
                let step = (tail.len() as f32) / (rem_take as f32);
                for k in 0..rem_take.min(tail.len()) {
                    let a = tail[((k as f32) * step).floor() as usize];
                    if selected.len() < MAX_CANDIDATE_ACTIONS && seen.insert(a) {
                        selected.push(a);
                    }
                }
            }
        }
    } else {
        // 1b. Non-placement phases: reserve up to 48 slots for spatial/tactical candidates
        let tactical_cap = 48usize.min(MAX_CANDIDATE_ACTIONS.saturating_sub(selected.len()));
        let tactical =
            prune_candidate_actions(state, raw.clone(), tactical_cap, &mut det_rng, actor_id);
        for a in tactical {
            if selected.len() >= MAX_CANDIDATE_ACTIONS {
                break;
            }
            if seen.insert(a) {
                selected.push(a);
            }
        }
    }

    // 2. Guarantee every distinct hand card has representation (e.g., PowerCreativity)
    let mut seen_cards = HashSet::new();
    for &a in &selected {
        if let GameAction::PlayCard { card_id, .. }
        | GameAction::SetupPlace { card_id, .. }
        | GameAction::PowerCreativity {
            hand_card_id: card_id,
            ..
        } = a
        {
            seen_cards.insert(card_id);
        }
    }
    for &a in &raw {
        if selected.len() >= MAX_CANDIDATE_ACTIONS {
            break;
        }
        if let GameAction::PlayCard { card_id, .. }
        | GameAction::SetupPlace { card_id, .. }
        | GameAction::PowerCreativity {
            hand_card_id: card_id,
            ..
        } = a
        {
            if seen_cards.insert(card_id) && seen.insert(a) {
                selected.push(a);
            }
        }
    }

    // 3. Deterministic strided coverage of remaining legal moves (broad spatial/rotation exploration)
    if selected.len() < MAX_CANDIDATE_ACTIONS {
        let remaining: Vec<GameAction> = raw.into_iter().filter(|a| !seen.contains(a)).collect();
        let need = MAX_CANDIDATE_ACTIONS - selected.len();
        if !remaining.is_empty() {
            let step = (remaining.len() as f32) / (need as f32);
            for k in 0..need.min(remaining.len()) {
                let pick = ((k as f32) * step).floor() as usize;
                let a = remaining[pick.min(remaining.len() - 1)];
                if seen.insert(a) {
                    selected.push(a);
                }
            }
        }
    }

    selected
}

#[inline]
fn action_kind_index(action: GameAction) -> usize {
    match action {
        GameAction::SetupGoal { .. } => 0,
        GameAction::SetupPlace { .. } => 1,
        GameAction::SetupExplorer { .. } => 2,
        GameAction::StepMove { .. } => 3,
        GameAction::PlayCard { .. } => 4,
        GameAction::ChoosePower { .. } => 5,
        GameAction::PowerFizzle => 6,
        GameAction::PowerCuriosity { .. } => 7,
        GameAction::PowerCharm { .. } => 8,
        GameAction::PowerGusto => 9,
        GameAction::PowerCommand { .. } => 10,
        GameAction::PowerStealth { .. } => 11,
        GameAction::PowerLogic { .. } => 12,
        GameAction::PowerBrawn { .. } => 13,
        GameAction::PowerDeviance { .. } => 14,
        GameAction::PowerCreativity { .. } => 15,
        GameAction::PowerKnowHow { .. } => 16,
        GameAction::PowerSanctuary { .. } => 23,
        GameAction::PowerLuck
        | GameAction::PowerLuckKeep { .. }
        | GameAction::PowerLuckTopDeck { .. } => 17,
        GameAction::PowerPhilosophy { .. } => 18,
        GameAction::PowerFaith { .. } => 19,
        GameAction::PowerWit { .. } => 20,
        GameAction::PowerGreed => 21,
        GameAction::PowerLust { .. } => 21,
        GameAction::ChooseExhaustion { .. } => 6,
        GameAction::ChooseTurnOrder { .. } => 22,
        GameAction::UseAvatarAbility => 23,
    }
}

/// Fast O(1) preview of a played card's two powers on `next_state` so `PlayCard` policy scoring
/// sees the full card+power combo instead of being blind to the power half!
#[inline]
fn preview_playcard_powers(
    next: &GameState,
    actor_id: PlayerId,
    card_id: labyrinth_deck::CardId,
    t1_opt: Option<PlayerId>,
) -> [f32; 4] {
    let card = next.card(card_id);
    let me = &next.players[actor_id as usize];
    let rs = &next.ruleset;
    let mut best_util = 0.0f32;
    let mut move_or_reorient = 0.0f32;
    let mut sabotage_live = 0.0f32;
    let mut greed_or_fizzle = 0.0f32;
    let mut any_live = false;

    let (plist, plen) = card.power_list();
    for &p in &plist[..plen] {
        if rs.is_power_disabled(p) {
            continue;
        }
        let live = match p {
            Power::Charm | Power::Command => next
                .players
                .iter()
                .any(|o| o.id != actor_id && o.explorer.is_some() && !is_player_sabotage_protected(next, o.id)),
            Power::Gusto | Power::Curiosity | Power::Stealth => me.explorer.is_some(),
            Power::Philosophy | Power::Creativity | Power::Lust => !me.hand.is_empty(),
            Power::Faith => me.goal_card_id.is_some(),
            Power::Wit => me.explorer.is_some(),
            Power::Logic | Power::Brawn | Power::KnowHow => next.board.len() > next.players.len(),
            Power::Deviance => next.board.len() > next.players.len() + 1,
            Power::Greed => !me.hand.is_empty() || !next.draw_pile.is_empty(),
            Power::Luck => !me.hand.is_empty() || !next.draw_pile.is_empty(),
        };
        if !live {
            continue;
        }
        any_live = true;
        let u = power_base_utility(p) / 5.0;
        if u > best_util {
            best_util = u;
        }
        if matches!(p, Power::Gusto | Power::Stealth | Power::Curiosity) {
            move_or_reorient = 1.0;
        }
        if p.is_sabotage() {
            let targets_threat = match p {
                Power::Charm | Power::Command => {
                    t1_opt.map_or(false, |tid| !is_player_sabotage_protected(next, tid))
                }
                _ => true,
            };
            if targets_threat {
                sabotage_live = 1.0;
            }
        }
        if p == Power::Greed {
            greed_or_fizzle = 1.0;
        }
    }
    if !any_live {
        greed_or_fizzle = -1.0;
    }
    [best_util, move_or_reorient, sabotage_live, greed_or_fizzle]
}

/// Extracts an 84-dim feature vector for every candidate action, including multi-opponent
/// 1-step tactical deltas (actor + Threat 1 + Threat 2 + urgency-weighted table),
/// `PlayCard` best-power preview, avatar/turn-order signals, and 12-dim semantic power tags.
pub fn encode_actions(state: &GameState, actions: &[GameAction]) -> Vec<[f32; ACTION_DIM]> {
    let n = state.players.len();
    let actor_id = get_acting_player_index(state).unwrap_or(state.active_player_index);
    let me = &state.players[actor_id as usize];
    let (t1_opt, t2_opt) = find_top_threats(state, actor_id);
    let target = (state.target_points.max(1)) as f32;
    let steps = state.ruleset.steps_per_move;

    let my_coord = me.explorer.map(|e| e.pos.coord);
    let t1_coord = t1_opt.and_then(|id| state.players[id as usize].explorer.map(|e| e.pos.coord));
    let t2_coord = t2_opt.and_then(|id| state.players[id as usize].explorer.map(|e| e.pos.coord));

    // Precompute before-action baseline once for ALL players (O(N), not O(N*K)!)
    let mut scores_before = [0i16; MAX_PLAYERS];
    let mut outlook_before = [0.0f32; MAX_PLAYERS];
    let mut runway_before = [0.0f32; MAX_PLAYERS];
    let mut matches_before = [0.0f32; MAX_PLAYERS];
    let mut opp_weights = [0.0f32; MAX_PLAYERS];
    let mut opp_weight_sum = 0.0f32;

    for p in &state.players {
        let i = p.id as usize;
        scores_before[i] = p.score;
        if let Some(ex) = p.explorer {
            outlook_before[i] = evaluate_move_outlook(state, p.id, ex, steps, true, 2);
            runway_before[i] = measure_safe_runway(state, ex, steps) as f32;
        }
        matches_before[i] = count_board_goal_matches(state, p) as f32;
        if p.id != actor_id {
            let w = opponent_threat_weight(state, p, me.score);
            opp_weights[i] = w;
            opp_weight_sum += w;
        }
    }
    let inv_opp_w = if opp_weight_sum > 1e-6 {
        1.0 / opp_weight_sum
    } else {
        0.0
    };

    // Precompute reorient flip gain once if actor has explorer
    let my_flip_gain = me
        .explorer
        .map(|ex| {
            let flipped = labyrinth_rules::types::ExplorerState {
                pos: ex.pos,
                facing: ex.facing.flip(),
            };
            let flip_out = evaluate_move_outlook(state, actor_id, flipped, steps, true, 2);
            ((flip_out - outlook_before[actor_id as usize]) / 5.0).clamp(-1.5, 1.5)
        })
        .unwrap_or(0.0);

    let opp_cnt = (n.saturating_sub(1)).max(1) as f32;
    let mut out = Vec::with_capacity(actions.len());

    for &action in actions {
        let mut a = [0.0f32; ACTION_DIM];
        // 1. Action kind one-hot (24 dims: 0..24)
        a[action_kind_index(action)] = 1.0;

        // 2. Card / Power / Spatial extraction
        let (card_opt, power_opt, spatial_coord, rot_or_face, target_pid) = match action {
            GameAction::SetupGoal { card_id } => (Some(card_id), None, None, 0.0, None),
            GameAction::SetupPlace {
                card_id,
                coord,
                rotation,
            }
            | GameAction::PlayCard {
                card_id,
                coord,
                rotation,
            } => (Some(card_id), None, Some(coord), (rotation as f32) / 5.0, None),
            GameAction::SetupExplorer { pos, facing } => (
                state.board.get(&pos.coord).map(|p| p.card_id),
                None,
                Some(pos.coord),
                if facing == Facing::Out { 1.0 } else { 0.0 },
                None,
            ),
            GameAction::ChoosePower { power }
            | GameAction::PowerFaith { power }
            | GameAction::PowerWit { power } => (None, Some(power), None, 0.0, None),
            GameAction::PowerLust {
                hand_card_id,
                power,
            } => (Some(hand_card_id), Some(power), None, 1.0, None),
            GameAction::PowerLogic { coord, rotation } => (
                state.board.get(&coord).map(|p| p.card_id),
                Some(Power::Logic),
                Some(coord),
                (rotation as f32) / 5.0,
                None,
            ),
            GameAction::PowerBrawn { to, rotation, .. } => (
                None,
                Some(Power::Brawn),
                Some(to),
                (rotation as f32) / 5.0,
                None,
            ),
            GameAction::PowerDeviance { coord_a, .. } => {
                (None, Some(Power::Deviance), Some(coord_a), 0.5, None)
            }
            GameAction::PowerCreativity {
                hand_card_id,
                target,
                rotation,
            } => (
                Some(hand_card_id),
                Some(Power::Creativity),
                Some(target),
                (rotation as f32) / 5.0,
                None,
            ),
            GameAction::PowerKnowHow { coord } => (
                state.board.get(&coord).map(|p| p.card_id),
                Some(Power::KnowHow),
                Some(coord),
                0.0,
                None,
            ),
            GameAction::PowerCharm {
                target_player_id,
                facing,
            } => (
                None,
                Some(Power::Charm),
                state.players[target_player_id as usize]
                    .explorer
                    .map(|e| e.pos.coord),
                if facing == Facing::Out { 1.0 } else { 0.0 },
                Some(target_player_id),
            ),
            GameAction::PowerCommand { target_player_id } => (
                None,
                Some(Power::Command),
                state.players[target_player_id as usize]
                    .explorer
                    .map(|e| e.pos.coord),
                if Some(target_player_id) == t1_opt { 1.0 } else { 0.0 },
                Some(target_player_id),
            ),
            GameAction::PowerStealth { dest, facing } => (
                state.board.get(&dest.coord).map(|p| p.card_id),
                Some(Power::Stealth),
                Some(dest.coord),
                if facing == Facing::Out { 1.0 } else { 0.0 },
                None,
            ),
            GameAction::PowerPhilosophy { new_goal_card_id } => {
                (Some(new_goal_card_id), Some(Power::Philosophy), None, 0.0, None)
            }
            GameAction::PowerCuriosity { facing } => (
                None,
                Some(Power::Curiosity),
                my_coord,
                if facing == Facing::Out { 1.0 } else { 0.0 },
                None,
            ),
            GameAction::PowerGusto => (None, Some(Power::Gusto), my_coord, 0.0, None),
            GameAction::PowerGreed => (None, Some(Power::Greed), None, 0.0, None),
            GameAction::PowerSanctuary { protect_perimeter } => (
                None,
                None,
                my_coord,
                if protect_perimeter { 1.0 } else { 0.0 },
                None,
            ),
            GameAction::PowerLuck
            | GameAction::PowerLuckKeep { .. }
            | GameAction::PowerLuckTopDeck { .. } => (None, Some(Power::Luck), None, 0.0, None),
            _ => (None, None, None, 0.0, None),
        };

        // 2. Card & Power features (10 dims: 24..34) + Semantic tags (12 dims: 64..76)
        if let Some(p) = power_opt {
            a[24] = power_base_utility(p) / 5.0;
            a[25] = if p.is_sabotage() { 1.0 } else { 0.0 };
            let tags = power_semantic_tags(p);
            a[64..76].copy_from_slice(&tags);
        } else if let Some(cid) = card_opt {
            let c = state.card(cid);
            let (plist, plen) = c.power_list();
            let mut util_sum = 0.0f32;
            let mut any_sab = false;
            let mut tag_sum = [0.0f32; 12];
            for &p in &plist[..plen] {
                util_sum += power_base_utility(p);
                if p.is_sabotage() {
                    any_sab = true;
                }
                let t = power_semantic_tags(p);
                for j in 0..12 {
                    tag_sum[j] += t[j];
                }
            }
            let inv = 1.0 / (plen as f32);
            a[24] = (util_sum * inv) / 5.0;
            a[25] = if any_sab { 1.0 } else { 0.0 };
            for j in 0..12 {
                a[64 + j] = tag_sum[j] * inv;
            }
        }

        if let Some(cid) = card_opt {
            let c = state.card(cid);
            a[26] = if shares_power_with_goal(state, me, cid) { 1.0 } else { 0.0 };
            a[27] = t1_opt
                .map_or(0.0, |tid| if shares_power_with_goal(state, &state.players[tid as usize], cid) { 1.0 } else { 0.0 });
            a[28] = t2_opt
                .map_or(0.0, |tid| if shares_power_with_goal(state, &state.players[tid as usize], cid) { 1.0 } else { 0.0 });
            let mut matching_opps = 0.0f32;
            for p in &state.players {
                if p.id != actor_id && shares_power_with_goal(state, p, cid) {
                    matching_opps += 1.0;
                }
            }
            a[29] = matching_opps / opp_cnt;

            let mut exits = 0.0f32;
            let mut forks = 0.0f32;
            let mut loops = 0.0f32;
            let mut walls = 0.0f32;
            for t in c.tiles {
                if t.has_outer_portal() {
                    exits += 1.0;
                }
                match t {
                    TileType::Fork => forks += 1.0,
                    TileType::Loop => loops += 1.0,
                    TileType::Wall => walls += 1.0,
                    _ => {}
                }
            }
            a[30] = exits / 6.0;
            a[31] = forks / 6.0;
            a[32] = loops / 6.0;
            a[33] = walls / 6.0;
        }

        // 3. Spatial geometry (8 dims: 34..42)
        if let Some(sc) = spatial_coord {
            if let Some(mc) = my_coord {
                let d = hex_distance(sc, mc);
                a[34] = 1.0 / (1.0 + d as f32);
                a[35] = if d <= 1 { 1.0 } else { 0.0 };
            }
            if let Some(tc) = t1_coord {
                let d = hex_distance(sc, tc);
                a[36] = 1.0 / (1.0 + d as f32);
                a[37] = if d <= 1 { 1.0 } else { 0.0 };
            }
            if let Some(tc) = t2_coord {
                let d = hex_distance(sc, tc);
                a[38] = 1.0 / (1.0 + d as f32);
                a[39] = if d <= 1 { 1.0 } else { 0.0 };
            }
            a[40] = if hex_distance(HexCoord::ORIGIN, sc) >= INFINITE_PLAYMAT_RADIUS {
                1.0
            } else {
                0.0
            };
        }
        a[41] = rot_or_face;

        // 4. Multi-opponent exact 1-step post-action deltas (22 dims: 42..64)
        if let Ok(next) = apply_action(state, action) {
            if let GamePhase::GameOver { winner_ids, .. } = &next.phase {
                if winner_ids.contains(&actor_id) {
                    a[42] = 1.0;
                } else if winner_ids.is_empty() {
                    a[44] = 1.0;
                } else {
                    a[43] = 1.0;
                }
            }
            let ai = actor_id as usize;
            let me_after = &next.players[ai];
            a[45] = ((me_after.score - scores_before[ai]) as f32 / target).clamp(-1.0, 1.0);
            let my_out_after = me_after
                .explorer
                .map(|ex| evaluate_move_outlook(&next, actor_id, ex, steps, true, 2))
                .unwrap_or(0.0);
            let my_rw_after = me_after
                .explorer
                .map(|ex| measure_safe_runway(&next, ex, steps) as f32)
                .unwrap_or(0.0);
            let my_m_after = count_board_goal_matches(&next, me_after) as f32;
            a[46] = ((my_out_after - outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
            a[47] = ((my_rw_after - runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
            a[48] = ((my_m_after - matches_before[ai]) / 5.0).clamp(-1.0, 1.0);

            // Compute deltas across ALL opponents (and extract Threat 1 & Threat 2 directly!)
            let mut w_score_d = 0.0f32;
            let mut w_out_d = 0.0f32;
            let mut w_rw_d = 0.0f32;
            for p_after in &next.players {
                if p_after.id == actor_id {
                    continue;
                }
                let pi = p_after.id as usize;
                let sd = ((p_after.score - scores_before[pi]) as f32 / target).clamp(-1.0, 1.0);
                let out_after = p_after
                    .explorer
                    .map(|ex| evaluate_move_outlook(&next, p_after.id, ex, steps, true, 2))
                    .unwrap_or(0.0);
                let rw_after = p_after
                    .explorer
                    .map(|ex| measure_safe_runway(&next, ex, steps) as f32)
                    .unwrap_or(0.0);
                let od = ((out_after - outlook_before[pi]) / 5.0).clamp(-1.5, 1.5);
                let rd = ((rw_after - runway_before[pi]) / 5.0).clamp(-1.0, 1.0);

                let w = opp_weights[pi];
                w_score_d += w * sd;
                w_out_d += w * od;
                w_rw_d += w * rd;

                if Some(p_after.id) == t1_opt {
                    let md = ((count_board_goal_matches(&next, p_after) as f32 - matches_before[pi])
                        / 5.0)
                        .clamp(-1.0, 1.0);
                    a[49] = sd;
                    a[50] = od;
                    a[51] = rd;
                    a[52] = md;
                } else if Some(p_after.id) == t2_opt {
                    let md = ((count_board_goal_matches(&next, p_after) as f32 - matches_before[pi])
                        / 5.0)
                        .clamp(-1.0, 1.0);
                    a[53] = sd;
                    a[54] = od;
                    a[55] = rd;
                    a[56] = md;
                }
            }
            a[57] = (w_score_d * inv_opp_w).clamp(-1.0, 1.0);
            a[58] = (w_out_d * inv_opp_w).clamp(-1.5, 1.5);
            a[59] = (w_rw_d * inv_opp_w).clamp(-1.0, 1.0);

            // Best-Power Combo Preview for PlayCard actions!
            if let GameAction::PlayCard { card_id, .. } = action {
                let pv = preview_playcard_powers(&next, actor_id, card_id, t1_opt);
                a[60..64].copy_from_slice(&pv);
            } else if matches!(action, GameAction::PowerFizzle) {
                a[63] = -1.0;
            }
        }

        // 5. Avatar, Turn-Order, & Target-Threat features (8 dims: 76..84)
        if matches!(action, GameAction::UseAvatarAbility) {
            match me.avatar_ability {
                AvatarAbility::QuickStep => a[76] = 1.0,
                AvatarAbility::FreeReorient => {
                    a[77] = 1.0;
                    a[80] = my_flip_gain;
                }
                AvatarAbility::CycleHand => a[78] = 1.0,
                AvatarAbility::Ward => a[79] = 1.0,
            }
        }
        if matches!(action, GameAction::PowerSanctuary { .. }) {
            a[79] = 1.0;
        }
        if matches!(action, GameAction::PowerCuriosity { .. }) {
            a[80] = my_flip_gain;
        }
        if let Some(tid) = target_pid {
            a[81] = if Some(tid) == t1_opt { 1.0 } else { 0.0 };
            a[82] = if Some(tid) == t2_opt { 1.0 } else { 0.0 };
        }
        if matches!(
            action,
            GameAction::ChooseTurnOrder {
                order: TurnOrderChoice::PlayFirst
            }
        ) {
            a[83] = 1.0;
        }

        out.push(a);
    }

    out
}
