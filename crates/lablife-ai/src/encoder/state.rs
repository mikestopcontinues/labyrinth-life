use super::state_tail::{StateTailCtx, fill_state_tail};
use super::{EncodedContext, MAX_PLAYERS, RULE_DIM, STATE_DIM};
use lablife_rules::engine::{
    is_coord_shielded, is_player_sabotage_protected, shares_power_with_goal,
};
use lablife_rules::graph::{StepOutcome, step_explorer};
use lablife_rules::hex::{INFINITE_PLAYMAT_RADIUS, hex_distance};
use lablife_rules::types::{
    BoardTopology, ChaptersMode, CharmMode, CommandMode, DefenseSlot, FreshHexMode, GamePhase,
    GameState, GoalSwapMode, HazardMoveMode, HexCoord, LuckMode, PhilosophyMode, PlayerId, Power,
    STEPS_PER_MOVE, SanctuaryScope, SideHustleMode, StealthMode,
};

pub(super) fn encode_state_with_ctx(state: &GameState, ctx: &EncodedContext) -> [f32; STATE_DIM] {
    let mut f = [0.0f32; STATE_DIM];
    let n = state.players.len();
    let actor_id = ctx.actor_id;
    let eff_target = state.effective_target_points().max(1);
    let target = eff_target as f32;
    let rs = &state.ruleset;
    let deck_total = (state.cards.len().max(1)) as f32;
    let board_len = state.board.len() as f32;
    let board_denom = board_len.max(1.0);

    let active_power_count = Power::ALL
        .iter()
        .filter(|p| state.deck_power_counts[p.index()] > 0)
        .count() as f32;

    // --- 1. Dedicated FiLM Rule Conditioning Block (RULE_DIM = 64 dims: 0..64) ---
    if (2..=6).contains(&n) {
        f[n - 2] = 1.0;
    }
    f[5] = (target / 15.0).clamp(0.0, 3.0);
    f[6] = (1.0 / target).clamp(0.0, 1.0);
    match rs.board {
        BoardTopology::Open => f[7] = 1.0,
        BoardTopology::Playmat18 => f[8] = 1.0,
    }
    match rs.hazard_move {
        HazardMoveMode::Stop => f[9] = 1.0,
        HazardMoveMode::Ricochet => f[10] = 1.0,
    }
    match rs.fresh_hex {
        FreshHexMode::Off => f[11] = 1.0,
        FreshHexMode::OncePerTurn => f[12] = 1.0,
    }
    match rs.goal_swap {
        GoalSwapMode::BlindTop => f[13] = 1.0,
        GoalSwapMode::Draw2Pick1 => f[14] = 1.0,
        GoalSwapMode::Draw1PickHand | GoalSwapMode::KeepGoalHand => f[15] = 1.0,
    }
    match rs.defense {
        DefenseSlot::None { .. } => f[16] = 1.0,
        DefenseSlot::KnowHow { .. } => f[17] = 1.0,
        DefenseSlot::Luck { .. } => f[18] = 1.0,
        DefenseSlot::Philosophy { .. } => f[19] = 1.0,
    }
    if let Some(scope) = rs.sanctuary_scope() {
        let s_idx = match scope {
            SanctuaryScope::SelfOrPerimeter => 20,
            SanctuaryScope::SelfAndPerimeter => 21,
            SanctuaryScope::CardOnly => 22,
            SanctuaryScope::SelfOrCard => 23,
            SanctuaryScope::SelfAndCard => 24,
        };
        f[s_idx] = 1.0;
    }
    if let Some(luck) = rs.luck_mode() {
        let l_idx = match luck {
            LuckMode::Draw3Keep3 => 25,
            LuckMode::Draw2Keep3 => 26,
            LuckMode::ReplaceHand => 27,
        };
        f[l_idx] = 1.0;
    }
    if let Some(phil) = rs.philosophy_mode() {
        let p_idx = match phil {
            PhilosophyMode::DiscardBlindTop => 28,
            PhilosophyMode::DiscardDraw2Pick1 => 29,
            PhilosophyMode::DiscardDraw1Hand => 30,
            PhilosophyMode::KeepGoalHand => 31,
        };
        f[p_idx] = 1.0;
    }
    match rs.command {
        CommandMode::Canon5 => f[32] = 1.0,
        CommandMode::Canon3 => f[33] = 1.0,
        CommandMode::Hijack3 => f[34] = 1.0,
    }
    match rs.stealth {
        StealthMode::WhiteOnly => f[35] = 1.0,
        StealthMode::WhiteOrSameCard => f[36] = 1.0,
        StealthMode::SameCardOnly => f[37] = 1.0,
        StealthMode::LocalTeleport => f[38] = 1.0,
    }
    match rs.charm {
        CharmMode::FlipOnly => f[39] = 1.0,
        CharmMode::PeekAndSwap => f[40] = 1.0,
        CharmMode::FlipAndPeek => f[41] = 1.0,
    }
    match rs.chapters {
        ChaptersMode::Off => f[42] = 1.0,
        ChaptersMode::Midlife50 => f[43] = 1.0,
        ChaptersMode::LateTwist66 => f[44] = 1.0,
        ChaptersMode::ThreeAct3366 => f[45] = 1.0,
    }
    match rs.side_hustle {
        SideHustleMode::Off => f[46] = 1.0,
        SideHustleMode::LuckOnly => f[47] = 1.0,
        SideHustleMode::KnowHowOnly => f[48] = 1.0,
        SideHustleMode::GreedOnly => f[49] = 1.0,
    }
    f[50] = if rs.greed_reinvention { 1.0 } else { 0.0 };
    f[51] = f32::from(rs.command_steps()) / 5.0;
    f[52] = (deck_total / 120.0).clamp(0.0, 2.0);
    f[53] = active_power_count / 16.0;
    // Slots 54..64 reserved (0.0) for future extensions at fixed RULE_DIM = 64.
    let mut idx = RULE_DIM;

    // --- 2. Board Progress & Phase Block (24 dims: 64..88) ---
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
            f32::from(mv.steps_remaining) / f32::from(STEPS_PER_MOVE),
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
        GamePhase::GameOver { .. } => (8, 0.0, 0.0, 0.0),
        GamePhase::ChooseVoidGoal { mv, .. } => (
            9,
            f32::from(mv.steps_remaining) / f32::from(STEPS_PER_MOVE),
            0.0,
            0.0,
        ),
        GamePhase::SelectSwappedGoal { .. } => (7, 0.0, 0.0, 0.0),
        GamePhase::TrimHand { .. } => (10, 0.0, 0.0, 0.0),
        GamePhase::PickGoalFromHand { .. } => (11, 0.0, 0.0, 0.0),
        GamePhase::CharmSwap { is_greed_bonus, .. } => {
            (12, 0.0, if *is_greed_bonus { 1.0 } else { 0.0 }, 0.0)
        }
    };
    if phase_i < 9 {
        f[idx + phase_i] = 1.0;
    }
    idx += 9;

    f[idx] = steps_rem;
    f[idx + 1] = is_greed_b;
    f[idx + 2] = if state.turn_moved { 1.0 } else { 0.0 };
    f[idx + 3] = if matches!(state.phase, GamePhase::CharmSwap { .. }) {
        1.0
    } else {
        0.0
    };
    idx += 4;

    let me = &state.players[actor_id as usize];
    let any_perim = state
        .players
        .iter()
        .any(|p| p.perimeter_shield_until_turn > state.turn);
    f[idx] = match phase_i {
        9 => 1.0,
        10 => -1.0,
        11 => 0.5,
        12 => -0.5,
        _ => 0.0,
    };
    f[idx + 1] = if ctx.total_shielded_cards > 0 {
        1.0
    } else {
        0.0
    };
    f[idx + 2] = if any_perim { 1.0 } else { 0.0 };
    f[idx + 3] = if me.perimeter_shield_until_turn > state.turn {
        1.0
    } else {
        0.0
    };
    f[idx + 4] = if is_player_sabotage_protected(state, actor_id) {
        1.0
    } else {
        0.0
    };
    f[idx + 5] = if rs.sanctuary_scope().is_some() {
        1.0
    } else {
        0.0
    };
    f[idx + 6] = (state.telemetry.reshuffles as f32 / 4.0).clamp(0.0, 1.0);
    idx += 7;
    debug_assert_eq!(idx, 88);

    // --- 3. Ego-Centric 6-Player Tactical & Shield Block (6 * 20 = 120 dims: 88..208) ---
    let best_score = state.players.iter().map(|p| p.score).max().unwrap_or(0);
    let playmat_rad = state.effective_playmat_spec();
    let mut max_opp_outlook = f32::NEG_INFINITY;
    let mut opp_score_sum = 0.0f32;

    for rel in 0..MAX_PLAYERS {
        if rel < n {
            let pid = ((actor_id as usize + rel) % n) as PlayerId;
            let p = &state.players[pid as usize];
            f[idx] = 1.0;
            f[idx + 1] = ((p.score as f32) / target).clamp(-0.5, 1.5);
            f[idx + 2] = (((eff_target - p.score).max(0) as f32) / target).clamp(0.0, 1.5);
            f[idx + 3] = (((p.score - best_score) as f32) / target).clamp(-1.5, 0.5);
            f[idx + 4] = if p.score == best_score { 1.0 } else { 0.0 };
            f[idx + 5] = (p.hand.len() as f32) / 5.0;
            f[idx + 6] = if p.goal_card_id.is_some() { 1.0 } else { 0.0 };
            f[idx + 7] = ctx.matches_before[pid as usize] / board_denom;
            if let Some(ex) = p.explorer {
                let outlook = ctx.outlook_before[pid as usize];
                let runway = ctx.runway_before[pid as usize];
                let step = step_explorer(&state.board, &state.cards, ex, playmat_rad);
                let void_or_dead = matches!(step, StepOutcome::Void | StepOutcome::DeadEnd);
                let on_rim =
                    hex_distance(HexCoord::ORIGIN, ex.pos.coord) >= INFINITE_PLAYMAT_RADIUS;
                f[idx + 8] = (outlook / 5.0).clamp(-1.5, 2.0);
                f[idx + 9] = runway / f32::from(STEPS_PER_MOVE);
                f[idx + 10] = if void_or_dead { 1.0 } else { 0.0 };
                f[idx + 11] = if on_rim { 1.0 } else { 0.0 };
                if pid != actor_id && outlook > max_opp_outlook {
                    max_opp_outlook = outlook;
                }
            }
            if pid != actor_id {
                opp_score_sum += p.score as f32;
            }
            // Single-Card Sanctuary status (slots 12..15)
            if p.card_shield_until_turn > state.turn
                && let Some(scid) = p.shielded_card_id
            {
                f[idx + 12] = 1.0;
                f[idx + 13] = f32::from(shares_power_with_goal(state, me, scid));
                f[idx + 14] = f32::from(shares_power_with_goal(state, p, scid));
            }
            // Imperfect-info revealed hand summary strictly gated on `card_known_by(pos, actor_id)` (15..17)
            if !p.hand.is_empty() {
                let mut known_cnt = 0.0f32;
                let mut known_goal_matches = 0.0f32;
                for (pos, &cid) in p.hand.iter().enumerate() {
                    if p.card_known_by(pos, actor_id) {
                        known_cnt += 1.0;
                        if shares_power_with_goal(state, p, cid) {
                            known_goal_matches += 1.0;
                        }
                    }
                }
                f[idx + 15] = known_cnt / (p.hand.len() as f32);
                f[idx + 16] = (known_goal_matches / 3.0).clamp(0.0, 1.0);
            }
            f[idx + 17] = if is_player_sabotage_protected(state, pid) {
                1.0
            } else {
                0.0
            };
            f[idx + 18] = if p.perimeter_shield_until_turn > state.turn {
                1.0
            } else {
                0.0
            };
            f[idx + 19] = p.explorer.map_or(0.0, |e| {
                if is_coord_shielded(state, e.pos.coord) {
                    1.0
                } else {
                    0.0
                }
            });
        }
        idx += 20;
    }
    debug_assert_eq!(idx, 208);

    fill_state_tail(
        state,
        ctx,
        StateTailCtx {
            eff_target,
            target,
            board_denom,
            greed_d,
            opp_score_sum,
            max_opp_outlook,
        },
        &mut f,
    );

    f
}
