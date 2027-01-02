use super::AiDifficulty;
use super::outlook::{evaluate_hijack_command_outlook, evaluate_move_outlook, measure_safe_runway};
use lablife_core::next_rng;
use lablife_rules::engine::shares_power_with_goal;
use lablife_rules::hex::hex_distance;
use lablife_rules::types::{
    ExplorerState, FreshHexMode, GameAction, GamePhase, GameState, GoalSwapMode, HexCoord,
    PlayerId, PlayerState, Power, STEPS_PER_MOVE,
};

#[inline]
#[must_use]
pub const fn power_base_utility(power: Power) -> f32 {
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

#[must_use]
pub fn count_board_matches_for_card(state: &GameState, goal_card_id: lablife_core::CardId) -> u32 {
    let mask = state.card(goal_card_id).power_mask();
    if mask == 0 {
        return 0;
    }
    state
        .board
        .values()
        .filter(|p| (state.card(p.card_id).power_mask() & mask) != 0)
        .count() as u32
}

#[must_use]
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

/// Public-information expectation heuristic for `ChooseVoidGoal` (never peeks at hidden draw pile).
#[inline]
pub(crate) fn should_swap_void_goal(state: &GameState, player_id: PlayerId) -> bool {
    let p = &state.players[player_id as usize];
    let cur = count_board_goal_matches(state, p);
    let current_matches = cur as f32;
    match state.ruleset.goal_swap {
        GoalSwapMode::Draw2Pick1 => current_matches + 0.35 < 0.312 * (state.board.len() as f32),
        GoalSwapMode::Draw1PickHand => current_matches + 0.30 < 0.340 * (state.board.len() as f32),
        GoalSwapMode::KeepGoalHand => p
            .hand
            .iter()
            .any(|&cid| count_board_matches_for_card(state, cid) > cur),
        GoalSwapMode::BlindTop => current_matches + 0.5 < 0.2353 * (state.board.len() as f32),
    }
}

#[inline]
#[must_use]
pub fn opponent_threat_weight(state: &GameState, opp: &PlayerState, my_score: i16) -> f32 {
    let target = (state.target_points.max(1)) as f32;
    let progress = (opp.score.max(0) as f32 / target).clamp(0.0, 1.0);
    let lead_over_me = (opp.score - my_score).max(0) as f32;
    0.5 + progress * progress * 4.2 + lead_over_me * 0.45
}

#[must_use]
pub fn evaluate_state_for_player(
    state: &GameState,
    player_id: PlayerId,
    difficulty: AiDifficulty,
) -> f32 {
    if let GamePhase::GameOver { winner_ids, .. } = &state.phase {
        if winner_ids.contains(&player_id) {
            return if winner_ids.len() == 1 {
                10_000.0
            } else {
                2_000.0
            };
        }
        return if winner_ids.is_empty() {
            -500.0
        } else {
            -10_000.0
        };
    }

    let me = &state.players[player_id as usize];
    let my_eff = me.score;
    let eff_target = state.effective_target_points();
    let best_opp = state
        .players
        .iter()
        .filter(|p| p.id != player_id)
        .map(|p| p.score)
        .max()
        .unwrap_or(0);

    let is_hard = difficulty == AiDifficulty::Hard;
    let is_med = difficulty == AiDifficulty::Medium;

    let mut value = (my_eff as f32) * 14.0 - (best_opp as f32) * 10.5;
    if my_eff >= eff_target - 2 {
        value += 8.0;
    }

    let my_runway_steps = if is_hard {
        STEPS_PER_MOVE
    } else if is_med {
        3
    } else {
        0
    };
    if let Some(ex) = me.explorer {
        let outlook =
            evaluate_move_outlook(state, player_id, ex, STEPS_PER_MOVE, true, my_runway_steps);
        value += outlook * if is_hard { 5.4 } else { 4.2 };
        if is_hard || is_med {
            let imm_runway = measure_safe_runway(state, ex, STEPS_PER_MOVE);
            if imm_runway < 2 {
                value -= if is_hard { 8.5 } else { 4.5 };
            }
        }
    }

    let mut weighted_threat = 0.0f32;
    let mut total_weight = 0.0f32;
    for p in &state.players {
        if p.id == player_id {
            continue;
        }
        let Some(ex) = p.explorer else { continue };
        let w = opponent_threat_weight(state, p, my_eff);
        let opp_outlook = evaluate_move_outlook(
            state,
            p.id,
            ex,
            STEPS_PER_MOVE,
            true,
            if is_hard { 2 } else { 0 },
        );
        weighted_threat += opp_outlook * w;
        total_weight += w;

        if (is_hard || is_med) && (p.score as f32) + opp_outlook >= (eff_target as f32) - 0.5 {
            value -= if is_hard { 68.0 } else { 34.0 };
        }
    }

    if (is_hard || is_med) && total_weight > 0.0 {
        let scale = if is_hard { 4.4 } else { 2.1 };
        value -= (weighted_threat / total_weight) * scale;
    }

    value += (count_board_goal_matches(state, me) as f32) * 1.0;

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

    let me = &state.players[actor_id as usize];
    let my_coord = me.explorer.map(|e| e.pos.coord);
    let fresh_hex = state.ruleset.fresh_hex != FreshHexMode::Off;

    let mut leader_coord: Option<HexCoord> = None;
    let mut best_opp = i16::MIN;
    for p in &state.players {
        if p.id == actor_id {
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
                GameAction::PowerLogic { coord, .. } | GameAction::PowerKnowHow { coord } => {
                    priority += 10.0 - min_dist(coord) * 2.0;
                }
                GameAction::GreedReinventGoal { .. } => {
                    priority += 10.5;
                }
                GameAction::PowerStealth { dest, facing } => {
                    let moved_card = my_coord.is_none_or(|c| dest.coord != c);
                    if moved_card
                        && let Some(placed) = state.board.get(&dest.coord)
                        && shares_power_with_goal(state, me, placed.card_id)
                    {
                        let already_scored =
                            fresh_hex && state.turn_scored_coords.contains(&(actor_id, dest.coord));
                        priority += if already_scored { 4.5 } else { 11.0 };
                    } else if moved_card {
                        priority += 1.5;
                    }
                    let runway = measure_safe_runway(state, ExplorerState { pos: dest, facing }, 3);
                    priority += if runway == 0 {
                        -3.0
                    } else {
                        (runway as f32) * 1.4
                    };
                    priority -= min_dist(dest.coord) * 0.35;
                }
                GameAction::SetupGoal { .. }
                | GameAction::SetupExplorer { .. }
                | GameAction::ChooseTurnOrder { .. }
                | GameAction::StepMove { .. }
                | GameAction::ChooseVoidGoal { .. }
                | GameAction::SelectSwappedGoal { .. }
                | GameAction::PickGoalFromHand { .. }
                | GameAction::ChoosePower { .. }
                | GameAction::DeclinePower
                | GameAction::PowerFizzle
                | GameAction::PowerCuriosity { .. }
                | GameAction::PowerCharm { .. }
                | GameAction::CharmSwapCards { .. }
                | GameAction::PowerGusto
                | GameAction::PowerCommand { .. }
                | GameAction::PowerSanctuary { .. }
                | GameAction::PowerLuck
                | GameAction::PowerPhilosophy
                | GameAction::PowerFaith { .. }
                | GameAction::PowerWit { .. }
                | GameAction::PowerGreed
                | GameAction::PowerLust { .. }
                | GameAction::DiscardHandCard { .. } => {}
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
                STEPS_PER_MOVE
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
        | GamePhase::PickGoalFromHand { .. }
        | GamePhase::PlayCard { .. }
        | GamePhase::ChoosePower { .. }
        | GamePhase::CharmSwap { .. }
        | GamePhase::TrimHand { .. }
        | GamePhase::GameOver { .. } => evaluate_state_for_player(state, actor_id, difficulty),
    }
}

#[cfg(test)]
mod tests {
    use super::should_swap_void_goal;
    use super::{count_board_goal_matches, count_board_matches_for_card};
    use lablife_rules::engine::{apply_action_mut, create_game, get_legal_actions};
    use lablife_rules::types::{GamePhase, GoalSwapMode, RulesetSpec};

    #[test]
    fn should_swap_void_goal_keep_goal_hand_uses_known_hand_strictly() {
        let rs = RulesetSpec {
            goal_swap: GoalSwapMode::KeepGoalHand,
            ..RulesetSpec::canonical()
        };
        let mut s = create_game("kgh-heur", 2, 12, rs, None).expect("game");
        while matches!(
            s.phase,
            GamePhase::SetupGoal { .. }
                | GamePhase::SetupPlace { .. }
                | GamePhase::SetupExplorer { .. }
        ) {
            let a = get_legal_actions(&s, 4)[0];
            apply_action_mut(&mut s, a).expect("setup");
        }
        let goal = s.players[0].goal_card_id.expect("goal");
        // Build a synthetic hand state from real deck cards: find one strictly better and one <= cur.
        let cur = count_board_goal_matches(&s, &s.players[0]);
        let mut best_better = None;
        let mut not_better = None;
        for &cid in &s.draw_pile {
            let m = count_board_matches_for_card(&s, cid);
            if m > cur && best_better.is_none() {
                best_better = Some(cid);
            } else if m <= cur && not_better.is_none() && cid != goal {
                not_better = Some(cid);
            }
        }
        if let Some(better_cid) = best_better {
            s.players[0].hand = vec![better_cid];
            assert!(should_swap_void_goal(&s, 0));
        }
        if let Some(eq_or_worse_cid) = not_better {
            s.players[0].hand = vec![eq_or_worse_cid];
            assert!(!should_swap_void_goal(&s, 0));
        }
    }
}
