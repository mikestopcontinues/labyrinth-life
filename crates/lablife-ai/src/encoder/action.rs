use super::{
    is_effective_sabotage, is_power_sanctuary, power_semantic_tags_for_ruleset, EncodedContext,
    ACTION_DIM,
};
use crate::heuristic::{
    count_board_goal_matches, count_board_matches_for_card, evaluate_hijack_command_outlook,
    evaluate_move_outlook, evaluate_move_outlook_and_runway_with_overlay2,
    evaluate_move_outlook_and_runway_with_overlay2_memo, measure_safe_runway, OutlookMemo,
};
use lablife_core::TileType;
use lablife_rules::engine::{
    active_goal_power_mask, apply_action, board_has_k_disjoint_open_frontier_pairs,
    has_any_placement_for_hand, is_coord_perimeter_shielded, is_player_sabotage_protected,
    is_player_warded, shares_power_with_goal,
};
use lablife_rules::graph::{
    card_outer_portal_mask, get_stealth_shortcuts, BoardOverlay2, BoardOverlayEntry,
    StealthDestination,
};
use lablife_rules::hex::{
    hex_distance, neighbor_coord, world_to_local_edge, ALL_EDGES, INFINITE_PLAYMAT_RADIUS,
};
use lablife_rules::types::{
    AvatarAbility, BoardModifyScope, CommandMode, DeadlockMode, DevianceMode, ExhaustionResume,
    ExplorerState, Facing, FreshHexMode, GameAction, GamePhase, GameState, GoalSwapMode, HexCoord,
    KnowHowMode, LuckMode, OverdriveMode, PlayerId, Power, SanctuaryMode, StealthScoring,
    TurnOrderChoice, TurnOrderMode,
};

#[inline]
fn action_kind_index(action: GameAction) -> usize {
    match action {
        GameAction::SetupGoal { .. } => 0,
        GameAction::SetupPlace { .. } => 1,
        GameAction::SetupExplorer { .. } => 2,
        GameAction::StepMove { .. } => 3,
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
    card_id: lablife_core::CardId,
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

pub(super) fn encode_actions_with_ctx(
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
    let steps = lablife_rules::STEPS_PER_MOVE;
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
                let flipped = lablife_rules::types::ExplorerState {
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
            || rs.chapters_mode != lablife_rules::types::ChaptersMode::Off
            || rs.side_hustle_mode != lablife_rules::types::SideHustleMode::Off;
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
                let coord_slot_opt = lablife_rules::types::board_grid_slot(coord);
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

