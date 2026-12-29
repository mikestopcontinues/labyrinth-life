use super::state_ext::fill_v12_state_block;
use super::{
    EncodedContext, MAX_PLAYERS, STATE_DIM, is_effective_sabotage, is_power_sanctuary,
    local_neighborhood_stats,
};
use lablife_rules::engine::{
    active_goal_power_mask, is_coord_perimeter_shielded, shares_power_with_goal,
};
use lablife_rules::hex::hex_distance;
use lablife_rules::types::{GamePhase, GameState, HexCoord, Power};

#[derive(Clone, Copy)]
pub(super) struct StateTailCtx {
    pub(super) eff_target: i16,
    pub(super) target: f32,
    pub(super) board_denom: f32,
    pub(super) greed_d: f32,
    pub(super) opp_score_sum: f32,
    pub(super) max_opp_outlook: f32,
}

/// Fills state blocks 4–6 (`208..384`): goal mask, active move/hijack, `v12` block,
/// active phase power vector, power histograms, and local spatial/tactical context.
pub(super) fn fill_state_tail(
    state: &GameState,
    ctx: &EncodedContext,
    tail: StateTailCtx,
    f: &mut [f32; STATE_DIM],
) {
    let n = state.players.len();
    let actor_id = ctx.actor_id;
    let rs = &state.ruleset;
    let me = &state.players[actor_id as usize];
    let deck_power_counts = state.deck_power_counts;
    let mut idx = 208usize;

    // --- 4. Own Goal Power Mask (208..224), Zeroed Opponent Goal IDs (224..288, prevents static
    //        trajectory memorization!), and Active Phase Power Vector (288..304) ---
    {
        let mask = active_goal_power_mask(state, &state.players[actor_id as usize]);
        for p in Power::ALL {
            if (mask & p.bit()) != 0 {
                f[idx + p.index()] = 1.0;
            }
        }
    }
    // 224..232: Active move/hijack visibility (0.0 on normal self moves & v9 warm-start):
    //   224      = 1.0 when active move is CommandMode::HijackScore (caster scores victim's walk!)
    //   225..231 = ego-relative one-hot of moving explorer when target_player_id != actor_id
    //   231      = 1.0 whenever an opponent's explorer is being moved (Command / Hijack fork)
    // 232..288 remain 0.0 (opponent goal match counts & outlooks live at 88..208).
    let active_mv = match &state.phase {
        GamePhase::Move(mv)
        | GamePhase::ChooseVoidGoal { mv, .. }
        | GamePhase::SelectSwappedGoal { mv, .. } => Some(*mv),
        GamePhase::SetupGoal { .. }
        | GamePhase::SetupPlace { .. }
        | GamePhase::SetupExplorer { .. }
        | GamePhase::ChooseTurnOrder
        | GamePhase::PlayCard { .. }
        | GamePhase::ChoosePower { .. }
        | GamePhase::ResolvePower { .. }
        | GamePhase::DraftMarket { .. }
        | GamePhase::TrimHand { .. }
        | GamePhase::DrawExhausted { .. }
        | GamePhase::GameOver { .. } => None,
    };
    if let Some(mv) = active_mv {
        let scorer_id = lablife_rules::engine::move_scorer_id(state, mv);
        if scorer_id != mv.target_player_id {
            f[idx + 16] = 1.0; // slot 224
        }
        if mv.target_player_id != actor_id && n > 0 {
            let rel_mover = (mv.target_player_id as usize + n - actor_id as usize) % n;
            if rel_mover < MAX_PLAYERS {
                f[idx + 17 + rel_mover] = 1.0; // slots 225..231
            }
            f[idx + 23] = 1.0; // slot 231
        }
    }
    fill_v12_state_block(state, ctx, actor_id, tail.eff_target, tail.target, f);
    idx += 16 * 5;
    // 288..304: active_phase_power_vec so V(s) sees offered/pending powers in ChoosePower/ResolvePower!
    if let GamePhase::ResolvePower { pending, .. } = &state.phase {
        f[idx + pending.power.index()] = 1.0;
    } else if matches!(state.phase, GamePhase::SelectSwappedGoal { .. }) {
        f[idx + Power::Philosophy.index()] = 1.0;
    } else if let GamePhase::ChoosePower { played_card_id, .. } = &state.phase {
        let c = state.card(*played_card_id);
        f[idx + c.powers[0].index()] += 0.5;
        f[idx + c.powers[1].index()] += 0.5;
    }
    idx += 16;
    debug_assert_eq!(idx, 304);

    // --- 5. Power Histograms (48 dims: 304..352) ---
    for &cid in &me.hand {
        let card = state.card(cid);
        f[idx + card.powers[0].index()] += 0.25;
        f[idx + card.powers[1].index()] += 0.25;
    }
    idx += 16;

    for p in Power::ALL {
        if deck_power_counts[p.index()] > 0 && !rs.is_power_disabled(p) {
            f[idx + p.index()] = 1.0;
        }
    }
    idx += 16;

    for p in Power::ALL {
        let tot = deck_power_counts[p.index()];
        if tot > 0 {
            f[idx + p.index()] =
                ((ctx.seen_counts[p.index()] as f32) / (tot as f32)).clamp(0.0, 1.0);
        }
    }
    idx += 16;
    debug_assert_eq!(idx, 352);

    // --- 6. Local Spatial & Phase Tactical Context (32 dims: 352..384) ---
    let (t1_opt, t2_opt) = (ctx.t1_opt, ctx.t2_opt);
    let my_coord = me.explorer.map(|e| e.pos.coord);
    let t1_coord = t1_opt.and_then(|id| state.players[id as usize].explorer.map(|e| e.pos.coord));
    let t2_coord = t2_opt.and_then(|id| state.players[id as usize].explorer.map(|e| e.pos.coord));

    let (my_occ, my_nmatch, my_on_match) = my_coord.map_or((0.0, 0.0, 0.0), |c| {
        local_neighborhood_stats(state, actor_id, c)
    });
    let (t1_occ, t1_nmatch, t1_on_match) = match (t1_opt, t1_coord) {
        (Some(id), Some(c)) => local_neighborhood_stats(state, id, c),
        _ => (0.0, 0.0, 0.0),
    };
    let (t2_occ, t2_nmatch, _) = match (t2_opt, t2_coord) {
        (Some(id), Some(c)) => local_neighborhood_stats(state, id, c),
        _ => (0.0, 0.0, 0.0),
    };

    let t1_score = t1_opt.map_or(0, |id| {
        lablife_rules::engine::effective_team_score(state, id)
    });
    let t2_score = t2_opt.map_or(0, |id| {
        lablife_rules::engine::effective_team_score(state, id)
    });
    let my_eff_score = lablife_rules::engine::effective_team_score(state, actor_id);

    f[idx] = my_occ;
    f[idx + 1] = my_nmatch;
    f[idx + 2] = my_coord.map_or(0.0, |c| {
        (hex_distance(HexCoord::ORIGIN, c) as f32 / 6.0).clamp(0.0, 1.5)
    });
    f[idx + 3] = match (my_coord, t1_coord) {
        (Some(a), Some(b)) => 1.0 / (1.0 + hex_distance(a, b) as f32),
        _ => 0.0,
    };
    f[idx + 4] = match (my_coord, t2_coord) {
        (Some(a), Some(b)) => 1.0 / (1.0 + hex_distance(a, b) as f32),
        _ => 0.0,
    };
    f[idx + 5] = ((t1_score - my_eff_score) as f32 / tail.target).clamp(-1.5, 1.5);
    idx += 6;

    f[idx] = t1_occ;
    f[idx + 1] = t1_nmatch;
    f[idx + 2] = t2_occ;
    f[idx + 3] = t2_nmatch;
    f[idx + 4] = if t1_score >= tail.eff_target - 2 {
        1.0
    } else {
        0.0
    };
    f[idx + 5] = if t2_score >= tail.eff_target - 2 {
        1.0
    } else {
        0.0
    };
    idx += 6;

    match &state.phase {
        GamePhase::ResolvePower { pending, .. } => {
            f[idx] = 1.0;
            f[idx + 1] = if is_effective_sabotage(pending.power, rs) {
                1.0
            } else {
                0.0
            };
            f[idx + 2] = (pending.chain_sources.len() as f32 / 4.0).clamp(0.0, 1.0);
            f[idx + 3] = if is_power_sanctuary(pending.power, rs) {
                1.0
            } else {
                0.0
            };
        }
        GamePhase::ChoosePower { played_card_id, .. } => {
            let c = state.card(*played_card_id);
            f[idx + 4] = if is_power_sanctuary(c.powers[0], rs) {
                1.0
            } else {
                0.0
            };
            f[idx + 5] = if is_power_sanctuary(c.powers[1], rs) {
                1.0
            } else {
                0.0
            };
            f[idx + 1] = if is_effective_sabotage(c.powers[0], rs)
                || is_effective_sabotage(c.powers[1], rs)
            {
                1.0
            } else {
                0.0
            };
        }
        GamePhase::SelectSwappedGoal { .. } => {
            f[idx] = 1.0;
        }
        GamePhase::SetupGoal { .. }
        | GamePhase::SetupPlace { .. }
        | GamePhase::SetupExplorer { .. }
        | GamePhase::ChooseTurnOrder
        | GamePhase::Move(_)
        | GamePhase::ChooseVoidGoal { .. }
        | GamePhase::PlayCard { .. }
        | GamePhase::DraftMarket { .. }
        | GamePhase::TrimHand { .. }
        | GamePhase::DrawExhausted { .. }
        | GamePhase::GameOver { .. } => {}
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
    let opp_cnt = if state.is_twin_explorers {
        2.0f32
    } else {
        (n.saturating_sub(1)).max(1) as f32
    };
    f[idx + 3] = ((tail.opp_score_sum / opp_cnt) / tail.target).clamp(-0.5, 1.5);
    f[idx + 4] = if tail.max_opp_outlook.is_finite() {
        (tail.max_opp_outlook / 5.0).clamp(-1.5, 2.0)
    } else {
        0.0
    };
    f[idx + 5] = my_on_match;
    f[idx + 6] = t1_on_match;
    f[idx + 7] = tail.greed_d;
    idx += 8;

    // 4 new v5 tactical context dims (380..384)
    f[idx] = my_coord.map_or(0.0, |c| {
        if is_coord_perimeter_shielded(state, c) {
            1.0
        } else {
            0.0
        }
    });
    f[idx + 1] = t1_coord.map_or(0.0, |c| {
        if is_coord_perimeter_shielded(state, c) {
            1.0
        } else {
            0.0
        }
    });
    f[idx + 2] = ctx.matches_before[actor_id as usize] / tail.board_denom;
    let mut hand_pmask = 0u16;
    for &cid in &me.hand {
        hand_pmask |= state.card(cid).power_mask();
    }
    f[idx + 3] = (hand_pmask.count_ones() as f32 / 6.0).clamp(0.0, 1.0);
    idx += 4;
    debug_assert_eq!(idx, STATE_DIM);
}
