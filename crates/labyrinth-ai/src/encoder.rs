use crate::heuristic::{
    OutlookMemo, count_board_goal_matches, count_board_matches_for_card,
    evaluate_hijack_command_outlook, evaluate_move_outlook,
    evaluate_move_outlook_and_runway_with_overlay2,
    evaluate_move_outlook_and_runway_with_overlay2_memo, measure_safe_runway,
    opponent_threat_weight, prune_candidate_indices,
};
use labyrinth_deck::TileType;
use labyrinth_rules::engine::{
    active_goal_power_mask, apply_action, board_has_k_disjoint_open_frontier_pairs,
    get_acting_player_index, get_legal_actions, has_any_placement_for_hand,
    is_coord_perimeter_shielded, is_player_sabotage_protected, is_player_warded,
    shares_power_with_goal,
};
use labyrinth_rules::graph::{
    BoardOverlay2, BoardOverlayEntry, HexFootprint, StealthDestination, StepOutcome,
    card_outer_portal_mask, get_stealth_shortcuts, step_explorer,
};
use labyrinth_rules::hex::{
    ALL_EDGES, INFINITE_PLAYMAT_RADIUS, hex_distance, neighbor_coord, world_to_local_edge,
};
use labyrinth_rules::types::{
    AvatarAbility, BoardModifyScope, CommandMode, ConnectivityMode,
    DeadlockMode, DeckExhaustionMode, DevianceMode, ExhaustionResume, ExplorerState, Facing,
    FreshHexMode, GameAction, GamePhase, GameState, GoalSwapMode, GoalSwapSource, HazardMoveMode,
    HexCoord, KnowHowMode, LuckMode, OverdriveMode, PlayerId, PlaymatRimMode, Power,
    PowerChainMode, RulesetConfig, SanctuaryMode, StealthScoring, TurnOrderChoice, TurnOrderMode, VoidBehavior, VoidOnEmptyDeck,
};

pub const RULE_DIM: usize = 64;
pub const STATE_DIM: usize = 384;
pub const ACTION_DIM: usize = 112;
pub const V6_ACTION_DIM: usize = 96;
pub const V4_STATE_DIM: usize = 352;
pub const V4_ACTION_DIM: usize = 84;
pub const MAX_CANDIDATE_ACTIONS: usize = 64;
pub const MAX_PLAYERS: usize = 6;

/// Maps each v4 `STATE_DIM=352` column index to its corresponding v5 `STATE_DIM=384` column index
/// so warm-starting v5 from a trained v4 `LAZ3` checkpoint preserves 100% of learned weights!
pub fn v4_to_v5_state_col(v4_col: usize) -> usize {
    if v4_col < 55 {
        v4_col
    } else if v4_col < 72 {
        64 + (v4_col - 55)
    } else if v4_col < 180 {
        let rel = (v4_col - 72) / 18;
        let off = (v4_col - 72) % 18;
        88 + rel * 20 + off
    } else if v4_col < 324 {
        208 + (v4_col - 180)
    } else {
        352 + (v4_col - 324)
    }
}

/// Maps each v4 `ACTION_DIM=84` column index to its corresponding v5 `ACTION_DIM=96` column index.
pub fn v4_to_v5_action_col(v4_col: usize) -> usize {
    if v4_col < 24 {
        v4_col
    } else {
        28 + (v4_col - 24)
    }
}

#[inline]
pub fn is_power_sanctuary(p: Power, rs: &RulesetConfig) -> bool {
    (p == Power::Deviance && rs.deviance_mode == DevianceMode::Sanctuary)
        || (p == Power::KnowHow && rs.know_how_mode == KnowHowMode::Sanctuary)
        || (p == Power::Luck && rs.luck_mode == LuckMode::Sanctuary)
}

#[inline]
pub fn is_effective_sabotage(p: Power, rs: &RulesetConfig) -> bool {
    !is_power_sanctuary(p, rs) && p.is_sabotage()
}

/// 12-dim semantic effect descriptor for any Labyrinth Life power, ruleset-aware so Sanctuary,
/// Luck Keep-3, Know-How Remove+Draw, and Command Positional-Only expose their true mechanics.
#[inline]
pub fn power_semantic_tags_for_ruleset(p: Power, rs: &RulesetConfig) -> [f32; 12] {
    // [moves_self, moves_opp, reorient_self, reorient_opp, mutates_board, removes_swaps,
    //  chains_power, extra_turn, cycles_cards, targets_opp, shortcut, is_sabotage]
    match p {
        Power::Deviance => match rs.deviance_mode {
            DevianceMode::Sanctuary => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            DevianceMode::SwapCards => [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        },
        Power::KnowHow => match rs.know_how_mode {
            KnowHowMode::Sanctuary => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            KnowHowMode::RemoveAndDraw => [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.7, 0.0, 0.0, 0.8],
            KnowHowMode::RemoveOnly => [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        },
        Power::Command => match rs.command_mode {
            CommandMode::PositionalOnly => [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5],
            CommandMode::Canonical => [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0],
            CommandMode::HijackScore => [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5],
        },
        Power::Charm => [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0],
        Power::Philosophy => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
        Power::Luck => match rs.luck_mode {
            LuckMode::Sanctuary => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            LuckMode::TopDeckPower => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5, 0.0, 0.0, 0.0],
            LuckMode::DiscardAndDraw | LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 => {
                [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]
            }
        },
        Power::Brawn | Power::Logic => [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        Power::Creativity => [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
        Power::Wit | Power::Faith | Power::Lust => {
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        }
        Power::Greed => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
        Power::Gusto => [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        Power::Stealth => [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        Power::Curiosity => [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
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
        if best1.is_none_or(|(_, bw)| w > bw) {
            best2 = best1;
            best1 = Some((p.id, w));
        } else if best2.is_none_or(|(_, bw)| w > bw) {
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
    let on_match = state.board.get(&coord).map_or(0.0, |p| {
        if shares_power_with_goal(state, player, p.card_id) {
            1.0
        } else {
            0.0
        }
    });
    (occ / 6.0, matches / 6.0, on_match)
}

/// Shared precomputed per-state context so `encode_state_and_actions` computes board goal-match
/// counts, seen power histograms, threat weights, and fused `(outlook, runway, footprint)` ONCE
/// per leaf instead of scanning the board 14 times and running 24 separate depth-7 walks.
struct EncodedContext {
    actor_id: PlayerId,
    t1_opt: Option<PlayerId>,
    t2_opt: Option<PlayerId>,
    scores_before: [i16; MAX_PLAYERS],
    outlook_before: [f32; MAX_PLAYERS],
    runway_before: [f32; MAX_PLAYERS],
    matches_before_u32: [u32; MAX_PLAYERS],
    matches_before: [f32; MAX_PLAYERS],
    footprints: [HexFootprint; MAX_PLAYERS],
    opp_weights: [f32; MAX_PLAYERS],
    inv_opp_w: f32,
    seen_counts: [u16; 16],
}

impl EncodedContext {
    fn compute(state: &GameState, record_footprints: bool) -> Self {
        let actor_id = get_acting_player_index(state).unwrap_or(state.active_player_index);
        let me = &state.players[actor_id as usize];
        let (t1_opt, t2_opt) = find_top_threats(state, actor_id);
        let steps = labyrinth_rules::types::STEPS_PER_MOVE;

        // Precompute active goal power masks once, then compute BOTH per-player board goal matches
        // AND seen card power histograms in ONE single board scan!
        let mut goal_masks = [0u16; MAX_PLAYERS];
        for p in &state.players {
            goal_masks[p.id as usize] = active_goal_power_mask(state, p);
        }
        let mut matches_before_u32 = [0u32; MAX_PLAYERS];
        let mut seen_counts = [0u16; 16];
        for placed in state.board.values() {
            let c = state.card(placed.card_id);
            let cmask = c.power_mask();
            for p in &state.players {
                let i = p.id as usize;
                if (goal_masks[i] & cmask) != 0 {
                    matches_before_u32[i] += 1;
                }
            }
            seen_counts[c.powers[0].index()] += 1;
            seen_counts[c.powers[1].index()] += 1;
            for &u in placed.under_stack_slice() {
                let uc = state.card(u);
                seen_counts[uc.powers[0].index()] += 1;
                seen_counts[uc.powers[1].index()] += 1;
            }
        }
        for &cid in &state.discard_pile {
            let c = state.card(cid);
            seen_counts[c.powers[0].index()] += 1;
            seen_counts[c.powers[1].index()] += 1;
        }
        for &cid in &state.crossroads_cards {
            let c = state.card(cid);
            seen_counts[c.powers[0].index()] += 1;
            seen_counts[c.powers[1].index()] += 1;
        }
        if let GamePhase::SelectSwappedGoal {
            player_id,
            source: GoalSwapSource::Drawn(ref cands),
            ..
        } = state.phase
            && player_id == actor_id
        {
            for &cid in cands {
                let c = state.card(cid);
                seen_counts[c.powers[0].index()] += 1;
                seen_counts[c.powers[1].index()] += 1;
            }
        }
        for p in &state.players {
            if let Some(gid) = p.goal_card_id {
                let g = state.card(gid);
                seen_counts[g.powers[0].index()] += 1;
                seen_counts[g.powers[1].index()] += 1;
            }
        }

        let mut scores_before = [0i16; MAX_PLAYERS];
        let mut outlook_before = [0.0f32; MAX_PLAYERS];
        let mut runway_before = [0.0f32; MAX_PLAYERS];
        let mut matches_before = [0.0f32; MAX_PLAYERS];
        let mut footprints = [HexFootprint::new(); MAX_PLAYERS];
        let mut opp_weights = [0.0f32; MAX_PLAYERS];
        let mut opp_weight_sum = 0.0f32;

        for p in &state.players {
            let i = p.id as usize;
            scores_before[i] = p.score;
            let mb = matches_before_u32[i];
            matches_before[i] = mb as f32;
            if let Some(ex) = p.explorer {
                let fp_opt = if record_footprints {
                    Some(&mut footprints[i])
                } else {
                    None
                };
                let (out, rw) = evaluate_move_outlook_and_runway_with_overlay2(
                    state,
                    p.id,
                    ex,
                    steps,
                    true,
                    2,
                    BoardOverlay2::None,
                    Some(mb),
                    fp_opt,
                );
                outlook_before[i] = out;
                runway_before[i] = rw as f32;
            }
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

        Self {
            actor_id,
            t1_opt,
            t2_opt,
            scores_before,
            outlook_before,
            runway_before,
            matches_before_u32,
            matches_before,
            footprints,
            opp_weights,
            inv_opp_w,
            seen_counts,
        }
    }
}

/// Fused state + action encoder sharing a single `EncodedContext` (bit-for-bit identical to
/// `(encode_state(state), encode_actions(state, actions))` at ~3x lower CPU cost).
pub fn encode_state_and_actions(
    state: &GameState,
    actions: &[GameAction],
) -> ([f32; STATE_DIM], Vec<[f32; ACTION_DIM]>) {
    let ctx = EncodedContext::compute(state, true);
    let sf = encode_state_with_ctx(state, &ctx);
    let af = encode_actions_with_ctx(state, actions, &ctx, false);
    (sf, af)
}

/// Fused state + action encoder for callers that ALREADY obtained `legal_actions` from
/// `get_candidate_actions(state)` / `get_legal_actions(state)`: unlocks zero-clone board-power
/// overlay fast paths without re-running connectivity BFSs.
pub fn encode_state_and_actions_legal(
    state: &GameState,
    legal_actions: &[GameAction],
) -> ([f32; STATE_DIM], Vec<[f32; ACTION_DIM]>) {
    let ctx = EncodedContext::compute(state, true);
    let sf = encode_state_with_ctx(state, &ctx);
    let af = encode_actions_with_ctx(state, legal_actions, &ctx, true);
    (sf, af)
}

/// Action encoder for callers whose `legal_actions` came from `get_candidate_actions(state)`.
pub fn encode_actions_legal(
    state: &GameState,
    legal_actions: &[GameAction],
) -> Vec<[f32; ACTION_DIM]> {
    let ctx = EncodedContext::compute(state, true);
    encode_actions_with_ctx(state, legal_actions, &ctx, true)
}

/// Extracts a 384-dim generalist v5 state vector whose leading `RULE_DIM = 64` dims form the
/// dedicated `FiLM` rule-conditioning input for every residual block.
/// Uses ONLY public information + actor's own hand.
pub fn encode_state(state: &GameState) -> [f32; STATE_DIM] {
    let ctx = EncodedContext::compute(state, false);
    encode_state_with_ctx(state, &ctx)
}

fn encode_state_with_ctx(state: &GameState, ctx: &EncodedContext) -> [f32; STATE_DIM] {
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
    f[idx + 2] = f32::from(labyrinth_rules::types::STEPS_PER_MOVE) / 5.0;
    f[idx + 3] = f32::from(labyrinth_rules::types::STEPS_PER_MOVE) / 5.0;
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
    f[idx + 4] = if rs.stealth_scoring == StealthScoring::DestinationOnly { 1.0 } else { 0.0 };
    f[idx + 5] = if rs.stealth_allow_revisit_card { 1.0 } else { 0.0 };
    f[idx + 6] = 0.0;
    f[idx + 7] = if rs.deadlock_mode == DeadlockMode::DrawTie { 1.0 } else { 0.0 };
    f[idx + 8] = match rs.void_on_empty_deck {
        VoidOnEmptyDeck::KeepGoal => 0.0,
        VoidOnEmptyDeck::DrawDiscard => 0.5,
        VoidOnEmptyDeck::NoGoal => 1.0,
    };
    f[idx + 9] = rs
        .effective_board_radius()
        .map_or(0.0, |r| (r as f32 / 6.0).clamp(0.0, 2.0));
    idx += 10;

    // v7 Gated One-Hot Rule Conditioning (20 dims: 44..64)
    // TurnOrderMode one-hot (44..48)
    match rs.turn_order_mode {
        TurnOrderMode::MoveThenPlay => f[idx] = 1.0,
        TurnOrderMode::PlayThenMove => f[idx + 1] = 1.0,
        TurnOrderMode::ChoicePerTurn => f[idx + 2] = 1.0,
    }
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
    f[idx + 9] = if rs.luck_mode == LuckMode::Draw2Keep3 { 1.0 } else { 0.0 };
    f[idx + 10] = if rs.luck_mode == LuckMode::Draw3Keep3 { 1.0 } else { 0.0 };
    idx += 11;

    // Extended Rule Conditioning (9 dims: 55..64)
    f[idx] = if rs.deviance_mode == DevianceMode::Sanctuary { 1.0 } else { 0.0 };
    f[idx + 1] = if rs.know_how_mode == KnowHowMode::Sanctuary { 1.0 } else { 0.0 };
    f[idx + 2] = if rs.know_how_mode == KnowHowMode::RemoveAndDraw { 1.0 } else { 0.0 };
    f[idx + 3] = if rs.command_mode == CommandMode::PositionalOnly { 1.0 } else { 0.0 };
    f[idx + 4] = if rs.void_behavior == VoidBehavior::OptionalSwap { 1.0 } else { 0.0 };
    f[idx + 5] = if rs.void_behavior == VoidBehavior::KeepGoal { 1.0 } else { 0.0 };
    f[idx + 6] = match rs.hazard_move_mode {
        HazardMoveMode::StopOnHazard => 0.0,
        HazardMoveMode::RicochetWallsStopVoid => 0.5,
        HazardMoveMode::Ricochet => 1.0,
    };
    // Gated PlaymatRimMode (62..64): strictly 0.0 on Open Table!
    if rs.infinite_playmat {
        f[idx + 7] = match rs.playmat_rim_mode {
            PlaymatRimMode::Full18Loops => 1.0,
            PlaymatRimMode::Half9Loops => 0.5,
            PlaymatRimMode::SixLoops => 0.33,
        };
        f[idx + 8] = 0.0;
    }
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
            (mv.steps_remaining as f32) / f32::from(labyrinth_rules::types::STEPS_PER_MOVE),
            0.0,
            0.0,
        ),
        GamePhase::PlayCard {
            is_greed_bonus,
            greed_depth,
        } => (
            5,
            state.paused_move.map_or(0.0, |m| {
                (m.steps_remaining as f32) / f32::from(labyrinth_rules::types::STEPS_PER_MOVE)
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
                (m.steps_remaining as f32) / f32::from(labyrinth_rules::types::STEPS_PER_MOVE)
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
                (m.steps_remaining as f32) / f32::from(labyrinth_rules::types::STEPS_PER_MOVE)
            }),
            if *is_greed_bonus { 1.0 } else { 0.0 },
            (pending.greed_depth as f32 / 4.0).clamp(0.0, 1.0),
        ),
        GamePhase::DrawExhausted { .. } | GamePhase::GameOver { .. } => (8, 0.0, 0.0, 0.0),
        GamePhase::ChooseVoidGoal { mv, .. } => (
            9,
            (mv.steps_remaining as f32) / f32::from(labyrinth_rules::types::STEPS_PER_MOVE),
            0.0,
            0.0,
        ),
        GamePhase::SelectSwappedGoal { mv, .. } => (
            7,
            (mv.steps_remaining as f32) / f32::from(labyrinth_rules::types::STEPS_PER_MOVE),
            0.0,
            0.0,
        ),
        GamePhase::TrimHand { .. } => (10, 0.0, 0.0, 0.0),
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
    f[idx + 1] = if state.is_overdrive_active() { 1.0 } else { 0.0 };
    f[idx + 2] = if any_perim { 1.0 } else { 0.0 };
    f[idx + 3] = if me.perimeter_shield_until_turn > state.turn { 1.0 } else { 0.0 };
    f[idx + 4] = if is_player_sabotage_protected(state, actor_id) { 1.0 } else { 0.0 };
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
                let on_rim = hex_distance(HexCoord::ORIGIN, ex.pos.coord) >= INFINITE_PLAYMAT_RADIUS;
                f[idx + 8] = (outlook / 5.0).clamp(-1.5, 2.0);
                f[idx + 9] = runway / f32::from(labyrinth_rules::types::STEPS_PER_MOVE);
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
            f[idx + 17] = if is_player_sabotage_protected(state, pid) { 1.0 } else { 0.0 };
            // 2 new Sanctuary Perimeter Shield features per seat!
            f[idx + 18] = if p.perimeter_shield_until_turn > state.turn { 1.0 } else { 0.0 };
            f[idx + 19] = p
                .explorer
                .map_or(0.0, |e| if is_coord_perimeter_shielded(state, e.pos.coord) { 1.0 } else { 0.0 });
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
        | GamePhase::TrimHand { .. }
        | GamePhase::DrawExhausted { .. }
        | GamePhase::GameOver { .. } => None,
    };
    if let Some(mv) = active_mv {
        let scorer_id = labyrinth_rules::engine::move_scorer_id(state, mv);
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

    let (my_occ, my_nmatch, my_on_match) = my_coord
        .map_or((0.0, 0.0, 0.0), |c| local_neighborhood_stats(state, actor_id, c));
    let (t1_occ, t1_nmatch, t1_on_match) = match (t1_opt, t1_coord) {
        (Some(id), Some(c)) => local_neighborhood_stats(state, id, c),
        _ => (0.0, 0.0, 0.0),
    };
    let (t2_occ, t2_nmatch, _) = match (t2_opt, t2_coord) {
        (Some(id), Some(c)) => local_neighborhood_stats(state, id, c),
        _ => (0.0, 0.0, 0.0),
    };

    let t1_score = t1_opt.map_or(0, |id| state.players[id as usize].score);
    let t2_score = t2_opt.map_or(0, |id| state.players[id as usize].score);

    f[idx] = my_occ;
    f[idx + 1] = my_nmatch;
    f[idx + 2] = my_coord
        .map_or(0.0, |c| (hex_distance(HexCoord::ORIGIN, c) as f32 / 6.0).clamp(0.0, 1.5));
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
            f[idx + 4] = if is_power_sanctuary(c.powers[0], rs) { 1.0 } else { 0.0 };
            f[idx + 5] = if is_power_sanctuary(c.powers[1], rs) { 1.0 } else { 0.0 };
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

    // 4 new v5 tactical context dims (380..384)
    f[idx] = my_coord.map_or(0.0, |c| if is_coord_perimeter_shielded(state, c) { 1.0 } else { 0.0 });
    f[idx + 1] = t1_coord.map_or(0.0, |c| if is_coord_perimeter_shielded(state, c) { 1.0 } else { 0.0 });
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

/// Deterministic, stratified high-recall candidate action selector (up to `MAX_CANDIDATE_ACTIONS = 64`).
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
    debug_assert!(raw.len() <= 384, "raw_limit must fit in [u64; 6] bitmask");
    let actor_id = get_acting_player_index(state).unwrap_or(state.active_player_index);
    let mut det_rng = 0x9E37_79B9u32 ^ state.turn.wrapping_mul(0x85EB_CA6B);

    let mut selected = Vec::with_capacity(MAX_CANDIDATE_ACTIONS);
    // Stack bitmask over `raw` indices (6 * 64 = 384 >= raw_limit = 360) — zero heap allocation!
    let mut seen_idx = [0u64; 6];
    let mark_idx = |seen: &mut [u64; 6], idx: usize| -> bool {
        let word = idx >> 6;
        let bit = 1u64 << (idx & 63);
        if (seen[word] & bit) != 0 {
            false
        } else {
            seen[word] |= bit;
            true
        }
    };
    let is_seen = |seen: &[u64; 6], idx: usize| -> bool { (seen[idx >> 6] & (1u64 << (idx & 63))) != 0 };

    for (idx, &a) in raw.iter().enumerate() {
        if matches!(
            a,
            GameAction::UseAvatarAbility
                | GameAction::ChooseTurnOrder { .. }
                | GameAction::GreedReinventGoal { .. }
                | GameAction::RatRaceRedirect { .. }
                | GameAction::PauseMoveToPlay
        ) && mark_idx(&mut seen_idx, idx)
        {
            selected.push(a);
        }
    }

    if matches!(
        state.phase,
        GamePhase::PlayCard { .. } | GamePhase::SetupPlace { .. }
    ) {
        // `get_legal_actions` emits all placements for each hand card contiguously.
        // Track contiguous ranges on the stack (up to 8 hand cards); fall back only if non-contiguous.
        let mut ranges = [(0u16, 0usize, 0usize); 8];
        let mut n_ranges = 0usize;
        let mut contiguous = true;
        for (idx, &a) in raw.iter().enumerate() {
            if let GameAction::PlayCard { card_id, .. } | GameAction::SetupPlace { card_id, .. } = a
            {
                if n_ranges > 0 && ranges[n_ranges - 1].0 == card_id && ranges[n_ranges - 1].2 == idx
                {
                    ranges[n_ranges - 1].2 = idx + 1;
                } else if n_ranges < 8 && !ranges[..n_ranges].iter().any(|r| r.0 == card_id) {
                    ranges[n_ranges] = (card_id, idx, idx + 1);
                    n_ranges += 1;
                } else {
                    contiguous = false;
                    break;
                }
            }
        }

        if contiguous {
            let n_cards = n_ranges.max(1);
            let budget = MAX_CANDIDATE_ACTIONS.saturating_sub(selected.len());
            let per_card = (budget / n_cards).max(1);
            let mut extra_budget = budget.saturating_sub(per_card * n_cards);
            for &(_, start, end) in &ranges[..n_ranges] {
                let len = end - start;
                let take = per_card + if extra_budget > 0 { extra_budget -= 1; 1 } else { 0 };
                let near_take = ((take * 3) / 4).max(1).min(len);
                for (offset, &act) in raw[start..(start + near_take)].iter().enumerate() {
                    let idx = start + offset;
                    if selected.len() < MAX_CANDIDATE_ACTIONS && mark_idx(&mut seen_idx, idx) {
                        selected.push(act);
                    }
                }
                let rem_take = take.saturating_sub(near_take);
                if rem_take > 0 && len > near_take {
                    let tail_start = start + near_take;
                    let tail_len = len - near_take;
                    let step = (tail_len as f32) / (rem_take as f32);
                    for k in 0..rem_take.min(tail_len) {
                        let idx = tail_start + ((k as f32) * step).floor() as usize;
                        if selected.len() < MAX_CANDIDATE_ACTIONS && mark_idx(&mut seen_idx, idx) {
                            selected.push(raw[idx]);
                        }
                    }
                }
            }
        } else {
            let mut by_card: Vec<(labyrinth_deck::CardId, Vec<usize>)> = Vec::with_capacity(6);
            for (idx, &a) in raw.iter().enumerate() {
                if let GameAction::PlayCard { card_id, .. }
                | GameAction::SetupPlace { card_id, .. } = a
                {
                    if let Some((_, list)) = by_card.iter_mut().find(|(cid, _)| *cid == card_id) {
                        list.push(idx);
                    } else {
                        by_card.push((card_id, vec![idx]));
                    }
                }
            }
            let n_cards = by_card.len().max(1);
            let budget = MAX_CANDIDATE_ACTIONS.saturating_sub(selected.len());
            let per_card = (budget / n_cards).max(1);
            let mut extra_budget = budget.saturating_sub(per_card * n_cards);
            for (_, list) in by_card {
                let take = per_card + if extra_budget > 0 { extra_budget -= 1; 1 } else { 0 };
                let near_take = ((take * 3) / 4).max(1).min(list.len());
                for &idx in &list[..near_take] {
                    if selected.len() < MAX_CANDIDATE_ACTIONS && mark_idx(&mut seen_idx, idx) {
                        selected.push(raw[idx]);
                    }
                }
                let rem_take = take.saturating_sub(near_take);
                if rem_take > 0 && list.len() > near_take {
                    let tail = &list[near_take..];
                    let step = (tail.len() as f32) / (rem_take as f32);
                    for k in 0..rem_take.min(tail.len()) {
                        let idx = tail[((k as f32) * step).floor() as usize];
                        if selected.len() < MAX_CANDIDATE_ACTIONS && mark_idx(&mut seen_idx, idx) {
                            selected.push(raw[idx]);
                        }
                    }
                }
            }
        }
    } else {
        let tactical_cap = 48usize.min(MAX_CANDIDATE_ACTIONS.saturating_sub(selected.len()));
        let tactical_indices =
            prune_candidate_indices(state, &raw, tactical_cap, &mut det_rng, actor_id);
        for idx in tactical_indices {
            if selected.len() >= MAX_CANDIDATE_ACTIONS {
                break;
            }
            if mark_idx(&mut seen_idx, idx) {
                selected.push(raw[idx]);
            }
        }
    }

    // Stack bitmask for CardId < 256 (standard deck is 1..=120)
    let mut seen_cards = [0u64; 4];
    let mut extra_seen_cards: Vec<labyrinth_deck::CardId> = Vec::new();
    let mut mark_card = |cid: labyrinth_deck::CardId| -> bool {
        let c = cid as usize;
        if c < 256 {
            let w = c >> 6;
            let b = 1u64 << (c & 63);
            if (seen_cards[w] & b) != 0 {
                false
            } else {
                seen_cards[w] |= b;
                true
            }
        } else if extra_seen_cards.contains(&cid) {
            false
        } else {
            extra_seen_cards.push(cid);
            true
        }
    };
    for &a in &selected {
        if let GameAction::PlayCard { card_id, .. }
        | GameAction::SetupPlace { card_id, .. }
        | GameAction::PowerCreativity {
            hand_card_id: card_id,
            ..
        } = a
        {
            mark_card(card_id);
        }
    }
    for (idx, &a) in raw.iter().enumerate() {
        if selected.len() >= MAX_CANDIDATE_ACTIONS {
            break;
        }
        if let GameAction::PlayCard { card_id, .. }
        | GameAction::SetupPlace { card_id, .. }
        | GameAction::PowerCreativity {
            hand_card_id: card_id,
            ..
        } = a
            && mark_card(card_id) && mark_idx(&mut seen_idx, idx) {
                selected.push(a);
            }
    }

    if selected.len() < MAX_CANDIDATE_ACTIONS {
        let mut rem_indices = [0u16; 384];
        let mut rem_len = 0usize;
        for idx in 0..raw.len() {
            if !is_seen(&seen_idx, idx) {
                rem_indices[rem_len] = idx as u16;
                rem_len += 1;
            }
        }
        let need = MAX_CANDIDATE_ACTIONS - selected.len();
        if rem_len > 0 {
            let step = (rem_len as f32) / (need as f32);
            for k in 0..need.min(rem_len) {
                let pick = ((k as f32) * step).floor() as usize;
                let idx = rem_indices[pick.min(rem_len - 1)] as usize;
                if mark_idx(&mut seen_idx, idx) {
                    selected.push(raw[idx]);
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
        GameAction::StepMove { .. } | GameAction::RatRaceRedirect { .. } => 3,
        GameAction::PlayCard { .. } => 4,
        GameAction::ChoosePower { .. } => 5,
        GameAction::PowerFizzle | GameAction::DeclinePower | GameAction::ChooseExhaustion { .. } => 6,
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
        GameAction::PowerPhilosophy { .. }
        | GameAction::SelectSwappedGoal { .. }
        | GameAction::GreedReinventGoal { .. } => 18,
        GameAction::PowerFaith { .. } => 19,
        GameAction::PowerWit { .. } => 20,
        GameAction::PowerGreed | GameAction::PowerLust { .. } => 21,
        GameAction::ChooseTurnOrder { .. } | GameAction::PauseMoveToPlay => 22,
        GameAction::UseAvatarAbility => 23,
        GameAction::PowerSanctuary { protect_perimeter: false } => 24,
        GameAction::PowerSanctuary { protect_perimeter: true } => 25,
        GameAction::DiscardHandCard { .. } => 26,
        GameAction::ChooseVoidGoal { .. } => 27,
    }
}

#[inline]
fn preview_playcard_powers(
    state: &GameState,
    actor_id: PlayerId,
    card_id: labyrinth_deck::CardId,
    t1_opt: Option<PlayerId>,
    hand_len_after: usize,
    board_len_after: usize,
) -> [f32; 4] {
    let card = state.card(card_id);
    let me = &state.players[actor_id as usize];
    let rs = &state.ruleset;
    let mut live_cnt = 0.0f32;
    let mut move_or_reorient = 0.0f32;
    let mut sabotage_live = 0.0f32;
    let mut greed_or_fizzle = 0.0f32;

    for p in card.powers {
        if rs.is_power_disabled(p) {
            continue;
        }
        let is_sanctuary = is_power_sanctuary(p, rs);
        let live = if is_sanctuary {
            true
        } else {
            match p {
                Power::Charm | Power::Command => state.players.iter().any(|o| {
                    o.id != actor_id
                        && o.explorer.is_some()
                        && !is_player_sabotage_protected(state, o.id)
                }),
                Power::Gusto | Power::Curiosity | Power::Stealth | Power::Wit => {
                    me.explorer.is_some()
                }
                Power::Philosophy | Power::Creativity | Power::Lust => hand_len_after > 0,
                Power::Faith => me.goal_card_id.is_some(),
                Power::Logic | Power::Brawn | Power::KnowHow => {
                    board_len_after > state.players.len()
                }
                Power::Deviance => board_len_after > state.players.len() + 1,
                Power::Greed => {
                    !state.draw_pile.is_empty()
                        || (!state.sudden_death && !state.discard_pile.is_empty())
                }
                Power::Luck => match rs.luck_mode {
                    LuckMode::Sanctuary => true,
                    LuckMode::DiscardAndDraw => {
                        hand_len_after > 0
                            || !state.draw_pile.is_empty()
                            || (!state.sudden_death && !state.discard_pile.is_empty())
                    }
                    LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 | LuckMode::TopDeckPower => {
                        !state.draw_pile.is_empty()
                            || (!state.sudden_death && !state.discard_pile.is_empty())
                    }
                },
            }
        };
        if !live {
            continue;
        }
        live_cnt += 1.0;
        if matches!(p, Power::Gusto | Power::Stealth | Power::Curiosity) {
            move_or_reorient = 1.0;
        }
        if !is_sanctuary && p.is_sabotage() {
            let targets_threat = if matches!(p, Power::Charm | Power::Command) {
                t1_opt.is_some_and(|tid| !is_player_sabotage_protected(state, tid))
            } else {
                true
            };
            if targets_threat {
                sabotage_live = 1.0;
            }
        }
        if p == Power::Greed {
            greed_or_fizzle = 1.0;
        }
    }
    if live_cnt == 0.0 {
        greed_or_fizzle = -1.0;
    }
    [live_cnt / 2.0, move_or_reorient, sabotage_live, greed_or_fizzle]
}

/// Extracts a 112-dim v7/v8/v9 feature vector for every candidate action, including multi-opponent
/// 1-step tactical deltas, `PlayCard` best-power preview, ruleset-aware semantic power tags,
/// and dedicated Sanctuary / Luck-Keep / `ChooseVoidGoal` quality signals.
pub fn encode_actions(state: &GameState, actions: &[GameAction]) -> Vec<[f32; ACTION_DIM]> {
    let ctx = EncodedContext::compute(state, true);
    encode_actions_with_ctx(state, actions, &ctx, false)
}

struct EncodeScratch {
    outlook_memo: OutlookMemo,
    play_geo_epoch: u32,
    play_geo_cache: [(u32, u64, f32, u8); 64],
}

impl EncodeScratch {
    const fn new() -> Self {
        Self {
            outlook_memo: OutlookMemo::new(),
            play_geo_epoch: 1,
            play_geo_cache: [(0, 0, 0.0, 0); 64],
        }
    }
}

thread_local! {
    static ENCODE_SCRATCH: std::cell::RefCell<EncodeScratch> =
        const { std::cell::RefCell::new(EncodeScratch::new()) };
}

fn encode_actions_with_ctx(
    state: &GameState,
    actions: &[GameAction],
    ctx: &EncodedContext,
    actions_known_legal: bool,
) -> Vec<[f32; ACTION_DIM]> {
    ENCODE_SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        encode_actions_with_ctx_inner(state, actions, ctx, actions_known_legal, &mut scratch)
    })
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
    let steps = labyrinth_rules::STEPS_PER_MOVE;
    let rs = &state.ruleset;
    let board_denom = (state.board.len().max(1)) as f32;

    let my_coord = me.explorer.map(|e| e.pos.coord);
    let t1_coord = t1_opt.and_then(|id| state.players[id as usize].explorer.map(|e| e.pos.coord));
    let t2_coord = t2_opt.and_then(|id| state.players[id as usize].explorer.map(|e| e.pos.coord));

    let scores_before = &ctx.scores_before;
    let outlook_before = &ctx.outlook_before;
    let runway_before = &ctx.runway_before;
    let matches_before_u32 = &ctx.matches_before_u32;
    let matches_before = &ctx.matches_before;
    let footprints = &ctx.footprints;
    let opp_weights = &ctx.opp_weights;
    let inv_opp_w = ctx.inv_opp_w;

    // Lazy my_flip_gain: only computed when an action actually needs it (<2% of leaves)!
    let mut my_flip_gain_cache: Option<f32> = None;
    let mut get_my_flip_gain = || -> f32 {
        *my_flip_gain_cache.get_or_insert_with(|| {
            me.explorer.map_or(0.0, |ex| {
                let flipped = labyrinth_rules::types::ExplorerState {
                    pos: ex.pos,
                    facing: ex.facing.flip(),
                };
                let (flip_out, _) = evaluate_move_outlook_and_runway_with_overlay2(
                    state,
                    actor_id,
                    flipped,
                    steps,
                    true,
                    2,
                    BoardOverlay2::None,
                    Some(matches_before_u32[actor_id as usize]),
                    None,
                );
                ((flip_out - outlook_before[actor_id as usize]) / 5.0).clamp(-1.5, 1.5)
            })
        })
    };

    // Precompute how many occupied adjacent hexes Perimeter Sanctuary would protect
    let my_adj_board_frac = my_coord.map_or(0.0, |mc| {
        let mut cnt = 0.0f32;
        for e in ALL_EDGES {
            if state.board.contains_key(&neighbor_coord(mc, e)) {
                cnt += 1.0;
            }
        }
        cnt / 6.0
    });
    let my_goal_match_frac = matches_before[actor_id as usize] / board_denom;

    let opp_cnt = (n.saturating_sub(1)).max(1) as f32;
    let mut out = Vec::with_capacity(actions.len());

    // Hoist per-leaf invariants OUT of the per-action loop (computed once per leaf instead of K times!)
    let any_ward_expiring = state
        .players
        .iter()
        .any(|p| p.ward_until_turn == state.turn + 1);
    let can_overlay_playcard_stack = !state.sudden_death
        && (!state.draw_pile.is_empty() || !state.discard_pile.is_empty());
    let turn_end_deadlock_impossible = rs.deadlock_mode != DeadlockMode::DrawTie
        || (rs.turn_order_mode == TurnOrderMode::MoveThenPlay && !rs.mid_stride_play)
        || !state.turn_moved;
    // Lazy O(1) board-power deadlock proof: 3 pairwise-disjoint `(board_card, empty_hex)` open-portal
    // frontier pairs guarantee that ANY board mutation touching <= 2 coords still leaves >= 1 legal
    // placement for the next player — unlocking zero-clone overlays on 100% of ChoicePerTurn & PlayMovePower!
    let mut board_power_safe_cache: Option<bool> = None;
    let mut non_board_end_turn_safe_cache: Option<bool> = None;
    // Dedicated O(1) empty-frontier deadlock proof for `PowerStealth` (which moves an explorer and
    // mutates `InhabitedCoords`, so 1 open empty-hex frontier pair proves empty-hex placement!).
    let mut stealth_empty_frontier_safe_cache: Option<bool> = None;
    // Stack-allocated inhabited coordinates for cheap O(1) defense-in-depth target validation
    let mut inh_coords = [HexCoord::ORIGIN; 6];
    let mut inh_len = 0usize;
    for p in &state.players {
        if let Some(ex) = p.explorer
            && inh_len < 6
            && !inh_coords[..inh_len].contains(&ex.pos.coord)
        {
            inh_coords[inh_len] = ex.pos.coord;
            inh_len += 1;
        }
    }
    let is_inhabited = |c: HexCoord| inh_coords[..inh_len].contains(&c);
    // Lazy 1-time Stealth BFS cache (avoids running 64 identical white-space BFSs per Stealth leaf!)
    let mut stealth_shortcuts_cache: Option<Vec<StealthDestination>> = None;
    let mut play_geo_initialized = false;
    let EncodeScratch {
        outlook_memo,
        play_geo_epoch,
        play_geo_cache,
    } = scratch;
    let luck_may_flip_overdrive = rs.overdrive_mode == OverdriveMode::BonusMatchPoint
        && state.telemetry.reshuffles == 0
        && !matches!(rs.luck_mode, LuckMode::DiscardAndDraw | LuckMode::Sanctuary)
        && state.draw_pile.len() < 3
        && !state.discard_pile.is_empty()
        && !state.sudden_death;

    for &action in actions {
        let mut a = [0.0f32; ACTION_DIM];
        // 1. Action kind one-hot (28 dims: 0..28)
        a[action_kind_index(action)] = 1.0;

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
            GameAction::PowerPhilosophy { new_goal_card_id }
            | GameAction::SelectSwappedGoal {
                card_id: new_goal_card_id,
            }
            | GameAction::GreedReinventGoal {
                card_id: new_goal_card_id,
            } => (Some(new_goal_card_id), Some(Power::Philosophy), None, 0.0, None),
            GameAction::RatRaceRedirect { world_edge } => {
                (None, None, my_coord, (f32::from(world_edge)) / 5.0, None)
            }
            GameAction::PauseMoveToPlay => (None, None, my_coord, 1.0, None),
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
            GameAction::PowerLuck => (None, Some(Power::Luck), None, 0.0, None),
            GameAction::ChooseVoidGoal { swap_goal } => (
                me.goal_card_id,
                None,
                my_coord,
                if swap_goal { 1.0 } else { 0.0 },
                None,
            ),
            GameAction::DiscardHandCard { card_id } => (Some(card_id), None, None, -1.0, None),
            GameAction::DeclinePower => (None, None, None, -1.0, None),
            GameAction::ChooseTurnOrder { .. }
            | GameAction::UseAvatarAbility
            | GameAction::StepMove { .. }
            | GameAction::PowerFizzle
            | GameAction::ChooseExhaustion { .. } => (None, None, None, 0.0, None),
        };

        // 2. Card & Power features (10 dims: 28..38) + Semantic tags (12 dims: 68..80) + 16-Power ID (96..112)
        if let Some(p) = power_opt {
            a[28] = if is_power_sanctuary(p, rs) { 1.0 } else { 0.0 };
            a[29] = if is_effective_sabotage(p, rs) { 1.0 } else { 0.0 };
            let tags = power_semantic_tags_for_ruleset(p, rs);
            a[68..80].copy_from_slice(&tags);
            a[96 + p.index()] = 1.0;
        } else if let Some(cid) = card_opt {
            let c = state.card(cid);
            a[28] = (if is_power_sanctuary(c.powers[0], rs) { 0.5 } else { 0.0 })
                + (if is_power_sanctuary(c.powers[1], rs) { 0.5 } else { 0.0 });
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
        } else if matches!(action, GameAction::PowerSanctuary { .. }) {
            a[28] = 1.0;
            let sp = if let GamePhase::ResolvePower { pending, .. } = &state.phase {
                pending.power
            } else if rs.know_how_mode == KnowHowMode::Sanctuary {
                Power::KnowHow
            } else if rs.luck_mode == LuckMode::Sanctuary {
                Power::Luck
            } else {
                Power::Deviance
            };
            a[96 + sp.index()] = 1.0;
        }

        if let Some(cid) = card_opt {
            let c = state.card(cid);
            a[30] = if shares_power_with_goal(state, me, cid) { 1.0 } else { 0.0 };
            a[31] = t1_opt.map_or(0.0, |tid| {
                if shares_power_with_goal(state, &state.players[tid as usize], cid) {
                    1.0
                } else {
                    0.0
                }
            });
            a[32] = t2_opt.map_or(0.0, |tid| {
                if shares_power_with_goal(state, &state.players[tid as usize], cid) {
                    1.0
                } else {
                    0.0
                }
            });
            let mut matching_opps = 0.0f32;
            for p in &state.players {
                if p.id != actor_id && shares_power_with_goal(state, p, cid) {
                    matching_opps += 1.0;
                }
            }
            a[33] = matching_opps / opp_cnt;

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
                    TileType::East | TileType::West => {}
                }
            }
            a[34] = exits / 6.0;
            a[35] = forks / 6.0;
            a[36] = loops / 6.0;
            a[37] = walls / 6.0;
        }

        // 3. Spatial geometry (8 dims: 38..46)
        if let Some(sc) = spatial_coord {
            if let Some(mc) = my_coord {
                let d = hex_distance(sc, mc);
                a[38] = 1.0 / (1.0 + d as f32);
                a[39] = if d <= 1 { 1.0 } else { 0.0 };
            }
            if let Some(tc) = t1_coord {
                let d = hex_distance(sc, tc);
                a[40] = 1.0 / (1.0 + d as f32);
                a[41] = if d <= 1 { 1.0 } else { 0.0 };
            }
            if let Some(tc) = t2_coord {
                let d = hex_distance(sc, tc);
                a[42] = 1.0 / (1.0 + d as f32);
                a[43] = if d <= 1 { 1.0 } else { 0.0 };
            }
            a[44] = if hex_distance(HexCoord::ORIGIN, sc) >= INFINITE_PLAYMAT_RADIUS {
                1.0
            } else {
                0.0
            };
        }
        a[45] = rot_or_face;

        // 4. Multi-opponent exact 1-step post-action deltas (22 dims: 46..68)
        // P0.1: NEVER peek at hidden draw_pile on blind-draw actions (ChooseVoidGoal swap_goal=true, PowerLuck)!
        let is_blind_draw = matches!(
            action,
            GameAction::ChooseVoidGoal { swap_goal: true } | GameAction::PowerLuck
        );

        let wave_a_turn_end_hooks = state.paused_move.is_some()
            || state.final_round_triggered
            || rs.last_lap_finale
            || rs.milestone_goal_step > 0
            || rs.side_hustle_mode != labyrinth_rules::types::SideHustleMode::Off;
        let mut can_overlay_board_power = || -> bool {
            if let Some(cached) = board_power_safe_cache {
                return cached;
            }
            let ok = if wave_a_turn_end_hooks
                || state.sudden_death
                || state.draw_pile.len() < 2
                || any_ward_expiring
            {
                false
            } else if turn_end_deadlock_impossible {
                true
            } else if rs.placement_scope == BoardModifyScope::AnyBoard {
                let next_idx = (state.active_player_index as usize + 1) % state.players.len();
                let next_hand = &state.players[next_idx].hand;
                next_hand.is_empty()
                    || (next_hand
                        .iter()
                        .any(|&cid| card_outer_portal_mask(&state.cards, cid) != 0)
                        && board_has_k_disjoint_open_frontier_pairs(state, 3))
            } else {
                false
            };
            board_power_safe_cache = Some(ok);
            ok
        };
        let mut can_overlay_non_board_end_turn = || -> bool {
            if let Some(cached) = non_board_end_turn_safe_cache {
                return cached;
            }
            let ok = if wave_a_turn_end_hooks
                || state.sudden_death
                || state.draw_pile.len() < 2
                || any_ward_expiring
            {
                false
            } else if turn_end_deadlock_impossible {
                true
            } else {
                let next_idx = (state.active_player_index as usize + 1) % state.players.len();
                let next_hand = &state.players[next_idx].hand;
                next_hand.is_empty() || has_any_placement_for_hand(state, next_hand)
            };
            non_board_end_turn_safe_cache = Some(ok);
            ok
        };

        let mut can_overlay_stealth_end_turn = |dest_coord: HexCoord, src_coord: HexCoord| -> bool {
            if wave_a_turn_end_hooks
                || state.sudden_death
                || state.draw_pile.len() < 2
                || any_ward_expiring
            {
                return false;
            }
            if turn_end_deadlock_impossible {
                return true;
            }
            if dest_coord == src_coord {
                let next_idx = (state.active_player_index as usize + 1) % state.players.len();
                let next_hand = &state.players[next_idx].hand;
                return next_hand.is_empty() || has_any_placement_for_hand(state, next_hand);
            }
            if let Some(cached) = stealth_empty_frontier_safe_cache {
                return cached;
            }
            let ok = if rs.placement_scope == BoardModifyScope::AnyBoard {
                let next_idx = (state.active_player_index as usize + 1) % state.players.len();
                let next_hand = &state.players[next_idx].hand;
                next_hand.is_empty()
                    || (next_hand
                        .iter()
                        .any(|&cid| card_outer_portal_mask(&state.cards, cid) != 0)
                        && board_has_k_disjoint_open_frontier_pairs(state, 1))
            } else {
                false
            };
            stealth_empty_frontier_safe_cache = Some(ok);
            ok
        };

        let fast_handled = match action {
            GameAction::PlayCard {
                card_id,
                coord,
                rotation,
            } if actions_known_legal
                && rotation < 6
                && matches!(state.phase, GamePhase::PlayCard { .. })
                && (!state.board.contains_key(&coord) || can_overlay_playcard_stack) => {
                let old_card_id = state.board.get(&coord).map(|p| p.card_id);
                let overlay = BoardOverlay2::single_placed(coord, card_id, rotation);
                // Pack rotated world tile geometry into 18 bits for bijective symmetric-placement caching
                let world_tiles_18 = {
                    let tiles = &state.card(card_id).tiles;
                    let mut m = 0u64;
                    for e in ALL_EDGES {
                        m |= (tiles[world_to_local_edge(e, rotation) as usize] as u64) << (e * 3);
                    }
                    m
                };
                if !play_geo_initialized {
                    *play_geo_epoch = play_geo_epoch.wrapping_add(1);
                    if *play_geo_epoch == 0 {
                        for slot in play_geo_cache.iter_mut() {
                            slot.0 = 0;
                        }
                        *play_geo_epoch = 1;
                    }
                    play_geo_initialized = true;
                }
                let geo_ep = *play_geo_epoch;
                let coord_slot_opt = labyrinth_rules::types::board_grid_slot(coord);
                let mut eval_playcard_player =
                    |pid: PlayerId, ex: ExplorerState, matches_new: bool, matches_after: u32| -> (f32, u8) {
                        if let Some(cslot) = coord_slot_opt {
                            let gkey = (1u64 << 63)
                                | (u64::from(pid))
                                | ((cslot as u64) << 3)
                                | (world_tiles_18 << 13)
                                | (u64::from(matches_new) << 31)
                                | (u64::from(matches_after.min(7)) << 32);
                            let idx =
                                ((gkey.wrapping_mul(0x9e37_79b9_7f4a_7c15)) >> 58) as usize;
                            let entry = play_geo_cache[idx];
                            if entry.0 == geo_ep && entry.1 == gkey {
                                return (entry.2, entry.3);
                            }
                            let res = evaluate_move_outlook_and_runway_with_overlay2_memo(
                                state,
                                pid,
                                ex,
                                steps,
                                true,
                                2,
                                overlay,
                                Some(matches_after),
                                outlook_memo,
                            );
                            play_geo_cache[idx] = (geo_ep, gkey, res.0, res.1);
                            res
                        } else {
                            evaluate_move_outlook_and_runway_with_overlay2_memo(
                                state,
                                pid,
                                ex,
                                steps,
                                true,
                                2,
                                overlay,
                                Some(matches_after),
                                outlook_memo,
                            )
                        }
                    };
                let ai = actor_id as usize;
                let my_matches_new = shares_power_with_goal(state, &state.players[ai], card_id);
                let my_matches_old = old_card_id
                    .is_some_and(|oid| shares_power_with_goal(state, &state.players[ai], oid));
                let my_match_delta = i32::from(my_matches_new) - i32::from(my_matches_old);
                if let Some(ex) = state.players[ai].explorer
                    && (footprints[ai].contains(coord)
                        || (matches_before_u32[ai] <= 2 && my_match_delta != 0))
                {
                    let matches_after =
                        (matches_before_u32[ai] as i32 + my_match_delta).max(0) as u32;
                    let (my_out_after, my_rw_after_u8) =
                        eval_playcard_player(actor_id, ex, my_matches_new, matches_after);
                    a[50] = ((my_out_after - outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
                    a[51] = ((my_rw_after_u8 as f32 - runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
                }
                if my_match_delta != 0 {
                    a[52] = (my_match_delta as f32) * 0.2;
                }
                let mut w_out_d = 0.0f32;
                let mut w_rw_d = 0.0f32;
                for p in &state.players {
                    if p.id == actor_id {
                        continue;
                    }
                    let pi = p.id as usize;
                    let opp_matches_new = shares_power_with_goal(state, p, card_id);
                    let opp_matches_old =
                        old_card_id.is_some_and(|oid| shares_power_with_goal(state, p, oid));
                    let opp_match_delta = i32::from(opp_matches_new) - i32::from(opp_matches_old);
                    let (od, rd) = if let Some(ex) = p.explorer {
                        if footprints[pi].contains(coord)
                            || (matches_before_u32[pi] <= 2 && opp_match_delta != 0)
                        {
                            let matches_after =
                                (matches_before_u32[pi] as i32 + opp_match_delta).max(0) as u32;
                            let (out_after, rw_after_u8) =
                                eval_playcard_player(p.id, ex, opp_matches_new, matches_after);
                            (
                                ((out_after - outlook_before[pi]) / 5.0).clamp(-1.5, 1.5),
                                ((rw_after_u8 as f32 - runway_before[pi]) / 5.0).clamp(-1.0, 1.0),
                            )
                        } else {
                            (0.0, 0.0)
                        }
                    } else {
                        (0.0, 0.0)
                    };
                    let w = opp_weights[pi];
                    w_out_d += w * od;
                    w_rw_d += w * rd;
                    if Some(p.id) == t1_opt {
                        a[54] = od;
                        a[55] = rd;
                        a[56] = (opp_match_delta as f32) * 0.2;
                    } else if Some(p.id) == t2_opt {
                        a[58] = od;
                        a[59] = rd;
                        a[60] = (opp_match_delta as f32) * 0.2;
                    }
                }
                a[62] = (w_out_d * inv_opp_w).clamp(-1.5, 1.5);
                a[63] = (w_rw_d * inv_opp_w).clamp(-1.0, 1.0);
                let board_len_after = if old_card_id.is_some() {
                    state.board.len()
                } else {
                    state.board.len() + 1
                };
                let pv = preview_playcard_powers(
                    state,
                    actor_id,
                    card_id,
                    t1_opt,
                    me.hand.len().saturating_sub(1),
                    board_len_after,
                );
                a[64..68].copy_from_slice(&pv);
                true
            }
            GameAction::PowerLogic { coord, rotation }
                if actions_known_legal
                    && rotation < 6
                    && matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                        if pending.power == Power::Logic && !rs.is_power_disabled(Power::Logic))
                    && !is_inhabited(coord)
                    && !is_coord_perimeter_shielded(state, coord)
                    && state.board.get(&coord).is_some_and(|p| p.rotation != rotation)
                    && can_overlay_board_power() =>
            {
                let Some(placed_logic) = state.board.get(&coord) else {
                    continue;
                };
                let overlay = BoardOverlay2::single_placed(coord, placed_logic.card_id, rotation);
                let ai = actor_id as usize;
                if let Some(ex) = state.players[ai].explorer
                    && footprints[ai].contains(coord)
                {
                    let (my_out_after, my_rw_after_u8) =
                        evaluate_move_outlook_and_runway_with_overlay2_memo(
                            state,
                            actor_id,
                            ex,
                            steps,
                            true,
                            2,
                            overlay,
                            Some(matches_before_u32[ai]),
                            outlook_memo,
                        );
                    a[50] = ((my_out_after - outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
                    a[51] = ((my_rw_after_u8 as f32 - runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
                }
                let mut w_out_d = 0.0f32;
                let mut w_rw_d = 0.0f32;
                for p in &state.players {
                    if p.id == actor_id {
                        continue;
                    }
                    let pi = p.id as usize;
                    let (od, rd) = if let Some(ex) = p.explorer
                        && footprints[pi].contains(coord)
                    {
                        let (out_after, rw_after_u8) =
                            evaluate_move_outlook_and_runway_with_overlay2_memo(
                                state,
                                p.id,
                                ex,
                                steps,
                                true,
                                2,
                                overlay,
                                Some(matches_before_u32[pi]),
                                outlook_memo,
                            );
                        (
                            ((out_after - outlook_before[pi]) / 5.0).clamp(-1.5, 1.5),
                            ((rw_after_u8 as f32 - runway_before[pi]) / 5.0).clamp(-1.0, 1.0),
                        )
                    } else {
                        (0.0, 0.0)
                    };
                    let w = opp_weights[pi];
                    w_out_d += w * od;
                    w_rw_d += w * rd;
                    if Some(p.id) == t1_opt {
                        a[54] = od;
                        a[55] = rd;
                    } else if Some(p.id) == t2_opt {
                        a[58] = od;
                        a[59] = rd;
                    }
                }
                a[62] = (w_out_d * inv_opp_w).clamp(-1.5, 1.5);
                a[63] = (w_rw_d * inv_opp_w).clamp(-1.0, 1.0);
                true
            }
            GameAction::PowerBrawn { from, to, rotation }
                if actions_known_legal
                    && rotation < 6
                    && matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                        if pending.power == Power::Brawn && !rs.is_power_disabled(Power::Brawn))
                    && !is_inhabited(from)
                    && !is_coord_perimeter_shielded(state, from)
                    && !state.board.contains_key(&to)
                    && state
                        .board
                        .get(&from)
                        .is_some_and(|p| p.under_stack_slice().is_empty())
                    && can_overlay_board_power() =>
            {
                let Some(placed_from) = state.board.get(&from) else {
                    continue;
                };
                let overlay = BoardOverlay2::Two(
                    BoardOverlayEntry::Removed { coord: from },
                    BoardOverlayEntry::Placed {
                        coord: to,
                        card_id: placed_from.card_id,
                        rotation,
                    },
                );
                let ai = actor_id as usize;
                if let Some(ex) = state.players[ai].explorer
                    && footprints[ai].contains_any_two(from, to)
                {
                    let (my_out_after, my_rw_after_u8) =
                        evaluate_move_outlook_and_runway_with_overlay2_memo(
                            state,
                            actor_id,
                            ex,
                            steps,
                            true,
                            2,
                            overlay,
                            Some(matches_before_u32[ai]),
                            outlook_memo,
                        );
                    a[50] = ((my_out_after - outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
                    a[51] = ((my_rw_after_u8 as f32 - runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
                }
                let mut w_out_d = 0.0f32;
                let mut w_rw_d = 0.0f32;
                for p in &state.players {
                    if p.id == actor_id {
                        continue;
                    }
                    let pi = p.id as usize;
                    let (od, rd) = if let Some(ex) = p.explorer
                        && footprints[pi].contains_any_two(from, to)
                    {
                        let (out_after, rw_after_u8) =
                            evaluate_move_outlook_and_runway_with_overlay2_memo(
                                state,
                                p.id,
                                ex,
                                steps,
                                true,
                                2,
                                overlay,
                                Some(matches_before_u32[pi]),
                                outlook_memo,
                            );
                        (
                            ((out_after - outlook_before[pi]) / 5.0).clamp(-1.5, 1.5),
                            ((rw_after_u8 as f32 - runway_before[pi]) / 5.0).clamp(-1.0, 1.0),
                        )
                    } else {
                        (0.0, 0.0)
                    };
                    let w = opp_weights[pi];
                    w_out_d += w * od;
                    w_rw_d += w * rd;
                    if Some(p.id) == t1_opt {
                        a[54] = od;
                        a[55] = rd;
                    } else if Some(p.id) == t2_opt {
                        a[58] = od;
                        a[59] = rd;
                    }
                }
                a[62] = (w_out_d * inv_opp_w).clamp(-1.5, 1.5);
                a[63] = (w_rw_d * inv_opp_w).clamp(-1.0, 1.0);
                true
            }
            GameAction::PowerDeviance {
                coord_a,
                coord_b,
                rotation_a,
                rotation_b,
            } if actions_known_legal
                && rotation_a < 6
                && rotation_b < 6
                && coord_a != coord_b
                && matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                    if pending.power == Power::Deviance
                        && rs.deviance_mode != DevianceMode::Sanctuary
                        && !rs.is_power_disabled(Power::Deviance))
                && !is_inhabited(coord_a)
                && !is_inhabited(coord_b)
                && !is_coord_perimeter_shielded(state, coord_a)
                && !is_coord_perimeter_shielded(state, coord_b)
                && state
                    .board
                    .get(&coord_a)
                    .is_some_and(|p| p.under_stack_slice().is_empty())
                && state
                    .board
                    .get(&coord_b)
                    .is_some_and(|p| p.under_stack_slice().is_empty())
                && can_overlay_board_power() =>
            {
                let (Some(pa), Some(pb)) = (state.board.get(&coord_a), state.board.get(&coord_b))
                else {
                    continue;
                };
                let overlay = BoardOverlay2::Two(
                    BoardOverlayEntry::Placed {
                        coord: coord_a,
                        card_id: pb.card_id,
                        rotation: rotation_a,
                    },
                    BoardOverlayEntry::Placed {
                        coord: coord_b,
                        card_id: pa.card_id,
                        rotation: rotation_b,
                    },
                );
                let ai = actor_id as usize;
                if let Some(ex) = state.players[ai].explorer
                    && footprints[ai].contains_any_two(coord_a, coord_b)
                {
                    let (my_out_after, my_rw_after_u8) =
                        evaluate_move_outlook_and_runway_with_overlay2_memo(
                            state,
                            actor_id,
                            ex,
                            steps,
                            true,
                            2,
                            overlay,
                            Some(matches_before_u32[ai]),
                            outlook_memo,
                        );
                    a[50] = ((my_out_after - outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
                    a[51] = ((my_rw_after_u8 as f32 - runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
                }
                let mut w_out_d = 0.0f32;
                let mut w_rw_d = 0.0f32;
                for p in &state.players {
                    if p.id == actor_id {
                        continue;
                    }
                    let pi = p.id as usize;
                    let (od, rd) = if let Some(ex) = p.explorer
                        && footprints[pi].contains_any_two(coord_a, coord_b)
                    {
                        let (out_after, rw_after_u8) =
                            evaluate_move_outlook_and_runway_with_overlay2_memo(
                                state,
                                p.id,
                                ex,
                                steps,
                                true,
                                2,
                                overlay,
                                Some(matches_before_u32[pi]),
                                outlook_memo,
                            );
                        (
                            ((out_after - outlook_before[pi]) / 5.0).clamp(-1.5, 1.5),
                            ((rw_after_u8 as f32 - runway_before[pi]) / 5.0).clamp(-1.0, 1.0),
                        )
                    } else {
                        (0.0, 0.0)
                    };
                    let w = opp_weights[pi];
                    w_out_d += w * od;
                    w_rw_d += w * rd;
                    if Some(p.id) == t1_opt {
                        a[54] = od;
                        a[55] = rd;
                    } else if Some(p.id) == t2_opt {
                        a[58] = od;
                        a[59] = rd;
                    }
                }
                a[62] = (w_out_d * inv_opp_w).clamp(-1.5, 1.5);
                a[63] = (w_rw_d * inv_opp_w).clamp(-1.0, 1.0);
                true
            }
            GameAction::PowerKnowHow { coord }
                if actions_known_legal
                    && matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                        if pending.power == Power::KnowHow
                            && rs.know_how_mode != KnowHowMode::Sanctuary
                            && !rs.is_power_disabled(Power::KnowHow))
                    && !is_inhabited(coord)
                    && !is_coord_perimeter_shielded(state, coord)
                    && (rs.know_how_mode == KnowHowMode::RemoveOnly
                        || (rs.know_how_mode == KnowHowMode::RemoveAndDraw
                            && state.draw_pile.len() >= 3))
                    && state
                        .board
                        .get(&coord)
                        .is_some_and(|p| p.under_stack_slice().is_empty())
                    && can_overlay_board_power() =>
            {
                let Some(removed_p) = state.board.get(&coord) else {
                    continue;
                };
                let old_cid = removed_p.card_id;
                let overlay = BoardOverlay2::single_removed(coord);
                let ai = actor_id as usize;
                let my_match_delta = -i32::from(shares_power_with_goal(
                    state,
                    &state.players[ai],
                    old_cid,
                ));
                if let Some(ex) = state.players[ai].explorer
                    && (footprints[ai].contains(coord)
                        || (matches_before_u32[ai] <= 2 && my_match_delta != 0))
                {
                    let matches_after =
                        (matches_before_u32[ai] as i32 + my_match_delta).max(0) as u32;
                    let (my_out_after, my_rw_after_u8) =
                        evaluate_move_outlook_and_runway_with_overlay2_memo(
                            state,
                            actor_id,
                            ex,
                            steps,
                            true,
                            2,
                            overlay,
                            Some(matches_after),
                            outlook_memo,
                        );
                    a[50] = ((my_out_after - outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
                    a[51] = ((my_rw_after_u8 as f32 - runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
                }
                if my_match_delta != 0 {
                    a[52] = (my_match_delta as f32) * 0.2;
                }
                let mut w_out_d = 0.0f32;
                let mut w_rw_d = 0.0f32;
                for p in &state.players {
                    if p.id == actor_id {
                        continue;
                    }
                    let pi = p.id as usize;
                    let opp_match_delta = -i32::from(shares_power_with_goal(state, p, old_cid));
                    let (od, rd) = if let Some(ex) = p.explorer
                        && (footprints[pi].contains(coord)
                            || (matches_before_u32[pi] <= 2 && opp_match_delta != 0))
                    {
                        let matches_after =
                            (matches_before_u32[pi] as i32 + opp_match_delta).max(0) as u32;
                        let (out_after, rw_after_u8) =
                            evaluate_move_outlook_and_runway_with_overlay2_memo(
                                state,
                                p.id,
                                ex,
                                steps,
                                true,
                                2,
                                overlay,
                                Some(matches_after),
                                outlook_memo,
                            );
                        (
                            ((out_after - outlook_before[pi]) / 5.0).clamp(-1.5, 1.5),
                            ((rw_after_u8 as f32 - runway_before[pi]) / 5.0).clamp(-1.0, 1.0),
                        )
                    } else {
                        (0.0, 0.0)
                    };
                    let w = opp_weights[pi];
                    w_out_d += w * od;
                    w_rw_d += w * rd;
                    if Some(p.id) == t1_opt {
                        a[54] = od;
                        a[55] = rd;
                        a[56] = (opp_match_delta as f32) * 0.2;
                    } else if Some(p.id) == t2_opt {
                        a[58] = od;
                        a[59] = rd;
                        a[60] = (opp_match_delta as f32) * 0.2;
                    }
                }
                a[62] = (w_out_d * inv_opp_w).clamp(-1.5, 1.5);
                a[63] = (w_rw_d * inv_opp_w).clamp(-1.0, 1.0);
                true
            }
            GameAction::PowerCreativity {
                hand_card_id,
                target: target_coord,
                rotation,
            } if actions_known_legal
                && rotation < 6
                && matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                    if pending.power == Power::Creativity && !rs.is_power_disabled(Power::Creativity))
                && !is_inhabited(target_coord)
                && !is_coord_perimeter_shielded(state, target_coord)
                && state.players[actor_id as usize].hand.contains(&hand_card_id)
                && state.board.contains_key(&target_coord)
                && can_overlay_board_power() => {
                let Some(old_p) = state.board.get(&target_coord) else {
                    continue;
                };
                let old_cid = old_p.card_id;
                let overlay = BoardOverlay2::single_placed(target_coord, hand_card_id, rotation);
                let ai = actor_id as usize;
                let my_matches_new = shares_power_with_goal(state, &state.players[ai], hand_card_id);
                let my_matches_old = shares_power_with_goal(state, &state.players[ai], old_cid);
                let my_match_delta = i32::from(my_matches_new) - i32::from(my_matches_old);
                if let Some(ex) = state.players[ai].explorer
                    && (footprints[ai].contains(target_coord)
                        || (matches_before_u32[ai] <= 2 && my_match_delta != 0))
                {
                    let matches_after =
                        (matches_before_u32[ai] as i32 + my_match_delta).max(0) as u32;
                    let (my_out_after, my_rw_after_u8) =
                        evaluate_move_outlook_and_runway_with_overlay2_memo(
                            state,
                            actor_id,
                            ex,
                            steps,
                            true,
                            2,
                            overlay,
                            Some(matches_after),
                            outlook_memo,
                        );
                    a[50] = ((my_out_after - outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
                    a[51] = ((my_rw_after_u8 as f32 - runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
                }
                if my_match_delta != 0 {
                    a[52] = (my_match_delta as f32) * 0.2;
                }
                let mut w_out_d = 0.0f32;
                let mut w_rw_d = 0.0f32;
                for p in &state.players {
                    if p.id == actor_id {
                        continue;
                    }
                    let pi = p.id as usize;
                    let opp_matches_new = shares_power_with_goal(state, p, hand_card_id);
                    let opp_matches_old = shares_power_with_goal(state, p, old_cid);
                    let opp_match_delta = i32::from(opp_matches_new) - i32::from(opp_matches_old);
                    let (od, rd) = if let Some(ex) = p.explorer
                        && (footprints[pi].contains(target_coord)
                            || (matches_before_u32[pi] <= 2 && opp_match_delta != 0))
                    {
                        let matches_after =
                            (matches_before_u32[pi] as i32 + opp_match_delta).max(0) as u32;
                        let (out_after, rw_after_u8) =
                            evaluate_move_outlook_and_runway_with_overlay2_memo(
                                state,
                                p.id,
                                ex,
                                steps,
                                true,
                                2,
                                overlay,
                                Some(matches_after),
                                outlook_memo,
                            );
                        (
                            ((out_after - outlook_before[pi]) / 5.0).clamp(-1.5, 1.5),
                            ((rw_after_u8 as f32 - runway_before[pi]) / 5.0).clamp(-1.0, 1.0),
                        )
                    } else {
                        (0.0, 0.0)
                    };
                    let w = opp_weights[pi];
                    w_out_d += w * od;
                    w_rw_d += w * rd;
                    if Some(p.id) == t1_opt {
                        a[54] = od;
                        a[55] = rd;
                        a[56] = (opp_match_delta as f32) * 0.2;
                    } else if Some(p.id) == t2_opt {
                        a[58] = od;
                        a[59] = rd;
                        a[60] = (opp_match_delta as f32) * 0.2;
                    }
                }
                a[62] = (w_out_d * inv_opp_w).clamp(-1.5, 1.5);
                a[63] = (w_rw_d * inv_opp_w).clamp(-1.0, 1.0);
                true
            }
            // Zero-delta phase transitions (strictly phase- & legality-guarded for public API parity!)
            GameAction::ChooseTurnOrder { .. }
                if matches!(state.phase, GamePhase::ChooseTurnOrder) =>
            {
                true
            }
            GameAction::ChoosePower { power }
                if matches!(state.phase, GamePhase::ChoosePower { played_card_id, .. }
                    if state.card(played_card_id).has_power(power) && !rs.is_power_disabled(power))
                    && !(power == Power::Luck && luck_may_flip_overdrive) =>
            {
                true
            }
            GameAction::DeclinePower
                if matches!(state.phase, GamePhase::ChoosePower { .. })
                    && rs.optional_power
                    && can_overlay_non_board_end_turn() =>
            {
                a[45] = -1.0;
                a[67] = -0.5;
                true
            }
            GameAction::PowerGusto
                if matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                    if pending.power == Power::Gusto && !rs.is_power_disabled(Power::Gusto))
                    && state.players[actor_id as usize].explorer.is_some() =>
            {
                true
            }
            // Carbon Audit #2 + HijackScore: evaluate caster's immediate hijack scoring outlook!
            GameAction::PowerCommand { target_player_id }
                if matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                    if pending.power == Power::Command && !rs.is_power_disabled(Power::Command))
                    && (target_player_id as usize) < state.players.len()
                    && target_player_id != actor_id
                    && state.players[target_player_id as usize].explorer.is_some()
                    && !is_player_sabotage_protected(state, target_player_id)
                    && (rs.command_mode == CommandMode::Canonical
                        || rs.command_mode == CommandMode::HijackScore
                        || is_player_warded(state, target_player_id)
                        || (rs.mismatch_points >= 0
                            && rs.dead_end_penalty >= 0
                            && rs.void_points >= 0)) =>
            {
                if rs.command_mode == CommandMode::HijackScore
                    && let Some(vex) = state.players[target_player_id as usize].explorer
                {
                    let hijack_out =
                        evaluate_hijack_command_outlook(state, actor_id, vex, rs.command_steps);
                    a[50] = (hijack_out / 5.0).clamp(-1.5, 2.0);
                }
                true
            }
            GameAction::PowerFaith { power }
                if matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                    if pending.power == Power::Faith && !rs.is_power_disabled(Power::Faith))
                    && !(power == Power::Luck && luck_may_flip_overdrive)
                    && state.players[actor_id as usize].goal_card_id.is_some()
                    && (active_goal_power_mask(state, &state.players[actor_id as usize])
                        & power.bit())
                        != 0 =>
            {
                true
            }
            GameAction::PowerWit { power }
                if matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                    if pending.power == Power::Wit && !rs.is_power_disabled(Power::Wit))
                    && !(power == Power::Luck && luck_may_flip_overdrive)
                    && state.players[actor_id as usize]
                        .explorer
                        .and_then(|ex| state.board.get(&ex.pos.coord))
                        .is_some_and(|pc| state.card(pc.card_id).has_power(power)) =>
            {
                true
            }
            GameAction::PowerLust {
                hand_card_id,
                power,
            } if matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                if pending.power == Power::Lust && !rs.is_power_disabled(Power::Lust))
                && !(power == Power::Luck && luck_may_flip_overdrive)
                && state.players[actor_id as usize].hand.contains(&hand_card_id)
                && state.card(hand_card_id).has_power(power) =>
            {
                true
            }
            GameAction::PowerSanctuary { protect_perimeter }
                if matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                    if is_power_sanctuary(pending.power, rs)
                        && !rs.is_power_disabled(pending.power))
                    && matches!(
                        (rs.sanctuary_mode, protect_perimeter),
                        (SanctuaryMode::SelfOrPerimeter, _)
                            | (SanctuaryMode::SelfOnly, false)
                            | (
                                SanctuaryMode::PerimeterOnly
                                    | SanctuaryMode::SelfAndPerimeter
                                    | SanctuaryMode::PerimeterAndInhabitants,
                                true
                            )
                    )
                    && (!protect_perimeter
                        || state.players[actor_id as usize].explorer.is_some())
                    && can_overlay_non_board_end_turn() =>
            {
                true
            }
            GameAction::DiscardHandCard { card_id }
                if matches!(
                    state.phase,
                    GamePhase::TrimHand { max_hand, resume }
                        if state.players[actor_id as usize].hand.contains(&card_id)
                            && (state.players[actor_id as usize].hand.len().saturating_sub(1)
                                > max_hand as usize
                                || (matches!(
                                    resume,
                                    ExhaustionResume::EndTurn | ExhaustionResume::AfterPlayMove
                                ) && can_overlay_non_board_end_turn()))
                ) =>
            {
                // Only removes `card_id` from actor's hand; zero board/score/explorer/goal deltas.
                let hand = &state.players[actor_id as usize].hand;
                let rem_len = hand.len().saturating_sub(1);
                if rem_len > 0 {
                    let mut skipped = false;
                    let mut hm = 0.0f32;
                    let mut pmask = 0u16;
                    let mut hexits = 0.0f32;
                    let me_ref = &state.players[actor_id as usize];
                    for &cid in hand {
                        if !skipped && cid == card_id {
                            skipped = true;
                            continue;
                        }
                        if shares_power_with_goal(state, me_ref, cid) {
                            hm += 1.0;
                        }
                        let c = state.card(cid);
                        pmask |= c.power_mask();
                        for t in c.tiles {
                            if t.has_outer_portal() {
                                hexits += 1.0;
                            }
                        }
                    }
                    let hlen = rem_len as f32;
                    a[91] = (hm / hlen).clamp(0.0, 1.0);
                    a[92] = (pmask.count_ones() as f32 / (hlen * 2.0)).clamp(0.0, 1.0);
                    a[93] = (hexits / (hlen * 6.0)).clamp(0.0, 1.0);
                }
                true
            }
            // Single-player facing flip: fused 1-pass outlook+runway (zero clone, zero opp walks!)
            GameAction::PowerCuriosity { facing }
                if matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                    if pending.power == Power::Curiosity && !rs.is_power_disabled(Power::Curiosity))
                    && state.players[actor_id as usize]
                        .explorer
                        .is_some_and(|ex| !rs.reorient_must_flip || facing != ex.facing)
                    && can_overlay_non_board_end_turn() =>
            {
                let ai = actor_id as usize;
                if let Some(ex) = state.players[ai].explorer {
                    let new_ex = ExplorerState { pos: ex.pos, facing };
                    let (my_out_after, my_rw_after_u8) =
                        evaluate_move_outlook_and_runway_with_overlay2(
                            state,
                            actor_id,
                            new_ex,
                            steps,
                            true,
                            2,
                            BoardOverlay2::None,
                            Some(matches_before_u32[ai]),
                            None,
                        );
                    a[50] = ((my_out_after - outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
                    a[51] = ((my_rw_after_u8 as f32 - runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
                }
                true
            }
            // Single-opponent facing flip: fused 1-pass outlook+runway on target seat only!
            GameAction::PowerCharm {
                target_player_id,
                facing,
            } if matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                if pending.power == Power::Charm && !rs.is_power_disabled(Power::Charm))
                && (target_player_id as usize) < state.players.len()
                && target_player_id != actor_id
                && !is_player_sabotage_protected(state, target_player_id)
                && state.players[target_player_id as usize]
                    .explorer
                    .is_some_and(|ex| !rs.reorient_must_flip || facing != ex.facing)
                && can_overlay_non_board_end_turn() =>
            {
                let ti = target_player_id as usize;
                if let Some(ex) = state.players[ti].explorer {
                    let new_ex = ExplorerState { pos: ex.pos, facing };
                    let (out_after, rw_after_u8) = evaluate_move_outlook_and_runway_with_overlay2(
                        state,
                        target_player_id,
                        new_ex,
                        steps,
                        true,
                        2,
                        BoardOverlay2::None,
                        Some(matches_before_u32[ti]),
                        None,
                    );
                    let od = ((out_after - outlook_before[ti]) / 5.0).clamp(-1.5, 1.5);
                    let rd = ((rw_after_u8 as f32 - runway_before[ti]) / 5.0).clamp(-1.0, 1.0);
                    let w = opp_weights[ti];
                    if Some(target_player_id) == t1_opt {
                        a[54] = od;
                        a[55] = rd;
                    } else if Some(target_player_id) == t2_opt {
                        a[58] = od;
                        a[59] = rd;
                    }
                    a[62] = (w * od * inv_opp_w).clamp(-1.5, 1.5);
                    a[63] = (w * rd * inv_opp_w).clamp(-1.0, 1.0);
                }
                true
            }
            // Zero-clone PowerStealth fast path (`AllEntered` AND `DestinationOnly`): computes
            // `get_stealth_shortcuts` ONCE per leaf instead of up to 64 times, faithfully matches
            // `powers.rs` FreshHexMode + per-step score clamping, and skips cloning + opponent walks!
            // Uses dedicated `can_overlay_stealth_end_turn` because Stealth mutates `InhabitedCoords`.
            GameAction::PowerStealth { dest, facing }
                if matches!(&state.phase, GamePhase::ResolvePower { pending, .. }
                    if pending.power == Power::Stealth && !rs.is_power_disabled(Power::Stealth))
                    && state.players[actor_id as usize]
                        .explorer
                        .is_some_and(|ex| can_overlay_stealth_end_turn(dest.coord, ex.pos.coord)) =>
            {
                let ai = actor_id as usize;
                if let Some(ex) = state.players[ai].explorer {
                    let shortcuts = stealth_shortcuts_cache.get_or_insert_with(|| {
                        get_stealth_shortcuts(
                            &state.board,
                            &state.cards,
                            ex.pos,
                            rs.stealth_allow_revisit_card,
                        )
                    });
                    if let Some(sc) = shortcuts.iter().find(|s| s.dest == dest) {
                        let match_pts = state.effective_match_points();
                        let mismatch_pts = rs.mismatch_points;
                        let allow_neg = rs.allow_negative_scores;
                        let warded = is_player_warded(state, actor_id);
                        let mut cur_score = scores_before[ai];
                        let mut local_scored: [HexCoord; 8] = [HexCoord { q: 0, r: 0 }; 8];
                        let mut local_scored_len = 0usize;
                        let mut local_overflow = false;

                        let coords_slice: &[HexCoord] = match rs.stealth_scoring {
                            StealthScoring::AllEntered => sc.entered_coords.as_slice(),
                            StealthScoring::DestinationOnly => {
                                if sc.dest.coord == ex.pos.coord {
                                    &[]
                                } else {
                                    std::slice::from_ref(&sc.dest.coord)
                                }
                            }
                        };

                        for &coord in coords_slice {
                            let Some(placed) = state.board.get(&coord) else {
                                continue;
                            };
                            let matches = shares_power_with_goal(
                                state,
                                &state.players[ai],
                                placed.card_id,
                            );
                            let raw_delta = if matches {
                                if rs.fresh_hex_mode == FreshHexMode::Off {
                                    match_pts
                                } else {
                                    let key = (actor_id, coord);
                                    let already = state.turn_scored_coords.contains(&key)
                                        || local_scored[..local_scored_len].contains(&coord);
                                    if already {
                                        0
                                    } else if local_scored_len < local_scored.len() {
                                        local_scored[local_scored_len] = coord;
                                        local_scored_len += 1;
                                        match_pts
                                    } else {
                                        local_overflow = true;
                                        break;
                                    }
                                }
                            } else {
                                mismatch_pts
                            };
                            let delta = if warded && raw_delta < 0 { 0 } else { raw_delta };
                            let next_raw = cur_score.saturating_add(delta);
                            cur_score = if allow_neg { next_raw } else { next_raw.max(0) };
                        }

                        if !local_overflow
                            && (state.turn_moved || local_scored_len == 0)
                            && cur_score < state.effective_target_points()
                        {
                            a[49] = ((cur_score - scores_before[ai]) as f32 / target).clamp(-1.0, 1.0);
                            let new_ex = ExplorerState { pos: dest, facing };
                            let (my_out_after, my_rw_after_u8) =
                                evaluate_move_outlook_and_runway_with_overlay2(
                                    state,
                                    actor_id,
                                    new_ex,
                                    steps,
                                    true,
                                    2,
                                    BoardOverlay2::None,
                                    Some(matches_before_u32[ai]),
                                    None,
                                );
                            a[50] = ((my_out_after - outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
                            a[51] =
                                ((my_rw_after_u8 as f32 - runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
            GameAction::SetupGoal { .. }
            | GameAction::SetupPlace { .. }
            | GameAction::SetupExplorer { .. }
            | GameAction::ChooseTurnOrder { .. }
            | GameAction::UseAvatarAbility
            | GameAction::StepMove { .. }
            | GameAction::ChooseVoidGoal { .. }
            | GameAction::SelectSwappedGoal { .. }
            | GameAction::PlayCard { .. }
            | GameAction::ChoosePower { .. }
            | GameAction::DeclinePower
            | GameAction::PowerFizzle
            | GameAction::PowerCuriosity { .. }
            | GameAction::PowerCharm { .. }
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
            | GameAction::PowerPhilosophy { .. }
            | GameAction::PowerFaith { .. }
            | GameAction::PowerWit { .. }
            | GameAction::PowerGreed
            | GameAction::PowerLust { .. }
            | GameAction::DiscardHandCard { .. }
            | GameAction::ChooseExhaustion { .. }
            | GameAction::GreedReinventGoal { .. }
            | GameAction::RatRaceRedirect { .. }
            | GameAction::PauseMoveToPlay => false,
        };

        if !fast_handled && !is_blind_draw
            && let Ok(next) = apply_action(state, action) {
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
                    | GameAction::GreedReinventGoal { card_id } => Some(card_id),
                    GameAction::PowerPhilosophy { new_goal_card_id } => Some(new_goal_card_id),
                    GameAction::SetupPlace { .. }
                    | GameAction::SetupExplorer { .. }
                    | GameAction::ChooseTurnOrder { .. }
                    | GameAction::UseAvatarAbility
                    | GameAction::StepMove { .. }
                    | GameAction::RatRaceRedirect { .. }
                    | GameAction::PauseMoveToPlay
                    | GameAction::ChooseVoidGoal { .. }
                    | GameAction::PlayCard { .. }
                    | GameAction::ChoosePower { .. }
                    | GameAction::DeclinePower
                    | GameAction::PowerFizzle
                    | GameAction::PowerCuriosity { .. }
                    | GameAction::PowerCharm { .. }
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
                    | GameAction::PowerFaith { .. }
                    | GameAction::PowerWit { .. }
                    | GameAction::PowerGreed
                    | GameAction::PowerLust { .. }
                    | GameAction::DiscardHandCard { .. }
                    | GameAction::ChooseExhaustion { .. } => state.players[ai].goal_card_id,
                };
                let my_goal_blind = me_after.goal_card_id != expected_known_goal;
                a[49] = ((me_after.score - scores_before[ai]) as f32 / target).clamp(-1.0, 1.0);
                let my_rw_after = me_after
                    .explorer
                    .map_or(0.0, |ex| measure_safe_runway(&next, ex, steps) as f32);
                a[51] = ((my_rw_after - runway_before[ai]) / 5.0).clamp(-1.0, 1.0);
                if !my_goal_blind {
                    let my_out_after = me_after
                        .explorer
                        .map_or(0.0, |ex| evaluate_move_outlook(&next, actor_id, ex, steps, true, 2));
                    let my_m_after = count_board_goal_matches(&next, me_after) as f32;
                    a[50] = ((my_out_after - outlook_before[ai]) / 5.0).clamp(-1.5, 1.5);
                    a[52] = ((my_m_after - matches_before[ai]) / 5.0).clamp(-1.0, 1.0);
                }

                let mut w_score_d = 0.0f32;
                let mut w_out_d = 0.0f32;
                let mut w_rw_d = 0.0f32;
                for p_after in &next.players {
                    if p_after.id == actor_id {
                        continue;
                    }
                    let pi = p_after.id as usize;
                    let opp_goal_blind = p_after.goal_card_id != state.players[pi].goal_card_id;
                    let sd =
                        ((p_after.score - scores_before[pi]) as f32 / target).clamp(-1.0, 1.0);
                    let rw_after = p_after
                        .explorer
                        .map_or(0.0, |ex| measure_safe_runway(&next, ex, steps) as f32);
                    let rd = ((rw_after - runway_before[pi]) / 5.0).clamp(-1.0, 1.0);
                    let od = if opp_goal_blind {
                        0.0
                    } else {
                        let out_after = p_after
                            .explorer
                            .map_or(0.0, |ex| evaluate_move_outlook(&next, p_after.id, ex, steps, true, 2));
                        ((out_after - outlook_before[pi]) / 5.0).clamp(-1.5, 1.5)
                    };

                    let w = opp_weights[pi];
                    w_score_d += w * sd;
                    w_out_d += w * od;
                    w_rw_d += w * rd;

                    if Some(p_after.id) == t1_opt {
                        let md = if opp_goal_blind {
                            0.0
                        } else {
                            ((count_board_goal_matches(&next, p_after) as f32 - matches_before[pi])
                                / 5.0)
                                .clamp(-1.0, 1.0)
                        };
                        a[53] = sd;
                        a[54] = od;
                        a[55] = rd;
                        a[56] = md;
                    } else if Some(p_after.id) == t2_opt {
                        let md = if opp_goal_blind {
                            0.0
                        } else {
                            ((count_board_goal_matches(&next, p_after) as f32 - matches_before[pi])
                                / 5.0)
                                .clamp(-1.0, 1.0)
                        };
                        a[57] = sd;
                        a[58] = od;
                        a[59] = rd;
                        a[60] = md;
                    }
                }
                a[61] = (w_score_d * inv_opp_w).clamp(-1.0, 1.0);
                a[62] = (w_out_d * inv_opp_w).clamp(-1.5, 1.5);
                a[63] = (w_rw_d * inv_opp_w).clamp(-1.0, 1.0);

                if let GameAction::PlayCard { card_id, .. } = action {
                    let pv = preview_playcard_powers(
                        &next,
                        actor_id,
                        card_id,
                        t1_opt,
                        me_after.hand.len(),
                        next.board.len(),
                    );
                    a[64..68].copy_from_slice(&pv);
                } else if matches!(action, GameAction::PowerFizzle) {
                    a[67] = -1.0;
                } else if matches!(action, GameAction::DeclinePower) {
                    a[67] = -0.5;
                }

                // v7 TrimHand remaining-hand quality features (91..94) — unbiased power diversity!
                if matches!(action, GameAction::DiscardHandCard { .. }) && !me_after.hand.is_empty()
                {
                    let mut hm = 0.0f32;
                    let mut pmask = 0u16;
                    let mut hexits = 0.0f32;
                    for &cid in &me_after.hand {
                        if shares_power_with_goal(&next, me_after, cid) {
                            hm += 1.0;
                        }
                        let c = next.card(cid);
                        pmask |= c.power_mask();
                        for t in c.tiles {
                            if t.has_outer_portal() {
                                hexits += 1.0;
                            }
                        }
                    }
                    let hlen = me_after.hand.len() as f32;
                    a[91] = (hm / hlen).clamp(0.0, 1.0);
                    a[92] = (pmask.count_ones() as f32 / (hlen * 2.0)).clamp(0.0, 1.0);
                    a[93] = (hexits / (hlen * 6.0)).clamp(0.0, 1.0);
                }
            }

        // 5. Avatar, Turn-Order, Target-Threat (8 dims: 80..88) + v5 Tactical Signals (8 dims: 88..96)
        if matches!(action, GameAction::UseAvatarAbility) {
            match me.avatar_ability {
                AvatarAbility::QuickStep => a[80] = 1.0,
                AvatarAbility::FreeReorient => {
                    a[81] = 1.0;
                    a[84] = get_my_flip_gain();
                }
                AvatarAbility::CycleHand => a[82] = 1.0,
                AvatarAbility::Ward => a[83] = 1.0,
            }
        }
        if matches!(action, GameAction::PowerCuriosity { .. }) {
            a[84] = get_my_flip_gain();
        }
        if let Some(tid) = target_pid {
            a[85] = if Some(tid) == t1_opt { 1.0 } else { 0.0 };
            a[86] = if Some(tid) == t2_opt { 1.0 } else { 0.0 };
        }
        if matches!(
            action,
            GameAction::ChooseTurnOrder {
                order: TurnOrderChoice::PlayFirst
            }
        ) {
            a[87] = 1.0;
        }
        if let GameAction::PowerSanctuary { protect_perimeter } = action {
            if protect_perimeter {
                a[89] = 1.0;
                a[90] = my_adj_board_frac;
            } else {
                a[83] = 1.0; // Ward-analog
                a[88] = 1.0;
            }
        } else if let GameAction::ChooseVoidGoal { swap_goal } = action {
            a[94] = if swap_goal { 1.0 } else { 0.0 };
            let swap_target_frac = if rs.goal_swap_mode == GoalSwapMode::Crossroads3
                && !state.crossroads_cards.is_empty()
            {
                let best_cr = state
                    .crossroads_cards
                    .iter()
                    .map(|&cid| count_board_matches_for_card(state, cid))
                    .max()
                    .unwrap_or(0) as f32;
                (best_cr / board_denom).clamp(0.0, 1.0)
            } else if rs.goal_swap_mode == GoalSwapMode::Draw2Pick1 {
                (1.0 - my_goal_match_frac * 0.85).clamp(0.0, 1.0)
            } else {
                1.0 - my_goal_match_frac
            };
            a[95] = if swap_goal {
                swap_target_frac
            } else {
                my_goal_match_frac
            };
        }

        out.push(a);
    }

    out
}

#[cfg(test)]
mod stealth_fastpath_tests {
    use super::*;
    use labyrinth_rules::engine::{apply_action_mut, create_game};
    use labyrinth_rules::types::{
        FreshHexMode, GameAction, GamePhase, PendingPowerContext, Power, PowerSourceKey,
        RulesetConfig, StealthScoring,
    };

    #[test]
    fn power_stealth_fast_path_matches_apply_action_under_all_entered_and_fresh_hex() {
        use labyrinth_rules::types::TurnOrderMode;
        for turn_order in [TurnOrderMode::MoveThenPlay, TurnOrderMode::PlayThenMove] {
            for stealth_scoring in [StealthScoring::AllEntered, StealthScoring::DestinationOnly] {
                for fresh_hex_mode in [
                    FreshHexMode::Off,
                    FreshHexMode::OncePerTurn,
                    FreshHexMode::ExcludeTurnStart,
                ] {
                    let mut checked_actions = 0usize;
                    for seed_idx in 0..12usize {
                        let mut rs = RulesetConfig::canonical();
                        rs.turn_order_mode = turn_order;
                        rs.stealth_scoring = stealth_scoring;
                        rs.fresh_hex_mode = fresh_hex_mode;
                        let mut state = create_game(
                            &format!("stealth-parity-seed-{seed_idx}"),
                            3,
                            21,
                            rs,
                            None,
                        )
                        .expect("valid game");
                        // Advance ~30 legal actions so the maze has ~10+ tiles and rich Stealth shortcuts.
                        for step in 0..30usize {
                            if matches!(state.phase, GamePhase::GameOver { .. }) {
                                break;
                            }
                            let la = get_legal_actions(&state, 32);
                            if la.is_empty() {
                                break;
                            }
                            apply_action_mut(&mut state, la[step % la.len()]).expect("legal step");
                        }
                        let actor = state.active_player_index;
                        if state.players[actor as usize].explorer.is_none()
                            || matches!(state.phase, GamePhase::GameOver { .. })
                        {
                            continue;
                        }
                        // Exercise both `turn_moved == true` (MoveThenPlay) and `false` (PlayThenMove)!
                        state.turn_moved = turn_order == TurnOrderMode::MoveThenPlay;
                        for (i, &coord) in state.board.keys().enumerate() {
                            if i % 2 == 0 {
                                state.turn_scored_coords.push((actor, coord));
                            }
                        }
                        state.phase = GamePhase::ResolvePower {
                            pending: PendingPowerContext {
                                power: Power::Stealth,
                                source_key: PowerSourceKey::Played(1),
                                chain_sources: vec![PowerSourceKey::Played(1)],
                                chain_powers_mask: Power::Stealth.bit(),
                                greed_depth: 0,
                            },
                            is_greed_bonus: false,
                        };
                        let actions = get_legal_actions(&state, 64);
                        let stealth_actions: Vec<GameAction> = actions
                            .into_iter()
                            .filter(|a| matches!(a, GameAction::PowerStealth { .. }))
                            .collect();
                        if stealth_actions.is_empty() {
                            continue;
                        }
                        let encoded = encode_actions(&state, &stealth_actions);
                        // Compare against ground-truth `apply_action` by disabling fast-path via `sudden_death = true`?
                        // Better: directly verify `a[49]` score delta and `a[50]` outlook delta against `apply_action`!
                        let eff_target = state.effective_target_points().max(1) as f32;
                        let score_before = state.players[actor as usize].score;
                        let ex_before = state.players[actor as usize].explorer.expect("explorer");
                        let steps = labyrinth_rules::types::STEPS_PER_MOVE + state.bonus_move_steps;
                        let (out_before, rw_before) =
                            labyrinth_ai_outlook_ref(&state, actor, ex_before, steps);
                        for (act, feat) in stealth_actions.iter().zip(encoded.iter()) {
                            let next = apply_action(&state, *act).expect("stealth legal");
                            let expected_delta =
                                ((next.players[actor as usize].score - score_before) as f32
                                    / eff_target)
                                    .clamp(-1.0, 1.0);
                            assert!(
                                (feat[49] - expected_delta).abs() < 1e-5,
                                "PowerStealth a[49] mismatch ({turn_order:?}, {stealth_scoring:?}, {fresh_hex_mode:?}): got {} vs expected {}",
                                feat[49],
                                expected_delta
                            );
                            if !matches!(next.phase, GamePhase::GameOver { .. })
                                && let Some(ex_after) = next.players[actor as usize].explorer
                            {
                                let (out_after, rw_after) =
                                    labyrinth_ai_outlook_ref(&next, actor, ex_after, steps);
                                let exp_out = ((out_after - out_before) / 5.0).clamp(-1.5, 1.5);
                                let exp_rw =
                                    ((rw_after as f32 - rw_before as f32) / 5.0).clamp(-1.0, 1.0);
                                assert!(
                                    (feat[50] - exp_out).abs() < 1e-4,
                                    "PowerStealth a[50] mismatch ({turn_order:?}, {stealth_scoring:?}, {fresh_hex_mode:?}): got {} vs expected {}",
                                    feat[50],
                                    exp_out
                                );
                                assert!(
                                    (feat[51] - exp_rw).abs() < 1e-4,
                                    "PowerStealth a[51] mismatch ({turn_order:?}, {stealth_scoring:?}, {fresh_hex_mode:?}): got {} vs expected {}",
                                    feat[51],
                                    exp_rw
                                );
                            }
                            checked_actions += 1;
                        }
                    }
                    assert!(
                        checked_actions >= 10,
                        "expected >= 10 verified stealth actions for ({turn_order:?}, {stealth_scoring:?}, {fresh_hex_mode:?}), got {checked_actions}"
                    );
                }
            }
        }
    }

    fn labyrinth_ai_outlook_ref(
        state: &GameState,
        actor: PlayerId,
        ex: ExplorerState,
        steps: u8,
    ) -> (f32, u8) {
        evaluate_move_outlook_and_runway_with_overlay2(
            state,
            actor,
            ex,
            steps,
            true,
            2,
            BoardOverlay2::None,
            None,
            None,
        )
    }
}
