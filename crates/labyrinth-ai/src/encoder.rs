use labyrinth_deck::TileType;
use labyrinth_rules::engine::{
    apply_action, get_acting_player_index, get_legal_actions, shares_power_with_goal,
};
use labyrinth_rules::graph::{StepOutcome, step_explorer};
use crate::heuristic::{
    count_board_goal_matches, evaluate_move_outlook, measure_safe_runway, power_base_utility,
    prune_candidate_actions,
};
use labyrinth_rules::hex::{hex_distance, INFINITE_PLAYMAT_RADIUS};
use labyrinth_rules::types::{
    ConnectivityMode, DeckExhaustionMode, Facing, GameAction, GamePhase, GameState, HexCoord,
    PlayerId,
};

pub const STATE_DIM: usize = 144;
pub const ACTION_DIM: usize = 48;
pub const MAX_CANDIDATE_ACTIONS: usize = 40;
pub const MAX_PLAYERS: usize = 6;

/// Extracts a 144-dim generalist, rule-conditioned, ego-centric state feature vector.
/// Seat 0 in the player block is ALWAYS the currently acting player (`actor_id`),
/// seats 1..N-1 follow clockwise, and unused seats are zero-masked.
pub fn encode_state(state: &GameState) -> [f32; STATE_DIM] {
    let mut f = [0.0f32; STATE_DIM];
    let n = state.players.len();
    let actor_id = get_acting_player_index(state).unwrap_or(state.active_player_index);
    let target = (state.target_points.max(1)) as f32;
    let rs = &state.ruleset;

    let mut idx = 0usize;

    // --- 1. Ruleset & Meta Conditioning (26 dims) ---
    if (2..=6).contains(&n) {
        f[idx + (n - 2)] = 1.0;
    }
    idx += 5;

    f[idx] = (target / 15.0).clamp(0.0, 2.0);
    f[idx + 1] = (1.0 / target).clamp(0.0, 1.0);
    f[idx + 2] = (rs.steps_per_move as f32) / 5.0;
    f[idx + 3] = (rs.match_points as f32) / 2.0;
    f[idx + 4] = (rs.mismatch_points as f32) / 2.0;
    f[idx + 5] = (rs.dead_end_penalty as f32) / 2.0;
    f[idx + 6] = if rs.allow_negative_scores { 1.0 } else { 0.0 };
    idx += 7;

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
    idx += 5;
    debug_assert_eq!(idx, 26);

    // --- 2. Game Progress & Phase (16 dims) ---
    let board_len = state.board.len() as f32;
    f[idx] = (state.draw_pile.len() as f32) / 120.0;
    f[idx + 1] = (state.discard_pile.len() as f32) / 120.0;
    f[idx + 2] = board_len / 120.0;
    f[idx + 3] = ((state.turn as f32) / 100.0).clamp(0.0, 2.0);
    idx += 4;

    let (phase_i, steps_rem, is_greed_b, greed_d, same_ctrl) = match &state.phase {
        GamePhase::SetupGoal { .. } => (0, 0.0, 0.0, 0.0, 1.0),
        GamePhase::SetupPlace { .. } => (1, 0.0, 0.0, 0.0, 1.0),
        GamePhase::SetupExplorer { .. } => (2, 0.0, 0.0, 0.0, 1.0),
        GamePhase::Move(mv) => (
            3,
            (mv.steps_remaining as f32) / (rs.steps_per_move.max(1) as f32),
            0.0,
            0.0,
            if mv.controller_player_id == mv.target_player_id {
                1.0
            } else {
                0.0
            },
        ),
        GamePhase::PlayCard {
            is_greed_bonus,
            greed_depth,
        } => (
            4,
            0.0,
            if *is_greed_bonus { 1.0 } else { 0.0 },
            (*greed_depth as f32 / 4.0).clamp(0.0, 1.0),
            1.0,
        ),
        GamePhase::ChoosePower {
            is_greed_bonus,
            greed_depth,
            ..
        } => (
            5,
            0.0,
            if *is_greed_bonus { 1.0 } else { 0.0 },
            (*greed_depth as f32 / 4.0).clamp(0.0, 1.0),
            1.0,
        ),
        GamePhase::ResolvePower {
            pending,
            is_greed_bonus,
        } => (
            6,
            0.0,
            if *is_greed_bonus { 1.0 } else { 0.0 },
            (pending.greed_depth as f32 / 4.0).clamp(0.0, 1.0),
            1.0,
        ),
        GamePhase::DrawExhausted { .. } => (7, 0.0, 0.0, 0.0, 1.0),
        GamePhase::GameOver { .. } => (7, 0.0, 0.0, 0.0, 0.0),
    };
    f[idx + phase_i] = 1.0;
    idx += 8;
    f[idx] = steps_rem;
    f[idx + 1] = is_greed_b;
    f[idx + 2] = greed_d;
    f[idx + 3] = same_ctrl;
    idx += 4;
    debug_assert_eq!(idx, 42);

    // --- 3. Ego-Centric 6-Player Block (6 * 12 = 72 dims) ---
    let best_score = state.players.iter().map(|p| p.score).max().unwrap_or(0);
    let playmat_rad = rs.effective_playmat_radius();
    let board_denom = board_len.max(1.0);

    for rel in 0..MAX_PLAYERS {
        if rel < n {
            let pid = ((actor_id as usize + rel) % n) as PlayerId;
            let p = &state.players[pid as usize];
            f[idx] = 1.0; // active seat
            f[idx + 1] = ((p.score as f32) / target).clamp(-0.5, 1.5);
            f[idx + 2] = (((state.target_points - p.score).max(0) as f32) / target).clamp(0.0, 1.5);
            f[idx + 3] = (((p.score - best_score) as f32) / target).clamp(-1.5, 0.5);
            f[idx + 4] = if p.score == best_score { 1.0 } else { 0.0 };
            f[idx + 5] = (p.hand.len() as f32) / 5.0;
            f[idx + 6] = if p.goal_card_id.is_some() { 1.0 } else { 0.0 };
            f[idx + 7] = (count_board_goal_matches(state, p) as f32) / board_denom;
            if let Some(ex) = p.explorer {
                let outlook = evaluate_move_outlook(state, pid, ex, rs.steps_per_move, true, 3);
                let runway = measure_safe_runway(state, ex, rs.steps_per_move) as f32;
                let step = step_explorer(&state.board, &state.cards, ex, playmat_rad);
                let void_or_dead = matches!(step, StepOutcome::Void | StepOutcome::DeadEnd);
                let on_rim = hex_distance(HexCoord::ORIGIN, ex.pos.coord) >= INFINITE_PLAYMAT_RADIUS;
                f[idx + 8] = (outlook / 5.0).clamp(-1.5, 2.0);
                f[idx + 9] = runway / (rs.steps_per_move.max(1) as f32);
                f[idx + 10] = if void_or_dead { 1.0 } else { 0.0 };
                f[idx + 11] = if on_rim { 1.0 } else { 0.0 };
            }
        }
        idx += 12;
    }
    debug_assert_eq!(idx, 114);

    // --- 4. Acting Player Power Histogram (16 dims) + Tactical Context (14 dims) ---
    let me = &state.players[actor_id as usize];
    for &cid in &me.hand {
        let card = state.card(cid);
        f[idx + card.powers[0].index()] += 0.25;
        f[idx + card.powers[1].index()] += 0.25;
    }
    if let Some(gid) = me.goal_card_id {
        let goal = state.card(gid);
        f[idx + goal.powers[0].index()] += 0.5;
        f[idx + goal.powers[1].index()] += 0.5;
    }
    idx += 16;
    debug_assert_eq!(idx, 130);

    // Tactical summary (14 dims)
    let (leader_id, leader_score) = find_leader_opponent(state, actor_id);
    let my_coord = me.explorer.map(|e| e.pos.coord);
    let leader_coord = leader_id.and_then(|lid| state.players[lid as usize].explorer.map(|e| e.pos.coord));

    f[idx] = match (my_coord, leader_coord) {
        (Some(a), Some(b)) => 1.0 / (1.0 + hex_distance(a, b) as f32),
        _ => 0.0,
    };
    f[idx + 1] = ((leader_score - me.score) as f32 / target).clamp(-1.5, 1.5);
    f[idx + 2] = ((leader_score as f32) / target).clamp(0.0, 1.5);
    f[idx + 3] = (state.telemetry.reshuffles as f32 / 5.0).clamp(0.0, 1.0);
    f[idx + 4] = (state.telemetry.dead_ends as f32 / 30.0).clamp(0.0, 1.0);
    f[idx + 5] = (state.telemetry.voids as f32 / 15.0).clamp(0.0, 1.0);

    // Pending power / active card cues (8 dims)
    match &state.phase {
        GamePhase::ResolvePower { pending, .. } => {
            f[idx + 6] = power_base_utility(pending.power) / 5.0;
            f[idx + 7] = if pending.power.is_sabotage() { 1.0 } else { 0.0 };
            f[idx + 8] = (pending.chain_sources.len() as f32 / 4.0).clamp(0.0, 1.0);
            f[idx + 9] = (pending.power.index() as f32) / 15.0;
        }
        GamePhase::ChoosePower { played_card_id, .. } => {
            let c = state.card(*played_card_id);
            f[idx + 6] = power_base_utility(c.powers[0]) / 5.0;
            f[idx + 7] = power_base_utility(c.powers[1]) / 5.0;
            f[idx + 8] = if c.powers[0].is_sabotage() { 1.0 } else { 0.0 };
            f[idx + 9] = if c.powers[1].is_sabotage() { 1.0 } else { 0.0 };
        }
        _ => {}
    }

    // Distance of my explorer & leader explorer from origin + hand goal-synergy count
    let hand_goal_matches = me
        .hand
        .iter()
        .filter(|&&cid| shares_power_with_goal(state, me, cid))
        .count() as f32;
    f[idx + 10] = hand_goal_matches / 5.0;
    f[idx + 11] = my_coord
        .map(|c| (hex_distance(HexCoord::ORIGIN, c) as f32 / 6.0).clamp(0.0, 1.5))
        .unwrap_or(0.0);
    f[idx + 12] = leader_coord
        .map(|c| (hex_distance(HexCoord::ORIGIN, c) as f32 / 6.0).clamp(0.0, 1.5))
        .unwrap_or(0.0);
    f[idx + 13] = if leader_score >= state.target_points - 2 {
        1.0
    } else {
        0.0
    };
    idx += 14;
    debug_assert_eq!(idx, STATE_DIM);

    f
}

#[inline]
fn find_leader_opponent(state: &GameState, actor_id: PlayerId) -> (Option<PlayerId>, i16) {
    let mut best_id = None;
    let mut best_score = i16::MIN;
    for p in &state.players {
        if p.id == actor_id {
            continue;
        }
        if p.score > best_score {
            best_score = p.score;
            best_id = Some(p.id);
        }
    }
    (best_id, if best_id.is_some() { best_score } else { 0 })
}

/// Returns up to `MAX_CANDIDATE_ACTIONS` legal actions pruned around the acting player and leader.
pub fn get_candidate_actions(state: &GameState, rng_state: &mut u32) -> Vec<GameAction> {
    let raw = get_legal_actions(state, 200);
    if raw.len() <= MAX_CANDIDATE_ACTIONS {
        return raw;
    }
    let actor_id = get_acting_player_index(state).unwrap_or(state.active_player_index);
    prune_candidate_actions(state, raw, MAX_CANDIDATE_ACTIONS, rng_state, actor_id)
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
        GameAction::PowerLuck => 17,
        GameAction::PowerPhilosophy { .. } => 18,
        GameAction::PowerFaith { .. } => 19,
        GameAction::PowerWit { .. } => 20,
        GameAction::PowerGreed => 21,
        GameAction::PowerLust { .. } => 21, // shares chaining slot; disambiguated by power features
        GameAction::ChooseExhaustion { .. } => 6,
    }
}

/// Extracts a 48-dim feature vector for every candidate action, including exact 1-step
/// tactical lookahead deltas (score, runway, outlook for both `me` and `leader`)!
pub fn encode_actions(state: &GameState, actions: &[GameAction]) -> Vec<[f32; ACTION_DIM]> {
    let actor_id = get_acting_player_index(state).unwrap_or(state.active_player_index);
    let me = &state.players[actor_id as usize];
    let (leader_opt, leader_score_before) = find_leader_opponent(state, actor_id);
    let target = (state.target_points.max(1)) as f32;
    let steps = state.ruleset.steps_per_move;

    let my_coord = me.explorer.map(|e| e.pos.coord);
    let leader_coord =
        leader_opt.and_then(|lid| state.players[lid as usize].explorer.map(|e| e.pos.coord));

    let my_outlook_before = me
        .explorer
        .map(|ex| evaluate_move_outlook(state, actor_id, ex, steps, true, 3))
        .unwrap_or(0.0);
    let my_runway_before = me
        .explorer
        .map(|ex| measure_safe_runway(state, ex, steps) as f32)
        .unwrap_or(0.0);
    let my_matches_before = count_board_goal_matches(state, me) as f32;

    let (leader_outlook_before, leader_runway_before, leader_matches_before) =
        if let Some(lid) = leader_opt {
            let lp = &state.players[lid as usize];
            let lo = lp
                .explorer
                .map(|ex| evaluate_move_outlook(state, lid, ex, steps, true, 2))
                .unwrap_or(0.0);
            let lr = lp
                .explorer
                .map(|ex| measure_safe_runway(state, ex, steps) as f32)
                .unwrap_or(0.0);
            let lm = count_board_goal_matches(state, lp) as f32;
            (lo, lr, lm)
        } else {
            (0.0, 0.0, 0.0)
        };

    let mut out = Vec::with_capacity(actions.len());
    for &action in actions {
        let mut a = [0.0f32; ACTION_DIM];
        // 1. Action kind one-hot (22 dims)
        a[action_kind_index(action)] = 1.0;

        // 2. Card / Power features (8 dims: 22..30)
        let (card_opt, power_opt, spatial_coord, rot_or_face) = match action {
            GameAction::SetupGoal { card_id } => (Some(card_id), None, None, 0.0),
            GameAction::SetupPlace {
                card_id,
                coord,
                rotation,
            }
            | GameAction::PlayCard {
                card_id,
                coord,
                rotation,
            } => (Some(card_id), None, Some(coord), (rotation as f32) / 5.0),
            GameAction::SetupExplorer { pos, facing } => (
                state.board.get(&pos.coord).map(|p| p.card_id),
                None,
                Some(pos.coord),
                if facing == Facing::Out { 1.0 } else { 0.0 },
            ),
            GameAction::ChoosePower { power }
            | GameAction::PowerFaith { power }
            | GameAction::PowerWit { power } => (None, Some(power), None, 0.0),
            GameAction::PowerLust {
                hand_card_id,
                power,
            } => (Some(hand_card_id), Some(power), None, 1.0),
            GameAction::PowerLogic { coord, rotation } => (
                state.board.get(&coord).map(|p| p.card_id),
                Some(labyrinth_rules::Power::Logic),
                Some(coord),
                (rotation as f32) / 5.0,
            ),
            GameAction::PowerBrawn { to, rotation, .. } => (
                None,
                Some(labyrinth_rules::Power::Brawn),
                Some(to),
                (rotation as f32) / 5.0,
            ),
            GameAction::PowerDeviance { coord_a, .. } => (
                None,
                Some(labyrinth_rules::Power::Deviance),
                Some(coord_a),
                0.5,
            ),
            GameAction::PowerCreativity {
                hand_card_id,
                target,
                rotation,
            } => (
                Some(hand_card_id),
                Some(labyrinth_rules::Power::Creativity),
                Some(target),
                (rotation as f32) / 5.0,
            ),
            GameAction::PowerKnowHow { coord } => (
                state.board.get(&coord).map(|p| p.card_id),
                Some(labyrinth_rules::Power::KnowHow),
                Some(coord),
                0.0,
            ),
            GameAction::PowerCharm {
                target_player_id,
                facing,
            } => (
                None,
                Some(labyrinth_rules::Power::Charm),
                state.players[target_player_id as usize]
                    .explorer
                    .map(|e| e.pos.coord),
                if facing == Facing::Out { 1.0 } else { 0.0 },
            ),
            GameAction::PowerCommand { target_player_id } => (
                None,
                Some(labyrinth_rules::Power::Command),
                state.players[target_player_id as usize]
                    .explorer
                    .map(|e| e.pos.coord),
                if Some(target_player_id) == leader_opt {
                    1.0
                } else {
                    0.0
                },
            ),
            GameAction::PowerStealth { dest, facing } => (
                state.board.get(&dest.coord).map(|p| p.card_id),
                Some(labyrinth_rules::Power::Stealth),
                Some(dest.coord),
                if facing == Facing::Out { 1.0 } else { 0.0 },
            ),
            GameAction::PowerPhilosophy { new_goal_card_id } => (
                Some(new_goal_card_id),
                Some(labyrinth_rules::Power::Philosophy),
                None,
                0.0,
            ),
            _ => (None, None, None, 0.0),
        };

        if let Some(p) = power_opt {
            a[22] = power_base_utility(p) / 5.0;
            a[23] = if p.is_sabotage() { 1.0 } else { 0.0 };
        } else if let Some(cid) = card_opt {
            let c = state.card(cid);
            a[22] = (power_base_utility(c.powers[0]) + power_base_utility(c.powers[1])) / 10.0;
            a[23] = if c.powers[0].is_sabotage() || c.powers[1].is_sabotage() {
                1.0
            } else {
                0.0
            };
        }

        if let Some(cid) = card_opt {
            let c = state.card(cid);
            a[24] = if shares_power_with_goal(state, me, cid) {
                1.0
            } else {
                0.0
            };
            a[25] = if let Some(lid) = leader_opt {
                if shares_power_with_goal(state, &state.players[lid as usize], cid) {
                    1.0
                } else {
                    0.0
                }
            } else {
                0.0
            };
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
            a[26] = exits / 6.0;
            a[27] = forks / 6.0;
            a[28] = loops / 6.0;
            a[29] = walls / 6.0;
        }

        // 3. Spatial geometry (6 dims: 30..36)
        if let Some(sc) = spatial_coord {
            if let Some(mc) = my_coord {
                let d = hex_distance(sc, mc);
                a[30] = 1.0 / (1.0 + d as f32);
                a[32] = if d <= 1 { 1.0 } else { 0.0 };
            }
            if let Some(lc) = leader_coord {
                let d = hex_distance(sc, lc);
                a[31] = 1.0 / (1.0 + d as f32);
                a[33] = if d <= 1 { 1.0 } else { 0.0 };
            }
            a[34] = if hex_distance(HexCoord::ORIGIN, sc) >= INFINITE_PLAYMAT_RADIUS {
                1.0
            } else {
                0.0
            };
        }
        a[35] = rot_or_face;

        // 4. Exact 1-step post-action lookahead deltas (12 dims: 36..48)
        if let Ok(next) = apply_action(state, action) {
            if let GamePhase::GameOver { winner_ids, .. } = &next.phase {
                if winner_ids.contains(&actor_id) {
                    a[36] = 1.0;
                } else if winner_ids.is_empty() {
                    a[38] = 1.0;
                } else {
                    a[37] = 1.0;
                }
            }
            let me_after = &next.players[actor_id as usize];
            a[39] = ((me_after.score - me.score) as f32 / target).clamp(-1.0, 1.0);
            let my_out_after = me_after
                .explorer
                .map(|ex| evaluate_move_outlook(&next, actor_id, ex, steps, true, 3))
                .unwrap_or(0.0);
            let my_rw_after = me_after
                .explorer
                .map(|ex| measure_safe_runway(&next, ex, steps) as f32)
                .unwrap_or(0.0);
            let my_m_after = count_board_goal_matches(&next, me_after) as f32;
            a[41] = ((my_out_after - my_outlook_before) / 5.0).clamp(-1.5, 1.5);
            a[43] = ((my_rw_after - my_runway_before) / 5.0).clamp(-1.0, 1.0);
            a[45] = ((my_m_after - my_matches_before) / 5.0).clamp(-1.0, 1.0);

            if let Some(lid) = leader_opt {
                let l_after = &next.players[lid as usize];
                a[40] = ((l_after.score - leader_score_before) as f32 / target).clamp(-1.0, 1.0);
                let l_out_after = l_after
                    .explorer
                    .map(|ex| evaluate_move_outlook(&next, lid, ex, steps, true, 2))
                    .unwrap_or(0.0);
                let l_rw_after = l_after
                    .explorer
                    .map(|ex| measure_safe_runway(&next, ex, steps) as f32)
                    .unwrap_or(0.0);
                let l_m_after = count_board_goal_matches(&next, l_after) as f32;
                a[42] = ((l_out_after - leader_outlook_before) / 5.0).clamp(-1.5, 1.5);
                a[44] = ((l_rw_after - leader_runway_before) / 5.0).clamp(-1.0, 1.0);
                a[46] = ((l_m_after - leader_matches_before) / 5.0).clamp(-1.0, 1.0);
            }
            a[47] = if matches!(action, GameAction::PowerFizzle) {
                1.0
            } else {
                0.0
            };
        }

        out.push(a);
    }

    out
}
