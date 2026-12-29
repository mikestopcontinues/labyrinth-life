use super::AiDifficulty;
use super::outlook::{evaluate_hijack_command_outlook, evaluate_move_outlook, measure_safe_runway};
use lablife_core::next_rng;
use lablife_rules::engine::shares_power_with_goal;
use lablife_rules::hex::hex_distance;
use lablife_rules::types::{
    GameAction, GamePhase, GameState, GoalSwapMode, HexCoord, PlayerId, PlayerState, Power,
};

#[inline]
pub fn power_base_utility(power: Power) -> f32 {
    match power {
        Power::Gusto => 4.2,
        Power::Stealth => 4.0,
        Power::Greed => 3.8,
        Power::Command => 3.4,
        Power::Curiosity => 2.8,
        Power::Charm => 2.6,
        Power::Brawn => 2.4,
        Power::Logic => 2.3,
        Power::Creativity => 2.2,
        Power::Lust => 2.1,
        Power::Faith => 2.0,
        Power::Wit => 1.9,
        Power::Deviance => 1.7,
        Power::Philosophy => 1.6,
        Power::KnowHow => 1.4,
        Power::Luck => 1.2,
    }
}

pub fn count_board_matches_for_card(state: &GameState, goal_card_id: lablife_core::CardId) -> u32 {
    let card = state.card(goal_card_id);
    let mask = if state.ruleset.avatar_single_power_goal {
        card.powers[0].bit()
    } else {
        card.power_mask()
    };
    if mask == 0 {
        return 0;
    }
    state
        .board
        .values()
        .filter(|p| (state.card(p.card_id).power_mask() & mask) != 0)
        .count() as u32
}

pub fn count_board_goal_matches(state: &GameState, player: &PlayerState) -> u32 {
    if player.goal_card_id.is_none() {
        return 0;
    }
    state
        .board
        .values()
        .filter(|p| shares_power_with_goal(state, player, p.card_id))
        .count() as u32
}

/// Public-information expectation heuristic for `ChooseVoidGoal` (never peeks at hidden draw pile):
/// shared by both Heuristic AI (`choose_ai_action`) and MCTS interior fast-forwarding (`mcts/tree.rs`).
#[inline]
pub(crate) fn should_swap_void_goal(state: &GameState, player_id: PlayerId) -> bool {
    let p = &state.players[player_id as usize];
    let current_matches = count_board_goal_matches(state, p) as f32;
    if state.ruleset.goal_swap_mode == GoalSwapMode::Crossroads3
        && !state.crossroads_cards.is_empty()
    {
        let best_cr = state
            .crossroads_cards
            .iter()
            .map(|&cid| count_board_matches_for_card(state, cid))
            .max()
            .unwrap_or(0) as f32;
        best_cr > current_matches
    } else if state.ruleset.goal_swap_mode == GoalSwapMode::Draw2Pick1 {
        let expected_best2 = 0.312 * (state.board.len() as f32);
        current_matches + 0.35 < expected_best2
    } else {
        let expected_random = 0.2353 * (state.board.len() as f32);
        current_matches + 0.5 < expected_random
    }
}

#[inline]
pub fn opponent_threat_weight(state: &GameState, opp: &PlayerState, my_score: i16) -> f32 {
    let target = (state.target_points.max(1)) as f32;
    let progress = (opp.score.max(0) as f32 / target).clamp(0.0, 1.0);
    let lead_over_me = (opp.score - my_score).max(0) as f32;
    0.5 + progress * progress * 4.2 + lead_over_me * 0.45
}

pub fn evaluate_state_for_player(
    state: &GameState,
    player_id: PlayerId,
    difficulty: AiDifficulty,
) -> f32 {
    if let GamePhase::GameOver { winner_ids, .. } = &state.phase {
        if winner_ids.contains(&player_id) {
            let clean_win = winner_ids
                .iter()
                .all(|&w| lablife_rules::engine::is_teammate(state, w, player_id));
            return if clean_win { 10_000.0 } else { 2_000.0 };
        }
        return if winner_ids.is_empty() {
            -500.0
        } else {
            -10_000.0
        };
    }

    let me = &state.players[player_id as usize];
    let my_eff = lablife_rules::engine::effective_team_score(state, player_id);
    let eff_target = state.effective_target_points();
    let mut best_opp = i16::MIN;
    for p in &state.players {
        if lablife_rules::engine::is_teammate(state, p.id, player_id) {
            continue;
        }
        let opp_eff = lablife_rules::engine::effective_team_score(state, p.id);
        if opp_eff > best_opp {
            best_opp = opp_eff;
        }
    }
    if best_opp == i16::MIN {
        best_opp = 0;
    }

    let is_hard = difficulty == AiDifficulty::Hard;
    let is_med = difficulty == AiDifficulty::Medium;

    let mut value = (my_eff as f32) * 14.0 - (best_opp as f32) * 10.5;
    if my_eff >= eff_target - 2 {
        value += 8.0;
    }

    let my_runway_steps = if is_hard {
        lablife_rules::types::STEPS_PER_MOVE
    } else if is_med {
        3
    } else {
        0
    };
    if let Some(ex) = me.explorer {
        let eval_steps = state
            .paused_move
            .filter(|m| m.target_player_id == player_id)
            .map_or(lablife_rules::types::STEPS_PER_MOVE, |m| m.steps_remaining);
        let outlook =
            evaluate_move_outlook(state, player_id, ex, eval_steps, true, my_runway_steps);
        value += outlook * if is_hard { 5.4 } else { 4.2 };
        if is_hard || is_med {
            let imm_runway = measure_safe_runway(state, ex, eval_steps);
            if imm_runway < 2 {
                value -= if is_hard { 8.5 } else { 4.5 };
            }
        }
    }

    let mut weighted_threat = 0.0f32;
    let mut total_weight = 0.0f32;
    for p in &state.players {
        if lablife_rules::engine::is_teammate(state, p.id, player_id) {
            continue;
        }
        let Some(ex) = p.explorer else { continue };
        let w = opponent_threat_weight(state, p, my_eff);
        let opp_outlook = evaluate_move_outlook(
            state,
            p.id,
            ex,
            lablife_rules::types::STEPS_PER_MOVE,
            true,
            if is_hard { 2 } else { 0 },
        );
        weighted_threat += opp_outlook * w;
        total_weight += w;

        let opp_eff = lablife_rules::engine::effective_team_score(state, p.id);
        let opp_imminent = if state.is_twin_explorers
            && state.ruleset.two_player_mode
                == lablife_rules::types::TwoPlayerMode::TwinExplorersMin
        {
            let partner_done = lablife_rules::engine::partner_seat(state, p.id)
                .is_some_and(|pid| state.players[pid as usize].score >= eff_target);
            partner_done && (p.score as f32) + opp_outlook >= (eff_target as f32) - 0.5
        } else {
            (opp_eff as f32) + opp_outlook >= (eff_target as f32) - 0.5
        };
        if (is_hard || is_med) && opp_imminent {
            value -= if is_hard { 68.0 } else { 34.0 };
        }
    }

    if (is_hard || is_med) && total_weight > 0.0 {
        let scale = if is_hard { 4.4 } else { 2.1 };
        value -= (weighted_threat / total_weight) * scale;
    }

    value += (count_board_goal_matches(state, me) as f32) * 1.0;

    // Cap hand evaluation to top-3 cards so TrimHand / Draw2Keep3 / Draw3Keep3 / Greed
    // never double-count temporary 4-5 card hands, and score cards without hardcoded power bias!
    let mut card_vals: Vec<f32> = me
        .hand
        .iter()
        .map(|&cid| {
            let mut cv = 0.45f32;
            if shares_power_with_goal(state, me, cid) {
                cv += 0.55;
            }
            cv
        })
        .collect();
    if card_vals.len() > 3 {
        card_vals.sort_by(|a, b| b.total_cmp(a));
        card_vals.truncate(3);
    }
    value += card_vals.iter().sum::<f32>();

    value
}

/// Index-returning variant of `prune_candidate_actions` (avoids cloning `actions` when
/// `get_candidate_actions` scores non-placement phases). Bit-identical RNG & sort order.
pub fn prune_candidate_indices(
    state: &GameState,
    actions: &[GameAction],
    limit: usize,
    rng_state: &mut u32,
    actor_id: PlayerId,
) -> Vec<usize> {
    if actions.len() <= limit {
        return (0..actions.len()).collect();
    }

    let my_coord = state.players[actor_id as usize]
        .explorer
        .map(|e| e.pos.coord);

    let mut leader_coord: Option<HexCoord> = None;
    let mut best_opp = i16::MIN;
    for p in &state.players {
        if lablife_rules::engine::is_teammate(state, p.id, actor_id) {
            continue;
        }
        if let Some(ex) = p.explorer
            && p.score > best_opp
        {
            best_opp = p.score;
            leader_coord = Some(ex.pos.coord);
        }
    }

    let mut anchors = [HexCoord::ORIGIN; 6];
    let mut n_anchors = 0usize;
    if let Some(c) = my_coord {
        anchors[n_anchors] = c;
        n_anchors += 1;
    }
    if let Some(c) = leader_coord
        && !anchors[..n_anchors].contains(&c)
    {
        anchors[n_anchors] = c;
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
    let anchor_slice = &anchors[..n_anchors];

    let min_dist = |coord: HexCoord| -> f32 {
        if anchor_slice.is_empty() {
            return 5.0;
        }
        let mut best = f32::INFINITY;
        for (i, &a) in anchor_slice.iter().enumerate() {
            let d = (hex_distance(coord, a) as f32) + if i >= 2 { 0.6 } else { 0.0 };
            if d < best {
                best = d;
            }
        }
        best
    };

    let mut scored: Vec<(usize, f32)> = actions
        .iter()
        .enumerate()
        .map(|(idx, &a)| {
            let (ns, r) = next_rng(*rng_state);
            *rng_state = ns;
            let mut priority = (r as f32) * 0.45;
            match a {
                GameAction::PlayCard { coord, .. } | GameAction::SetupPlace { coord, .. } => {
                    priority += 10.0 - min_dist(coord) * 2.2;
                }
                GameAction::PowerBrawn { from, to, .. } => {
                    priority += 10.0 - min_dist(from) * 1.4 - min_dist(to) * 1.6;
                }
                GameAction::PowerDeviance {
                    coord_a, coord_b, ..
                } => {
                    priority += 10.0 - min_dist(coord_a) - min_dist(coord_b);
                }
                GameAction::PowerCreativity { target, .. } => {
                    priority += 10.0 - min_dist(target) * 2.0;
                }
                GameAction::PowerCreativityMarket { .. } => {
                    priority += 9.5;
                }
                GameAction::PowerLogic { coord, .. } | GameAction::PowerKnowHow { coord } => {
                    priority += 10.0 - min_dist(coord) * 2.0;
                }
                GameAction::GreedReinventGoal { .. } | GameAction::DraftMarketCard { .. } => {
                    priority += 10.5;
                }
                GameAction::SetupGoal { .. }
                | GameAction::SetupExplorer { .. }
                | GameAction::ChooseTurnOrder { .. }
                | GameAction::UseAvatarAbility
                | GameAction::StepMove { .. }
                | GameAction::ChooseVoidGoal { .. }
                | GameAction::SelectSwappedGoal { .. }
                | GameAction::ChoosePower { .. }
                | GameAction::DeclinePower
                | GameAction::PowerFizzle
                | GameAction::PowerCuriosity { .. }
                | GameAction::PowerCharm { .. }
                | GameAction::PowerGusto
                | GameAction::PowerCommand { .. }
                | GameAction::PowerStealth { .. }
                | GameAction::PowerSanctuary { .. }
                | GameAction::PowerLuck
                | GameAction::PowerPhilosophy { .. }
                | GameAction::PowerFaith { .. }
                | GameAction::PowerWit { .. }
                | GameAction::PowerGreed
                | GameAction::PowerLust { .. }
                | GameAction::DiscardHandCard { .. }
                | GameAction::ChooseExhaustion { .. }
                | GameAction::PauseMoveToPlay => {}
            }
            (idx, priority)
        })
        .collect();

    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    scored.truncate(limit);
    scored.into_iter().map(|(idx, _)| idx).collect()
}

pub fn prune_candidate_actions(
    state: &GameState,
    actions: Vec<GameAction>,
    limit: usize,
    rng_state: &mut u32,
    actor_id: PlayerId,
) -> Vec<GameAction> {
    if actions.len() <= limit {
        return actions;
    }
    let indices = prune_candidate_indices(state, &actions, limit, rng_state, actor_id);
    indices.into_iter().map(|i| actions[i]).collect()
}

pub(crate) fn evaluate_state_after_resolution(
    state: &GameState,
    actor_id: PlayerId,
    difficulty: AiDifficulty,
) -> f32 {
    match &state.phase {
        GamePhase::Move(mv) => {
            let target = &state.players[mv.target_player_id as usize];
            let scorer_id = lablife_rules::engine::move_scorer_id(state, *mv);
            let is_hijack = scorer_id != mv.target_player_id;
            let maximize = mv.controller_player_id == scorer_id;
            let base = evaluate_state_for_player(state, actor_id, difficulty);
            let Some(ex) = target.explorer else {
                return base;
            };
            let runway = if difficulty == AiDifficulty::Hard {
                lablife_rules::types::STEPS_PER_MOVE
            } else {
                3
            };
            let outlook = if is_hijack {
                evaluate_hijack_command_outlook(state, scorer_id, ex, mv.steps_remaining)
            } else {
                evaluate_move_outlook(
                    state,
                    mv.target_player_id,
                    ex,
                    mv.steps_remaining,
                    maximize,
                    runway,
                )
            };
            if scorer_id == actor_id {
                base + outlook * 10.0
            } else {
                let my_score = state.players[actor_id as usize].score;
                let threat =
                    opponent_threat_weight(state, &state.players[scorer_id as usize], my_score);
                base - outlook * (7.0 + threat * 2.5)
            }
        }
        GamePhase::ResolvePower { .. } => {
            evaluate_state_for_player(state, actor_id, difficulty) + 1.5
        }
        GamePhase::SetupGoal { .. }
        | GamePhase::SetupPlace { .. }
        | GamePhase::SetupExplorer { .. }
        | GamePhase::ChooseTurnOrder
        | GamePhase::ChooseVoidGoal { .. }
        | GamePhase::SelectSwappedGoal { .. }
        | GamePhase::PlayCard { .. }
        | GamePhase::ChoosePower { .. }
        | GamePhase::DraftMarket { .. }
        | GamePhase::TrimHand { .. }
        | GamePhase::DrawExhausted { .. }
        | GamePhase::GameOver { .. } => evaluate_state_for_player(state, actor_id, difficulty),
    }
}
