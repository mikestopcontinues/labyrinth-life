use super::{ACTION_DIM, EncodedContext, is_power_sanctuary};
use crate::heuristic::{evaluate_move_outlook, evaluate_move_outlook_and_runway_with_overlay2};
use lablife_core::CardId;
use lablife_rules::engine::{
    active_goal_power_mask, apply_action, get_legal_actions, is_player_sabotage_protected,
    is_teammate, legal_faith_choices, power_is_live, shares_power_with_goal,
};
use lablife_rules::graph::{BoardOverlay2, card_outer_portal_mask, rotate_portal_mask};
use lablife_rules::hex::hex_distance;
use lablife_rules::types::{
    ChaptersMode, CreativityMode, Facing, GameAction, GamePhase, GameState, HexCoord, LuckMode,
    MarketMode, PendingPowerContext, PlayerId, Power, PowerSourceKey, STEPS_PER_MOVE,
    TwoPlayerMode,
};

#[inline]
pub(super) fn action_kind_index(action: GameAction) -> usize {
    match action {
        GameAction::SetupGoal { .. } => 0,
        GameAction::SetupPlace { .. } => 1,
        GameAction::SetupExplorer { .. } => 2,
        GameAction::StepMove { .. } => 3,
        GameAction::PlayCard { .. } => 4,
        GameAction::ChoosePower { .. } => 5,
        GameAction::PowerFizzle
        | GameAction::DeclinePower
        | GameAction::ChooseExhaustion { .. } => 6,
        GameAction::PowerCuriosity { .. } => 7,
        GameAction::PowerCharm { .. } => 8,
        GameAction::PowerGusto => 9,
        GameAction::PowerCommand { .. } => 10,
        GameAction::PowerStealth { .. } => 11,
        GameAction::PowerLogic { .. } => 12,
        GameAction::PowerBrawn { .. } => 13,
        GameAction::PowerDeviance { .. } => 14,
        GameAction::PowerCreativity { .. } | GameAction::PowerCreativityMarket { .. } => 15,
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
        GameAction::PowerSanctuary {
            protect_perimeter: false,
        } => 24,
        GameAction::PowerSanctuary {
            protect_perimeter: true,
        } => 25,
        GameAction::DiscardHandCard { .. } | GameAction::DraftMarketCard { .. } => 26,
        GameAction::ChooseVoidGoal { .. } => 27,
    }
}

pub(super) fn extract_action_meta(
    state: &GameState,
    action: GameAction,
    my_coord: Option<HexCoord>,
    t1_opt: Option<PlayerId>,
    my_goal: Option<CardId>,
) -> (
    Option<CardId>,
    Option<Power>,
    Option<HexCoord>,
    f32,
    Option<PlayerId>,
) {
    match action {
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
        } => (
            Some(card_id),
            None,
            Some(coord),
            (rotation as f32) / 5.0,
            None,
        ),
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
        GameAction::PowerCreativityMarket { market_card_id, .. } => (
            Some(market_card_id),
            Some(Power::Creativity),
            None,
            0.5,
            None,
        ),
        GameAction::DraftMarketCard { card_id } => (
            card_id,
            None,
            None,
            if card_id.is_some() { 1.0 } else { -1.0 },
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
            if Some(target_player_id) == t1_opt {
                1.0
            } else {
                0.0
            },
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
        } => (
            Some(new_goal_card_id),
            Some(Power::Philosophy),
            None,
            0.0,
            None,
        ),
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
            my_goal,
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
    }
}

/// Tightened CPU fast-path guard (Bug #4 fix): only disable zero-clone board/power overlays when
/// a Wave-A/B turn-end hook can actually fire on THIS turn (recovering 2-3x CPU throughput).
#[inline]
pub(super) fn has_imminent_turn_end_hook(state: &GameState) -> bool {
    if state.paused_move.is_some() || state.side_hustle_followup.is_some() {
        return true;
    }
    let next_idx = (state.active_player_index as usize + 1) % state.players.len();
    if state.final_round_triggered && next_idx == 0 {
        return true;
    }
    let rs = &state.ruleset;
    if rs.chapters_mode != ChaptersMode::Off {
        if state.pending_chapter_pivots != 0 {
            return true;
        }
        let eff_target = state.effective_target_points();
        let ctarget =
            if state.is_twin_explorers && rs.two_player_mode == TwoPlayerMode::TwinExplorersSum {
                (eff_target + 1) / 2
            } else {
                eff_target
            };
        let (thresholds, n_thresh) = rs.chapters_mode.thresholds(ctarget);
        let aid = state.active_player_index;
        let me = &state.players[aid as usize];
        let team_score = lablife_rules::engine::effective_team_score(state, aid);
        if n_thresh > 0
            && team_score < eff_target
            && me.score < eff_target
            && me.chapters_completed < n_thresh
            && me.score >= thresholds[me.chapters_completed as usize]
        {
            return true;
        }
    }
    false
}

/// Upgraded `PlayCard` power preview fixing `Power::Faith` fizzle blindness (Bug #3):
/// checks true `legal_faith_choices` liveness (including `NoRepeatPower` self-Faith and
/// `FaithMode::TableGoalFallback`), `CreativityMode::BoardOrMarket`, and `TwinExplorers` teammates.
#[inline]
pub(super) fn preview_playcard_powers(
    state: &GameState,
    actor_id: PlayerId,
    card_id: CardId,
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
                    !is_teammate(state, o.id, actor_id)
                        && o.explorer.is_some()
                        && !is_player_sabotage_protected(state, o.id)
                }),
                Power::Gusto | Power::Curiosity | Power::Stealth | Power::Wit => {
                    me.explorer.is_some()
                }
                Power::Philosophy | Power::Lust => hand_len_after > 0,
                Power::Creativity => {
                    hand_len_after > 0
                        && (board_len_after > state.players.len()
                            || (rs.creativity_mode == CreativityMode::BoardOrMarket
                                && !state.market_cards.is_empty()))
                }
                Power::Faith => {
                    let src = PowerSourceKey::Played(card_id);
                    let pending = PendingPowerContext {
                        power: Power::Faith,
                        source_key: src,
                        chain_sources: vec![src],
                        chain_powers_mask: Power::Faith.bit(),
                        greed_depth: 0,
                    };
                    !legal_faith_choices(state, &pending).is_empty()
                }
                Power::Logic | Power::Brawn | Power::KnowHow => {
                    board_len_after > state.players.len()
                }
                Power::Deviance => board_len_after > state.players.len() + 1,
                Power::Greed => {
                    let allows_reshuffle = matches!(
                        rs.deck_exhaustion_mode,
                        lablife_rules::types::DeckExhaustionMode::ReshuffleDiscard
                            | lablife_rules::types::DeckExhaustionMode::ReshuffleThenSuddenDeath
                    );
                    hand_len_after > 0
                        || !state.draw_pile.is_empty()
                        || (!state.sudden_death
                            && allows_reshuffle
                            && !state.discard_pile.is_empty())
                        || (!state.sudden_death
                            && rs.market_mode != MarketMode::BlindDeck
                            && !state.market_cards.is_empty())
                        || (rs.deck_exhaustion_mode
                            == lablife_rules::types::DeckExhaustionMode::SuddenDeathOrArmageddon
                            && !state.sudden_death)
                }
                Power::Luck => match rs.luck_mode {
                    LuckMode::Sanctuary => true,
                    LuckMode::DiscardAndDraw => {
                        hand_len_after > 0
                            || !state.draw_pile.is_empty()
                            || !state.discard_pile.is_empty()
                            || !state.sudden_death
                    }
                    LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 | LuckMode::TopDeckPower => {
                        let allows_reshuffle = matches!(
                            rs.deck_exhaustion_mode,
                            lablife_rules::types::DeckExhaustionMode::ReshuffleDiscard
                                | lablife_rules::types::DeckExhaustionMode::ReshuffleThenSuddenDeath
                        );
                        !state.draw_pile.is_empty()
                            || (!state.sudden_death
                                && allows_reshuffle
                                && !state.discard_pile.is_empty())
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
    [
        live_cnt / 2.0,
        move_or_reorient,
        sabotage_live,
        greed_or_fizzle,
    ]
}

fn market_card_signals(
    state: &GameState,
    actor_id: PlayerId,
    ctx: &EncodedContext,
    cid: CardId,
    exclude_hand_card: Option<CardId>,
) -> (f32, f32, f32, f32) {
    let me = &state.players[actor_id as usize];
    let card = state.card(cid);
    let self_match = if shares_power_with_goal(state, me, cid) {
        1.0
    } else {
        0.0
    };
    let mut hate_w = 0.0f32;
    let cmask = card.power_mask();
    for p in &state.players {
        if is_teammate(state, p.id, actor_id) {
            continue;
        }
        if (active_goal_power_mask(state, p) & cmask) != 0 {
            hate_w += ctx.opp_weights[p.id as usize];
        }
    }
    let hate_val = (hate_w * ctx.inv_opp_w).clamp(0.0, 1.0);
    let mut hand_pmask = 0u16;
    let mut skipped = false;
    for &hc in &me.hand {
        if !skipped && exclude_hand_card == Some(hc) {
            skipped = true;
            continue;
        }
        hand_pmask |= state.card(hc).power_mask();
    }
    let new_powers = (cmask & !hand_pmask).count_ones() as f32;
    let diversity = (new_powers * 0.5).clamp(0.0, 1.0);
    let exits = card.tiles.iter().filter(|t| t.has_outer_portal()).count() as f32 / 6.0;
    (self_match, hate_val, diversity, exits)
}

fn check_choose_power_is_live(state: &GameState, power: Power) -> bool {
    let GamePhase::ChoosePower {
        played_card_id,
        greed_depth,
        luck_chain,
        ..
    } = &state.phase
    else {
        return true;
    };
    let src = if luck_chain.is_some() {
        PowerSourceKey::Luck(*played_card_id)
    } else {
        PowerSourceKey::Played(*played_card_id)
    };
    let (chain_sources, chain_powers_mask) = match luck_chain {
        Some(lc) => {
            let mut cs = lc.chain_sources.clone();
            cs.push(src);
            (cs, lc.chain_powers_mask | power.bit())
        }
        None => (vec![src], power.bit()),
    };
    let pending = PendingPowerContext {
        power,
        source_key: src,
        chain_sources,
        chain_powers_mask,
        greed_depth: *greed_depth,
    };
    power_is_live(state, &pending)
}

/// Fills the 16 new `v12` action slots (`a[112..128]`), all strictly `0.0` on widened `v11`
/// weights for zero-shift warm-start while giving `v12` rich Market, Mid-Stride, Portal, and
/// `ChoosePower` liveness signals at zero extra Metal GEMM FLOPs (`ACT_K_PAD = 128`).
pub(super) fn fill_extended_action_features(
    state: &GameState,
    action: GameAction,
    actor_id: PlayerId,
    ctx: &EncodedContext,
    a: &mut [f32; ACTION_DIM],
) {
    // 1. OpenMarket Draft & Creativity-Market features (112..117)
    if let GameAction::DraftMarketCard { card_id } = action {
        if let Some(cid) = card_id {
            a[112] = 1.0;
            let (sm, hv, div, ex) = market_card_signals(state, actor_id, ctx, cid, None);
            a[113] = sm;
            a[114] = hv;
            a[115] = div;
            a[116] = ex;
        } else {
            a[112] = -1.0;
        }
    } else if let GameAction::PowerCreativityMarket {
        hand_card_id,
        market_card_id,
    } = action
    {
        let (out_sm, out_hv, _, _) =
            market_card_signals(state, actor_id, ctx, hand_card_id, Some(hand_card_id));
        let (sm, hv, div, ex) =
            market_card_signals(state, actor_id, ctx, market_card_id, Some(hand_card_id));
        // Negative when giving away own Goal match or feeding opponent's Goal to the Open Market!
        a[112] = (-0.6 * out_sm - 0.4 * out_hv).clamp(-1.0, 1.0);
        a[113] = sm;
        a[114] = hv;
        a[115] = div;
        a[116] = ex;
        a[127] = 1.0;
    }

    // 2. Dedicated `PauseMoveToPlay` flag + remaining steps + 1-ply outlook delta (117..120)
    if matches!(action, GameAction::PauseMoveToPlay)
        && let GamePhase::Move(mv) = &state.phase
    {
        a[117] = 1.0;
        a[118] = f32::from(mv.steps_remaining) / f32::from(STEPS_PER_MOVE);
        if let Some(ex) = state.players[actor_id as usize].explorer {
            let base_out = evaluate_move_outlook(state, actor_id, ex, mv.steps_remaining, true, 2);
            if let Ok(paused_state) = apply_action(state, GameAction::PauseMoveToPlay) {
                let mut best_out = base_out;
                let play_acts = get_legal_actions(&paused_state, 18);
                for pa in play_acts {
                    if let GameAction::PlayCard { coord, .. } = pa
                        && hex_distance(coord, ex.pos.coord) <= 2
                        && let Ok(after_play) = apply_action(&paused_state, pa)
                    {
                        let (out_after, _) = evaluate_move_outlook_and_runway_with_overlay2(
                            &after_play,
                            actor_id,
                            ex,
                            mv.steps_remaining,
                            true,
                            2,
                            BoardOverlay2::None,
                            None,
                            None,
                        );
                        if out_after > best_out {
                            best_out = out_after;
                        }
                    }
                }
                a[119] = ((best_out - base_out) / 5.0).clamp(-1.0, 1.5);
            }
        }
    }

    // 3. Rotated 6-edge world-portal bits (120..126) for card placement / rotation actions
    let portal_spec: Option<(CardId, u8)> =
        if let GameAction::PlayCard {
            card_id, rotation, ..
        }
        | GameAction::SetupPlace {
            card_id, rotation, ..
        }
        | GameAction::PowerCreativity {
            hand_card_id: card_id,
            rotation,
            ..
        } = action
        {
            Some((card_id, rotation))
        } else if let GameAction::PowerLogic { coord, rotation } = action {
            state.board.get(&coord).map(|p| (p.card_id, rotation))
        } else if let GameAction::PowerBrawn { from, rotation, .. } = action {
            state.board.get(&from).map(|p| (p.card_id, rotation))
        } else {
            None
        };
    if let Some((cid, rot)) = portal_spec {
        let world_mask = rotate_portal_mask(card_outer_portal_mask(&state.cards, cid), rot);
        for e in 0..6usize {
            if (world_mask & (1u8 << e)) != 0 {
                a[120 + e] = 1.0;
            }
        }
    }

    // 4. `ChoosePower` / `DeclinePower` true liveness + spatial context (126..128)
    if let GameAction::ChoosePower { power } = action {
        let live = check_choose_power_is_live(state, power);
        a[126] = if live { 1.0 } else { -1.0 };
        if let GamePhase::ChoosePower { played_card_id, .. } = &state.phase
            && let Some(my_ex) = state.players[actor_id as usize].explorer
            && let Some(placed) = state.board.values().find(|p| p.card_id == *played_card_id)
        {
            let d = hex_distance(placed.coord, my_ex.pos.coord);
            a[127] = 1.0 / (1.0 + d as f32);
        }
    } else if matches!(action, GameAction::DeclinePower)
        && let GamePhase::ChoosePower { played_card_id, .. } = &state.phase
    {
        let ps = state.card(*played_card_id).powers;
        let any_live =
            check_choose_power_is_live(state, ps[0]) || check_choose_power_is_live(state, ps[1]);
        a[126] = if any_live { -0.5 } else { 1.0 };
    }
}
