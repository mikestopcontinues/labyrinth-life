use super::action_ext::{
    action_kind_index, extract_action_meta, fill_extended_action_features, preview_playcard_powers,
};
use super::action_overlay::{
    EncodeScratch, LeafOverlayState, encode_hand_quality, try_encode_board_overlay_action,
    try_encode_stealth_fast_path, with_encode_scratch,
};
use super::{
    ACTION_DIM, EncodedContext, is_effective_sabotage, is_power_sanctuary,
    power_semantic_tags_for_ruleset,
};
use crate::heuristic::{
    count_board_goal_matches, evaluate_hijack_command_outlook, evaluate_move_outlook,
    evaluate_move_outlook_and_runway_with_overlay2, measure_safe_runway,
};
use lablife_core::TileType;
use lablife_rules::engine::{
    active_goal_power_mask, apply_action, is_player_sabotage_protected, shares_power_with_goal,
};
use lablife_rules::graph::BoardOverlay2;
use lablife_rules::hex::{ALL_EDGES, INFINITE_PLAYMAT_RADIUS, hex_distance, neighbor_coord};
use lablife_rules::types::{
    CharmMode, CommandMode, DefenseSlot, ExplorerState, Facing, GameAction, GamePhase, GameState,
    GoalSwapMode, HexCoord, PlayerId, Power, STEPS_PER_MOVE, SanctuaryTarget, TurnOrderChoice,
    TurnResume,
};

pub(super) fn encode_actions_with_ctx(
    state: &GameState,
    actions: &[GameAction],
    ctx: &EncodedContext,
    actions_known_legal: bool,
) -> Vec<[f32; ACTION_DIM]> {
    with_encode_scratch(|scratch| {
        encode_actions_with_ctx_inner(state, actions, ctx, actions_known_legal, scratch)
    })
}

#[inline]
fn eval_facing_flip_delta(
    state: &GameState,
    ctx: &EncodedContext,
    pid: PlayerId,
    facing: Facing,
) -> Option<(f32, f32)> {
    let idx = pid as usize;
    let ex = state.players[idx].explorer?;
    let new_ex = ExplorerState {
        pos: ex.pos,
        facing,
    };
    let (out_after, rw_after) = evaluate_move_outlook_and_runway_with_overlay2(
        state,
        pid,
        new_ex,
        STEPS_PER_MOVE,
        true,
        2,
        BoardOverlay2::None,
        Some(ctx.matches_before_u32[idx]),
        None,
    );
    Some((
        ((out_after - ctx.outlook_before[idx]) / 5.0).clamp(-1.5, 1.5),
        ((rw_after as f32 - ctx.runway_before[idx]) / 5.0).clamp(-1.0, 1.0),
    ))
}

#[allow(clippy::too_many_arguments)]
fn try_encode_non_board_fast_path(
    state: &GameState,
    action: GameAction,
    ctx: &EncodedContext,
    target: f32,
    leaf: &mut LeafOverlayState,
    a: &mut [f32; ACTION_DIM],
) -> bool {
    let rs = &state.ruleset;
    let actor_id = ctx.actor_id;

    if matches!(action, GameAction::ChooseTurnOrder { .. })
        && matches!(state.phase, GamePhase::ChooseTurnOrder)
    {
        return true;
    }
    if let GameAction::ChoosePower { power } = action
        && matches!(state.phase, GamePhase::ChoosePower { played_card_id, .. }
            if state.card(played_card_id).has_power(power))
    {
        return true;
    }
    if matches!(action, GameAction::DeclinePower)
        && matches!(state.phase, GamePhase::ChoosePower { .. })
        && leaf.can_overlay_non_board_end_turn(state)
    {
        a[45] = -1.0;
        a[67] = -0.5;
        return true;
    }
    if let GameAction::DiscardHandCard { card_id } = action
        && matches!(
            state.phase,
            GamePhase::TrimHand { max_hand, resume }
                if state.players[actor_id as usize].hand.contains(&card_id)
                    && (state.players[actor_id as usize].hand.len().saturating_sub(1) > max_hand as usize
                        || (matches!(resume, TurnResume::EndTurn | TurnResume::AfterPlayMove)
                            && leaf.can_overlay_non_board_end_turn(state)))
        )
    {
        encode_hand_quality(state, &state.players[actor_id as usize], Some(card_id), a);
        return true;
    }

    let GamePhase::ResolvePower { pending, .. } = &state.phase else {
        return false;
    };

    if matches!(action, GameAction::PowerGusto)
        && pending.power == Power::Gusto
        && state.players[actor_id as usize].explorer.is_some()
    {
        return true;
    }
    if let GameAction::PowerCommand { target_player_id } = action
        && pending.power == Power::Command
        && (target_player_id as usize) < state.players.len()
        && target_player_id != actor_id
        && state.players[target_player_id as usize].explorer.is_some()
        && !is_player_sabotage_protected(state, target_player_id)
    {
        if rs.command == CommandMode::Hijack3
            && let Some(vex) = state.players[target_player_id as usize].explorer
        {
            a[50] = (evaluate_hijack_command_outlook(state, actor_id, vex, rs.command_steps())
                / 5.0)
                .clamp(-1.5, 2.0);
        }
        return true;
    }
    if let GameAction::PowerFaith { power } = action
        && pending.power == Power::Faith
        && state.players[actor_id as usize].goal_card_id.is_some()
        && (active_goal_power_mask(state, &state.players[actor_id as usize]) & power.bit()) != 0
    {
        return true;
    }
    if let GameAction::PowerWit { power } = action
        && pending.power == Power::Wit
        && state.players[actor_id as usize]
            .explorer
            .and_then(|ex| state.board.get(&ex.pos.coord))
            .is_some_and(|pc| state.card(pc.card_id).has_power(power))
    {
        return true;
    }
    if let GameAction::PowerLust {
        hand_card_id,
        power,
    } = action
        && pending.power == Power::Lust
        && state.players[actor_id as usize]
            .hand
            .contains(&hand_card_id)
        && state.card(hand_card_id).has_power(power)
    {
        return true;
    }
    if matches!(action, GameAction::PowerSanctuary { .. })
        && is_power_sanctuary(pending.power, rs)
        && leaf.can_overlay_non_board_end_turn(state)
    {
        return true;
    }
    if let GameAction::PowerCuriosity { facing } = action
        && pending.power == Power::Curiosity
        && state.players[actor_id as usize]
            .explorer
            .is_some_and(|ex| facing != ex.facing)
        && leaf.can_overlay_non_board_end_turn(state)
    {
        if let Some((od, rd)) = eval_facing_flip_delta(state, ctx, actor_id, facing) {
            a[50] = od;
            a[51] = rd;
        }
        return true;
    }
    if let GameAction::PowerCharm {
        target_player_id,
        facing,
    } = action
        && pending.power == Power::Charm
        && rs.charm != CharmMode::PeekAndSwap
        && let Some(new_facing) = facing
        && (target_player_id as usize) < state.players.len()
        && target_player_id != actor_id
        && !is_player_sabotage_protected(state, target_player_id)
        && state.players[target_player_id as usize]
            .explorer
            .is_some_and(|ex| new_facing != ex.facing)
        && leaf.can_overlay_non_board_end_turn(state)
    {
        if let Some((od, rd)) = eval_facing_flip_delta(state, ctx, target_player_id, new_facing) {
            let w = ctx.opp_weights[target_player_id as usize];
            if Some(target_player_id) == ctx.t1_opt {
                a[54] = od;
                a[55] = rd;
            } else if Some(target_player_id) == ctx.t2_opt {
                a[58] = od;
                a[59] = rd;
            }
            a[62] = (w * od * ctx.inv_opp_w).clamp(-1.5, 1.5);
            a[63] = (w * rd * ctx.inv_opp_w).clamp(-1.0, 1.0);
        }
        return true;
    }
    if let GameAction::PowerStealth { dest, facing } = action {
        return try_encode_stealth_fast_path(state, ctx, dest, facing, target, leaf, a);
    }
    false
}

fn fill_apply_action_fallback(
    state: &GameState,
    action: GameAction,
    ctx: &EncodedContext,
    target: f32,
    a: &mut [f32; ACTION_DIM],
) {
    let Ok(next) = apply_action(state, action) else {
        return;
    };
    let actor_id = ctx.actor_id;
    let steps = STEPS_PER_MOVE;

    if let GamePhase::GameOver { winner_ids, .. } = &next.phase {
        if winner_ids.contains(&actor_id) {
            a[46] = 1.0;
        } else if winner_ids.is_empty() {
            a[48] = 1.0;
        } else {
            a[47] = 1.0;
        }
    }
    let ai = actor_id as usize;
    let me_after = &next.players[ai];
    let expected_known_goal = match action {
        GameAction::SetupGoal { card_id }
        | GameAction::SelectSwappedGoal { card_id }
        | GameAction::PickGoalFromHand { card_id }
        | GameAction::GreedReinventGoal { card_id } => Some(card_id),
        GameAction::SetupPlace { .. }
        | GameAction::SetupExplorer { .. }
        | GameAction::ChooseTurnOrder { .. }
        | GameAction::StepMove { .. }
        | GameAction::ChooseVoidGoal { .. }
        | GameAction::PlayCard { .. }
        | GameAction::ChoosePower { .. }
        | GameAction::DeclinePower
        | GameAction::PowerFizzle
        | GameAction::PowerCuriosity { .. }
        | GameAction::PowerCharm { .. }
        | GameAction::CharmSwapCards { .. }
        | GameAction::PowerGusto
        | GameAction::PowerCommand { .. }
        | GameAction::PowerStealth { .. }
        | GameAction::PowerLogic { .. }
        | GameAction::PowerBrawn { .. }
        | GameAction::PowerDeviance { .. }
        | GameAction::PowerCreativity { .. }
        | GameAction::PowerKnowHow { .. }
        | GameAction::PowerSanctuary { .. }
        | GameAction::PowerLuck
        | GameAction::PowerPhilosophy
        | GameAction::PowerFaith { .. }
        | GameAction::PowerWit { .. }
        | GameAction::PowerGreed
        | GameAction::PowerLust { .. }
        | GameAction::DiscardHandCard { .. } => state.players[ai].goal_card_id,
    };
    let my_goal_blind = me_after.goal_card_id != expected_known_goal;
    a[49] = ((me_after.score - ctx.scores_before[ai]) as f32 / target).clamp(-1.0, 1.0);
    let my_rw_after = me_after
        .explorer
        .map_or(0.0, |ex| measure_safe_runway(&next, ex, steps) as f32);
    a[51] = ((my_rw_after - ctx.runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
    if !my_goal_blind {
        let my_out_after = me_after.explorer.map_or(0.0, |ex| {
            evaluate_move_outlook(&next, actor_id, ex, steps, true, 2)
        });
        let my_m_after = count_board_goal_matches(&next, me_after) as f32;
        a[50] = ((my_out_after - ctx.outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
        a[52] = ((my_m_after - ctx.matches_before[ai]) / 5.0).clamp(-1.0, 1.0);
    }

    let (mut w_score_d, mut w_out_d, mut w_rw_d) = (0.0f32, 0.0f32, 0.0f32);
    for p_after in &next.players {
        if p_after.id == actor_id {
            continue;
        }
        let pi = p_after.id as usize;
        let opp_goal_blind = p_after.goal_card_id != state.players[pi].goal_card_id;
        let sd = ((p_after.score - ctx.scores_before[pi]) as f32 / target).clamp(-1.0, 1.0);
        let rw_after = p_after
            .explorer
            .map_or(0.0, |ex| measure_safe_runway(&next, ex, steps) as f32);
        let rd = ((rw_after - ctx.runway_before[pi]) / 5.0).clamp(-1.0, 1.0);
        let od = if opp_goal_blind {
            0.0
        } else {
            let out_after = p_after.explorer.map_or(0.0, |ex| {
                evaluate_move_outlook(&next, p_after.id, ex, steps, true, 2)
            });
            ((out_after - ctx.outlook_before[pi]) / 5.0).clamp(-1.5, 1.5)
        };
        let w = ctx.opp_weights[pi];
        w_score_d += w * sd;
        w_out_d += w * od;
        w_rw_d += w * rd;

        if Some(p_after.id) == ctx.t1_opt || Some(p_after.id) == ctx.t2_opt {
            let md = if opp_goal_blind {
                0.0
            } else {
                ((count_board_goal_matches(&next, p_after) as f32 - ctx.matches_before[pi]) / 5.0)
                    .clamp(-1.0, 1.0)
            };
            let base = if Some(p_after.id) == ctx.t1_opt {
                53
            } else {
                57
            };
            a[base] = sd;
            a[base + 1] = od;
            a[base + 2] = rd;
            a[base + 3] = md;
        }
    }
    a[61] = (w_score_d * ctx.inv_opp_w).clamp(-1.0, 1.0);
    a[62] = (w_out_d * ctx.inv_opp_w).clamp(-1.5, 1.5);
    a[63] = (w_rw_d * ctx.inv_opp_w).clamp(-1.0, 1.0);

    if let GameAction::PlayCard { card_id, .. } = action {
        let pv = preview_playcard_powers(
            &next,
            actor_id,
            card_id,
            ctx.t1_opt,
            me_after.hand.len(),
            next.board.len(),
        );
        a[64..68].copy_from_slice(&pv);
    } else if matches!(action, GameAction::PowerFizzle) {
        a[67] = -1.0;
    } else if matches!(action, GameAction::DeclinePower) {
        a[67] = -0.5;
    }
    if matches!(
        action,
        GameAction::DiscardHandCard { .. }
            | GameAction::CharmSwapCards { .. }
            | GameAction::PickGoalFromHand { .. }
    ) && !me_after.hand.is_empty()
    {
        encode_hand_quality(&next, me_after, None, a);
    }
}

fn encode_actions_with_ctx_inner(
    state: &GameState,
    actions: &[GameAction],
    ctx: &EncodedContext,
    actions_known_legal: bool,
    scratch: &mut EncodeScratch,
) -> Vec<[f32; ACTION_DIM]> {
    let n = state.players.len();
    let actor_id = ctx.actor_id;
    let me = &state.players[actor_id as usize];
    let (t1_opt, t2_opt) = (ctx.t1_opt, ctx.t2_opt);
    let target = (state.effective_target_points().max(1)) as f32;
    let rs = &state.ruleset;
    let board_denom = (state.board.len().max(1)) as f32;

    let my_coord = me.explorer.map(|e| e.pos.coord);
    let t1_coord = t1_opt.and_then(|id| state.players[id as usize].explorer.map(|e| e.pos.coord));
    let t2_coord = t2_opt.and_then(|id| state.players[id as usize].explorer.map(|e| e.pos.coord));

    let mut my_flip_gain_cache: Option<f32> = None;
    let mut get_my_flip_gain = || -> f32 {
        *my_flip_gain_cache.get_or_insert_with(|| {
            me.explorer.map_or(0.0, |ex| {
                eval_facing_flip_delta(state, ctx, actor_id, ex.facing.flip()).map_or(0.0, |x| x.0)
            })
        })
    };

    let my_adj_board_frac = my_coord.map_or(0.0, |mc| {
        ALL_EDGES
            .iter()
            .filter(|&&e| state.board.contains_key(&neighbor_coord(mc, e)))
            .count() as f32
            / 6.0
    });
    let my_goal_match_frac = ctx.matches_before[actor_id as usize] / board_denom;
    let opp_cnt = (n.saturating_sub(1)).max(1) as f32;
    let can_overlay_playcard_stack = !state.draw_pile.is_empty() || !state.discard_pile.is_empty();
    let mut leaf = LeafOverlayState::new(state);
    let mut out = Vec::with_capacity(actions.len());

    for &action in actions {
        let mut a = [0.0f32; ACTION_DIM];
        a[action_kind_index(action)] = 1.0;

        let (card_opt, power_opt, spatial_coord, rot_or_face, target_pid) =
            extract_action_meta(state, action, my_coord, t1_opt, me.goal_card_id);

        if let Some(p) = power_opt {
            a[28] = if is_power_sanctuary(p, rs) { 1.0 } else { 0.0 };
            a[29] = if is_effective_sabotage(p, rs) {
                1.0
            } else {
                0.0
            };
            a[68..80].copy_from_slice(&power_semantic_tags_for_ruleset(p, rs));
            a[96 + p.index()] = 1.0;
        } else if matches!(action, GameAction::PowerSanctuary { .. }) {
            a[28] = 1.0;
            let sp = if let GamePhase::ResolvePower { pending, .. } = &state.phase {
                pending.power
            } else {
                match rs.defense {
                    DefenseSlot::KnowHow { .. } | DefenseSlot::None { .. } => Power::KnowHow,
                    DefenseSlot::Luck { .. } => Power::Luck,
                    DefenseSlot::Philosophy { .. } => Power::Philosophy,
                }
            };
            a[96 + sp.index()] = 1.0;
        } else if let Some(cid) = card_opt {
            let c = state.card(cid);
            a[28] = (if is_power_sanctuary(c.powers[0], rs) {
                0.5
            } else {
                0.0
            }) + (if is_power_sanctuary(c.powers[1], rs) {
                0.5
            } else {
                0.0
            });
            a[29] = if is_effective_sabotage(c.powers[0], rs)
                || is_effective_sabotage(c.powers[1], rs)
            {
                1.0
            } else {
                0.0
            };
            let t0 = power_semantic_tags_for_ruleset(c.powers[0], rs);
            let t1 = power_semantic_tags_for_ruleset(c.powers[1], rs);
            for j in 0..12 {
                a[68 + j] = f32::midpoint(t0[j], t1[j]);
            }
            a[96 + c.powers[0].index()] += 0.5;
            a[96 + c.powers[1].index()] += 0.5;
        }

        if let Some(cid) = card_opt {
            let c = state.card(cid);
            a[30] = f32::from(shares_power_with_goal(state, me, cid));
            a[31] = t1_opt.map_or(0.0, |tid| {
                f32::from(shares_power_with_goal(
                    state,
                    &state.players[tid as usize],
                    cid,
                ))
            });
            a[32] = t2_opt.map_or(0.0, |tid| {
                f32::from(shares_power_with_goal(
                    state,
                    &state.players[tid as usize],
                    cid,
                ))
            });
            let matching_opps = state
                .players
                .iter()
                .filter(|p| p.id != actor_id && shares_power_with_goal(state, p, cid))
                .count() as f32;
            a[33] = matching_opps / opp_cnt;

            let (mut exits, mut forks, mut loops, mut walls) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for t in c.tiles {
                if t.has_outer_portal() {
                    exits += 1.0;
                }
                match t {
                    TileType::Fork => forks += 1.0,
                    TileType::Loop => loops += 1.0,
                    TileType::Wall => walls += 1.0,
                    TileType::East | TileType::West => {}
                }
            }
            a[34] = exits / 6.0;
            a[35] = forks / 6.0;
            a[36] = loops / 6.0;
            a[37] = walls / 6.0;
        }

        if let Some(sc) = spatial_coord {
            for (coord_opt, base) in [(my_coord, 38usize), (t1_coord, 40), (t2_coord, 42)] {
                if let Some(tc) = coord_opt {
                    let d = hex_distance(sc, tc);
                    a[base] = 1.0 / (1.0 + d as f32);
                    a[base + 1] = if d <= 1 { 1.0 } else { 0.0 };
                }
            }
            a[44] = if hex_distance(HexCoord::ORIGIN, sc) >= INFINITE_PLAYMAT_RADIUS {
                1.0
            } else {
                0.0
            };
        }
        a[45] = rot_or_face;

        let is_blind_draw = matches!(
            action,
            GameAction::ChooseVoidGoal { swap_goal: true }
                | GameAction::PowerLuck
                | GameAction::PowerPhilosophy
        );
        let fast_handled =
            try_encode_board_overlay_action(
                state,
                action,
                ctx,
                actions_known_legal,
                can_overlay_playcard_stack,
                &mut leaf,
                scratch,
                &mut a,
            ) || try_encode_non_board_fast_path(state, action, ctx, target, &mut leaf, &mut a);
        if !fast_handled && !is_blind_draw {
            fill_apply_action_fallback(state, action, ctx, target, &mut a);
        }

        match action {
            GameAction::PowerCharm { .. } => {
                if rs.charm == CharmMode::PeekAndSwap {
                    a[80] = 1.0;
                } else if rs.charm == CharmMode::FlipAndPeek {
                    a[81] = 1.0;
                }
            }
            GameAction::CharmSwapCards {
                own_card_id: None,
                target_card_id: None,
            } => {
                a[82] = 1.0;
            }
            GameAction::CharmSwapCards { .. } => {
                a[80] = 1.0;
            }
            GameAction::PowerCuriosity { .. } => {
                a[84] = get_my_flip_gain();
            }
            GameAction::ChooseTurnOrder {
                order: TurnOrderChoice::PlayFirst,
            } => {
                a[87] = 1.0;
            }
            GameAction::PowerSanctuary {
                protect_self,
                target: sanc_target,
            } => {
                if protect_self {
                    a[83] = 1.0;
                }
                match sanc_target {
                    SanctuaryTarget::None => {}
                    SanctuaryTarget::Perimeter => {
                        a[89] = 1.0;
                        a[90] = my_adj_board_frac;
                    }
                    SanctuaryTarget::Card(cid) => {
                        a[88] = f32::from(shares_power_with_goal(state, me, cid));
                        if protect_self {
                            a[84] = 1.0;
                        }
                        a[90] = t1_opt.map_or(0.0, |tid| {
                            f32::from(shares_power_with_goal(
                                state,
                                &state.players[tid as usize],
                                cid,
                            ))
                        });
                    }
                }
            }
            GameAction::ChooseVoidGoal { swap_goal } => {
                a[94] = if swap_goal { 1.0 } else { 0.0 };
                let swap_target_frac = match rs.goal_swap {
                    GoalSwapMode::Draw2Pick1 => (1.0 - my_goal_match_frac * 0.85).clamp(0.0, 1.0),
                    GoalSwapMode::Draw1PickHand | GoalSwapMode::KeepGoalHand => {
                        (1.0 - my_goal_match_frac * 0.75).clamp(0.0, 1.0)
                    }
                    GoalSwapMode::BlindTop => 1.0 - my_goal_match_frac,
                };
                a[95] = if swap_goal {
                    swap_target_frac
                } else {
                    my_goal_match_frac
                };
            }
            GameAction::SetupGoal { .. }
            | GameAction::SetupPlace { .. }
            | GameAction::SetupExplorer { .. }
            | GameAction::ChooseTurnOrder { .. }
            | GameAction::StepMove { .. }
            | GameAction::SelectSwappedGoal { .. }
            | GameAction::PickGoalFromHand { .. }
            | GameAction::PlayCard { .. }
            | GameAction::GreedReinventGoal { .. }
            | GameAction::ChoosePower { .. }
            | GameAction::DeclinePower
            | GameAction::PowerFizzle
            | GameAction::PowerGusto
            | GameAction::PowerCommand { .. }
            | GameAction::PowerStealth { .. }
            | GameAction::PowerLogic { .. }
            | GameAction::PowerBrawn { .. }
            | GameAction::PowerDeviance { .. }
            | GameAction::PowerCreativity { .. }
            | GameAction::PowerKnowHow { .. }
            | GameAction::PowerLuck
            | GameAction::PowerPhilosophy
            | GameAction::PowerFaith { .. }
            | GameAction::PowerWit { .. }
            | GameAction::PowerGreed
            | GameAction::PowerLust { .. }
            | GameAction::DiscardHandCard { .. } => {}
        }
        if let Some(tid) = target_pid {
            a[85] = if Some(tid) == t1_opt { 1.0 } else { 0.0 };
            a[86] = if Some(tid) == t2_opt { 1.0 } else { 0.0 };
        }

        fill_extended_action_features(state, action, actor_id, ctx, my_coord, &mut a);
        out.push(a);
    }

    out
}
