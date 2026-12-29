use super::state_ext::fill_v12_state_block;
use super::{
    EncodedContext, MAX_PLAYERS, RULE_DIM, STATE_DIM, is_effective_sabotage, is_power_sanctuary,
    local_neighborhood_stats,
};
use lablife_rules::engine::{
    active_goal_power_mask, is_coord_perimeter_shielded, is_player_sabotage_protected,
    shares_power_with_goal,
};
use lablife_rules::graph::{StepOutcome, step_explorer};
use lablife_rules::hex::{INFINITE_PLAYMAT_RADIUS, hex_distance};
use lablife_rules::types::{
    ChaptersMode, CommandMode, ConnectivityMode, CreativityMode, DeadlockMode, DeckExhaustionMode,
    DevianceMode, FaithMode, FreshHexMode, GamePhase, GameState, GoalSwapMode, HazardMoveMode,
    HexCoord, KnowHowMode, LuckMode, MarketMode, PlayerId, PlaymatRimMode, Power, PowerChainMode,
    SanctuaryMode, SideHustleMode, StealthScoring, TurnOrderMode, TwoPlayerMode, VoidBehavior,
    VoidOnEmptyDeck,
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

    let deck_power_counts = state.deck_power_counts;
    let mut active_power_count = 0.0f32;
    for p in Power::ALL {
        if deck_power_counts[p.index()] > 0 && !rs.is_power_disabled(p) {
            active_power_count += 1.0;
        }
    }

    let mut idx = 0usize;

    // --- 1. Dedicated FiLM Rule Conditioning Block (RULE_DIM = 64 dims: 0..64) ---
    if (2..=6).contains(&n) {
        f[idx + (n - 2)] = 1.0;
    }
    idx += 5;

    // Extend target cap smoothly from 30 -> 45 (bit-identical to v9 for target <= 30!)
    f[idx] = (target / 15.0).clamp(0.0, 3.0);
    f[idx + 1] = (1.0 / target).clamp(0.0, 1.0);
    f[idx + 2] = f32::from(lablife_rules::types::STEPS_PER_MOVE) / 5.0;
    f[idx + 3] = f32::from(lablife_rules::types::STEPS_PER_MOVE) / 5.0;
    f[idx + 4] = (rs.command_steps as f32) / 5.0;
    f[idx + 5] = (state.effective_match_points() as f32) / 2.0;
    f[idx + 6] = (rs.mismatch_points as f32) / 2.0;
    f[idx + 7] = (rs.dead_end_penalty as f32) / 2.0;
    f[idx + 8] = (rs.void_points as f32) / 2.0;
    // Reclaimed dead v9 slot f[14] (allow_negative_scores was always 0): FreshHexMode!
    f[idx + 9] = match rs.fresh_hex_mode {
        FreshHexMode::Off => 0.0,
        FreshHexMode::OncePerTurn => 0.5,
        FreshHexMode::ExcludeTurnStart => 1.0,
    };
    idx += 10;

    match rs.deck_exhaustion_mode {
        DeckExhaustionMode::ReshuffleThenSuddenDeath => f[idx] = 1.0,
        DeckExhaustionMode::ReshuffleDiscard => f[idx + 1] = 1.0,
        DeckExhaustionMode::SuddenDeathOnly => f[idx + 3] = 1.0,
        DeckExhaustionMode::NoReshuffleDraw
        | DeckExhaustionMode::ArmageddonOnly
        | DeckExhaustionMode::SuddenDeathOrArmageddon => {}
    }
    // Reclaimed dead v10/v11 FiLM slots (strictly 0.0 on active v11 rulesets -> zero warm-start shift):
    // f[17] = TwinExplorers mode | f[19] = MarketMode | f[20] = SideHustleMode
    if state.is_twin_explorers {
        f[idx + 2] = match rs.two_player_mode {
            TwoPlayerMode::Standard => 0.0,
            TwoPlayerMode::TwinExplorersMin => 0.5,
            TwoPlayerMode::TwinExplorersSum => 1.0,
        };
    }
    if rs.market_mode != MarketMode::BlindDeck {
        f[idx + 4] = match rs.market_mode {
            MarketMode::BlindDeck => 0.0,
            MarketMode::Open2 => 0.5,
            MarketMode::Open3 => 1.0,
        };
    }
    if rs.side_hustle_mode != SideHustleMode::Off {
        f[idx + 5] = match rs.side_hustle_mode {
            SideHustleMode::Off => 0.0,
            SideHustleMode::LuckOnly => 0.33,
            SideHustleMode::KnowHowOnly => 0.67,
            SideHustleMode::GreedOnly => 1.0,
        };
    }
    idx += 6;

    if rs.connectivity_mode == ConnectivityMode::TouchedOnly {
        f[idx] = 1.0;
    }
    // Reclaimed dead v10/v11 FiLM slots f[22] = LuckMode::Sanctuary | f[23] = greed_reinvention
    if rs.luck_mode == LuckMode::Sanctuary {
        f[idx + 1] = 1.0;
    }
    if rs.greed_reinvention {
        f[idx + 2] = 1.0;
    }
    idx += 3;

    f[idx] = if rs.infinite_playmat { 1.0 } else { 0.0 };
    f[idx + 1] = if rs.board_radius_limit.is_some() {
        1.0
    } else {
        0.0
    };
    f[idx + 2] = if state.sudden_death { 1.0 } else { 0.0 };
    f[idx + 3] = if rs.reorient_must_flip { 1.0 } else { 0.0 };
    f[idx + 4] = if rs.command_can_win_on_other_turn {
        1.0
    } else {
        0.0
    };
    f[idx + 5] = (deck_total / 120.0).clamp(0.0, 2.0);
    f[idx + 6] = active_power_count / 16.0;
    f[idx + 7] = (rs.initial_hand_size as f32) / 5.0;
    f[idx + 8] = (rs.luck_draw_count as f32) / 5.0;
    // Reclaimed dead/rejected v9 FiLM slots (all strictly 0.0 on v9 rulesets for zero-shift warm-start!):
    // f[33]: optional_power | f[34]: CommandMode::HijackScore | f[36]: GoalSwapMode | f[37]: LuckMode::TopDeckPower
    f[idx + 9] = if rs.optional_power { 1.0 } else { 0.0 };
    idx += 10;

    f[idx] = if rs.command_mode == CommandMode::HijackScore {
        1.0
    } else {
        0.0
    };
    f[idx + 1] = if rs.power_chain_mode == PowerChainMode::NoRepeatPower {
        1.0
    } else {
        0.0
    };
    f[idx + 2] = match rs.goal_swap_mode {
        GoalSwapMode::BlindTop => 0.0,
        GoalSwapMode::Draw2Pick1 => 0.5,
        GoalSwapMode::Crossroads3 => 1.0,
    };
    f[idx + 3] = if rs.luck_mode == LuckMode::TopDeckPower {
        1.0
    } else {
        0.0
    };
    f[idx + 4] = if rs.stealth_scoring == StealthScoring::DestinationOnly
        || rs.creativity_mode == CreativityMode::BoardOrMarket
    {
        1.0
    } else {
        0.0
    };
    f[idx + 5] = if rs.stealth_allow_revisit_card {
        1.0
    } else {
        0.0
    };
    // Reclaimed dead slot f[40]: proportional ChaptersMode!
    f[idx + 6] = match rs.chapters_mode {
        ChaptersMode::Off => 0.0,
        ChaptersMode::Midlife50 => 0.33,
        ChaptersMode::LateTwist66 => 0.67,
        ChaptersMode::ThreeAct33_66 => 1.0,
    };
    f[idx + 7] = if rs.deadlock_mode == DeadlockMode::DrawTie {
        1.0
    } else {
        0.0
    };
    f[idx + 8] = if rs.faith_mode == FaithMode::TableGoalFallback {
        1.0
    } else {
        match rs.void_on_empty_deck {
            VoidOnEmptyDeck::KeepGoal => 0.0,
            VoidOnEmptyDeck::DrawDiscard => 0.5,
            VoidOnEmptyDeck::NoGoal => 1.0,
        }
    };
    f[idx + 9] = rs
        .effective_board_radius()
        .map_or(0.0, |r| (r as f32 / 6.0).clamp(0.0, 2.0));
    idx += 10;

    // v7 Gated One-Hot Rule Conditioning (20 dims: 44..64)
    // TurnOrderMode one-hot (44..47) + reclaimed f[47] = mid_stride_play!
    match rs.turn_order_mode {
        TurnOrderMode::MoveThenPlay => f[idx] = 1.0,
        TurnOrderMode::PlayThenMove => f[idx + 1] = 1.0,
        TurnOrderMode::ChoicePerTurn => f[idx + 2] = 1.0,
    }
    f[idx + 3] = if rs.mid_stride_play { 1.0 } else { 0.0 };
    // Gated SanctuaryMode one-hot (48..53): strictly 0.0 when Sanctuary is inactive!
    let sanc_active = rs.deviance_mode == DevianceMode::Sanctuary
        || rs.know_how_mode == KnowHowMode::Sanctuary
        || rs.luck_mode == LuckMode::Sanctuary;
    if sanc_active {
        match rs.sanctuary_mode {
            SanctuaryMode::PerimeterOnly => f[idx + 4] = 1.0,
            SanctuaryMode::PerimeterAndInhabitants => f[idx + 5] = 1.0,
            SanctuaryMode::SelfAndPerimeter => f[idx + 6] = 1.0,
            SanctuaryMode::SelfOrPerimeter => f[idx + 7] = 1.0,
            SanctuaryMode::SelfOnly => f[idx + 8] = 1.0,
        }
    }
    // LuckMode one-hot (53..55; DiscardAndDraw = [0, 0])
    f[idx + 9] = if rs.luck_mode == LuckMode::Draw2Keep3 {
        1.0
    } else {
        0.0
    };
    f[idx + 10] = if rs.luck_mode == LuckMode::Draw3Keep3 {
        1.0
    } else {
        0.0
    };
    idx += 11;

    // Extended Rule Conditioning (9 dims: 55..64)
    f[idx] = if rs.deviance_mode == DevianceMode::Sanctuary {
        1.0
    } else {
        0.0
    };
    f[idx + 1] = if rs.know_how_mode == KnowHowMode::Sanctuary {
        1.0
    } else {
        0.0
    };
    f[idx + 2] = if rs.know_how_mode == KnowHowMode::RemoveAndDraw {
        1.0
    } else {
        0.0
    };
    f[idx + 3] = if rs.command_mode == CommandMode::PositionalOnly {
        1.0
    } else {
        0.0
    };
    f[idx + 4] = if rs.void_behavior == VoidBehavior::OptionalSwap {
        1.0
    } else {
        0.0
    };
    f[idx + 5] = if rs.void_behavior == VoidBehavior::KeepGoal {
        1.0
    } else {
        0.0
    };
    f[idx + 6] = match rs.hazard_move_mode {
        HazardMoveMode::StopOnHazard => 0.0,
        HazardMoveMode::RicochetWallsStopVoid => 0.5,
        HazardMoveMode::Ricochet => 1.0,
    };
    // Gated PlaymatRimMode (62) + reclaimed f[63] = last_lap_finale!
    if rs.infinite_playmat {
        f[idx + 7] = match rs.playmat_rim_mode {
            PlaymatRimMode::Full18Loops => 1.0,
            PlaymatRimMode::Half9Loops => 0.5,
            PlaymatRimMode::SixLoops => 0.33,
        };
    }
    f[idx + 8] = if rs.last_lap_finale { 1.0 } else { 0.0 };
    idx += 9;
    debug_assert_eq!(idx, RULE_DIM);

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
            (mv.steps_remaining as f32) / f32::from(lablife_rules::types::STEPS_PER_MOVE),
            0.0,
            0.0,
        ),
        GamePhase::PlayCard {
            is_greed_bonus,
            greed_depth,
        } => (
            5,
            state.paused_move.map_or(0.0, |m| {
                (m.steps_remaining as f32) / f32::from(lablife_rules::types::STEPS_PER_MOVE)
            }),
            if *is_greed_bonus { 1.0 } else { 0.0 },
            (*greed_depth as f32 / 4.0).clamp(0.0, 1.0),
        ),
        GamePhase::ChoosePower {
            is_greed_bonus,
            greed_depth,
            ..
        } => (
            6,
            state.paused_move.map_or(0.0, |m| {
                (m.steps_remaining as f32) / f32::from(lablife_rules::types::STEPS_PER_MOVE)
            }),
            if *is_greed_bonus { 1.0 } else { 0.0 },
            (*greed_depth as f32 / 4.0).clamp(0.0, 1.0),
        ),
        GamePhase::ResolvePower {
            pending,
            is_greed_bonus,
        } => (
            7,
            state.paused_move.map_or(0.0, |m| {
                (m.steps_remaining as f32) / f32::from(lablife_rules::types::STEPS_PER_MOVE)
            }),
            if *is_greed_bonus { 1.0 } else { 0.0 },
            (pending.greed_depth as f32 / 4.0).clamp(0.0, 1.0),
        ),
        GamePhase::DrawExhausted { .. } | GamePhase::GameOver { .. } => (8, 0.0, 0.0, 0.0),
        GamePhase::ChooseVoidGoal { mv, .. } => (
            9,
            (mv.steps_remaining as f32) / f32::from(lablife_rules::types::STEPS_PER_MOVE),
            0.0,
            0.0,
        ),
        GamePhase::SelectSwappedGoal { mv, .. } => (
            7,
            (mv.steps_remaining as f32) / f32::from(lablife_rules::types::STEPS_PER_MOVE),
            0.0,
            0.0,
        ),
        GamePhase::DraftMarket { .. } | GamePhase::TrimHand { .. } => (10, 0.0, 0.0, 0.0),
    };
    // Preserve exact v4 phase indices 0..9 at 68..77, plus ChooseVoidGoal/TrimHand at 81
    if phase_i < 9 {
        f[idx + phase_i] = 1.0;
    }
    idx += 9;

    f[idx] = steps_rem;
    f[idx + 1] = is_greed_b;
    f[idx + 2] = if state.turn_moved { 1.0 } else { 0.0 };
    f[idx + 3] = if state.turn_used_avatar { 1.0 } else { 0.0 };
    idx += 4;

    // 7 new v5/v6 phase/status flags (81..88)
    let me = &state.players[actor_id as usize];
    let any_perim = state
        .players
        .iter()
        .any(|p| p.perimeter_shield_until_turn > state.turn);
    f[idx] = match phase_i {
        9 => 1.0,
        10 => -1.0,
        _ => 0.0,
    };
    f[idx + 1] = if state.is_overdrive_active() {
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
    f[idx + 5] = if rs.deviance_mode == DevianceMode::Sanctuary
        || rs.know_how_mode == KnowHowMode::Sanctuary
        || rs.luck_mode == LuckMode::Sanctuary
    {
        1.0
    } else {
        0.0
    };
    f[idx + 6] = (state.telemetry.reshuffles as f32 / 4.0).clamp(0.0, 1.0);
    idx += 7;
    debug_assert_eq!(idx, 88);

    // --- 3. Ego-Centric 6-Player Tactical & Shield Block (6 * 20 = 120 dims: 88..208) ---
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
                f[idx + 9] = runway / f32::from(lablife_rules::types::STEPS_PER_MOVE);
                f[idx + 10] = if void_or_dead { 1.0 } else { 0.0 };
                f[idx + 11] = if on_rim { 1.0 } else { 0.0 };
                let is_enemy = !lablife_rules::engine::is_teammate(state, pid, actor_id);
                if is_enemy && outlook > max_opp_outlook {
                    max_opp_outlook = outlook;
                }
            }
            if !lablife_rules::engine::is_teammate(state, pid, actor_id) {
                opp_score_sum += p.score as f32;
            }
            f[idx + 12] = (p.avatar_charges as f32 / 2.0).clamp(0.0, 1.5);
            f[idx + 13 + p.avatar_ability.index()] = 1.0;
            f[idx + 17] = if is_player_sabotage_protected(state, pid) {
                1.0
            } else {
                0.0
            };
            // 2 new Sanctuary Perimeter Shield features per seat!
            f[idx + 18] = if p.perimeter_shield_until_turn > state.turn {
                1.0
            } else {
                0.0
            };
            f[idx + 19] = p.explorer.map_or(0.0, |e| {
                if is_coord_perimeter_shielded(state, e.pos.coord) {
                    1.0
                } else {
                    0.0
                }
            });
        }
        idx += 20;
    }
    debug_assert_eq!(idx, 208);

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
    fill_v12_state_block(state, ctx, actor_id, eff_target, target, &mut f);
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
    f[idx + 5] = ((t1_score - my_eff_score) as f32 / target).clamp(-1.5, 1.5);
    idx += 6;

    f[idx] = t1_occ;
    f[idx + 1] = t1_nmatch;
    f[idx + 2] = t2_occ;
    f[idx + 3] = t2_nmatch;
    f[idx + 4] = if t1_score >= eff_target - 2 { 1.0 } else { 0.0 };
    f[idx + 5] = if t2_score >= eff_target - 2 { 1.0 } else { 0.0 };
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
    f[idx + 2] = ctx.matches_before[actor_id as usize] / board_denom;
    let mut hand_pmask = 0u16;
    for &cid in &me.hand {
        hand_pmask |= state.card(cid).power_mask();
    }
    f[idx + 3] = (hand_pmask.count_ones() as f32 / 6.0).clamp(0.0, 1.0);
    idx += 4;
    debug_assert_eq!(idx, STATE_DIM);

    f
}
