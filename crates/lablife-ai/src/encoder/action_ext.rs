use super::{ACTION_DIM, EncodedContext, is_power_sanctuary};
use lablife_core::CardId;
use lablife_rules::engine::{
    active_goal_power_mask, is_player_sabotage_protected, power_is_live, shares_power_with_goal,
};
use lablife_rules::graph::{card_outer_portal_mask, rotate_portal_mask};
use lablife_rules::hex::hex_distance;
use lablife_rules::types::{
    DefenseSlot, Facing, GameAction, GamePhase, GameState, HexCoord, PendingPowerContext,
    PhilosophyMode, PlayerId, Power, PowerSourceKey, SanctuaryTarget,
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
        GameAction::PowerFizzle | GameAction::DeclinePower => 6,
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
        GameAction::PowerPhilosophy
        | GameAction::SelectSwappedGoal { .. }
        | GameAction::PickGoalFromHand { .. }
        | GameAction::GreedReinventGoal { .. } => 18,
        GameAction::PowerFaith { .. } => 19,
        GameAction::PowerWit { .. } => 20,
        GameAction::PowerGreed | GameAction::PowerLust { .. } => 21,
        GameAction::ChooseTurnOrder { .. } | GameAction::CharmSwapCards { .. } => 22,
        GameAction::PowerSanctuary {
            target: SanctuaryTarget::Card(_),
            ..
        } => 23,
        GameAction::PowerSanctuary {
            target: SanctuaryTarget::None,
            ..
        } => 24,
        GameAction::PowerSanctuary {
            target: SanctuaryTarget::Perimeter,
            ..
        } => 25,
        GameAction::DiscardHandCard { .. } => 26,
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
            match facing {
                Some(Facing::Out) => 1.0,
                Some(Facing::In) => 0.0,
                None => 0.5,
            },
            Some(target_player_id),
        ),
        GameAction::CharmSwapCards { target_card_id, .. } => {
            let tgt_pid = match state.phase {
                GamePhase::CharmSwap {
                    target_player_id, ..
                } => Some(target_player_id),
                GamePhase::SetupGoal { .. }
                | GamePhase::SetupPlace { .. }
                | GamePhase::SetupExplorer { .. }
                | GamePhase::ChooseTurnOrder
                | GamePhase::Move(_)
                | GamePhase::ChooseVoidGoal { .. }
                | GamePhase::SelectSwappedGoal { .. }
                | GamePhase::PickGoalFromHand { .. }
                | GamePhase::PlayCard { .. }
                | GamePhase::ChoosePower { .. }
                | GamePhase::ResolvePower { .. }
                | GamePhase::TrimHand { .. }
                | GamePhase::GameOver { .. } => None,
            };
            (
                target_card_id,
                Some(Power::Charm),
                tgt_pid.and_then(|id| state.players[id as usize].explorer.map(|e| e.pos.coord)),
                if target_card_id.is_some() { 1.0 } else { 0.0 },
                tgt_pid,
            )
        }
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
        GameAction::PowerPhilosophy => (None, Some(Power::Philosophy), None, 0.0, None),
        GameAction::SelectSwappedGoal { card_id }
        | GameAction::PickGoalFromHand { card_id }
        | GameAction::GreedReinventGoal { card_id } => {
            (Some(card_id), Some(Power::Philosophy), None, 0.0, None)
        }
        GameAction::PowerCuriosity { facing } => (
            None,
            Some(Power::Curiosity),
            my_coord,
            if facing == Facing::Out { 1.0 } else { 0.0 },
            None,
        ),
        GameAction::PowerGusto => (None, Some(Power::Gusto), my_coord, 0.0, None),
        GameAction::PowerGreed => (None, Some(Power::Greed), None, 0.0, None),
        GameAction::PowerSanctuary {
            protect_self,
            target,
        } => match target {
            SanctuaryTarget::Card(cid) => {
                let c_coord = state
                    .board
                    .values()
                    .find(|p| p.card_id == cid)
                    .map(|p| p.coord);
                (
                    Some(cid),
                    None,
                    c_coord,
                    if protect_self { 1.0 } else { 0.5 },
                    None,
                )
            }
            SanctuaryTarget::Perimeter => (None, None, my_coord, 1.0, None),
            SanctuaryTarget::None => (None, None, my_coord, 0.0, None),
        },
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
        | GameAction::StepMove { .. }
        | GameAction::PowerFizzle => (None, None, None, 0.0, None),
    }
}

#[inline]
pub(super) fn has_imminent_turn_end_hook(state: &GameState) -> bool {
    if state.side_hustle_followup.is_some() {
        return true;
    }
    let rs = &state.ruleset;
    if rs.chapters != lablife_rules::types::ChaptersMode::Off {
        if state.pending_chapter_pivots != 0 {
            return true;
        }
        let eff_target = state.effective_target_points();
        let (thresholds, n_thresh) = rs.chapters.thresholds(eff_target);
        let aid = state.active_player_index;
        let me = &state.players[aid as usize];
        if n_thresh > 0
            && me.score < eff_target
            && me.chapters_completed < n_thresh
            && me.score >= thresholds[me.chapters_completed as usize]
        {
            return true;
        }
    }
    false
}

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
        let is_sanctuary = is_power_sanctuary(p, rs);
        let live = if is_sanctuary {
            !matches!(
                rs.sanctuary_scope(),
                Some(lablife_rules::types::SanctuaryScope::CardOnly)
            ) || state
                .board
                .values()
                .any(|pl| !lablife_rules::engine::is_card_id_shielded(state, pl.card_id))
        } else {
            match p {
                Power::Charm => state.players.iter().any(|o| {
                    o.id != actor_id
                        && !is_player_sabotage_protected(state, o.id)
                        && if rs.charm == lablife_rules::types::CharmMode::PeekAndSwap {
                            !o.hand.is_empty()
                        } else {
                            o.explorer.is_some()
                        }
                }),
                Power::Command => state.players.iter().any(|o| {
                    o.id != actor_id
                        && o.explorer.is_some()
                        && !is_player_sabotage_protected(state, o.id)
                }),
                Power::Gusto | Power::Curiosity | Power::Stealth | Power::Wit => {
                    me.explorer.is_some()
                }
                Power::Lust => hand_len_after > 0,
                Power::Creativity => hand_len_after > 0 && board_len_after > state.players.len(),
                Power::Faith => me
                    .goal_card_id
                    .is_some_and(|gid| state.card(gid).powers.iter().any(|&gp| gp != Power::Faith)),
                Power::Logic | Power::Brawn | Power::KnowHow => {
                    board_len_after > state.players.len()
                }
                Power::Deviance => board_len_after > state.players.len() + 1,
                Power::Greed => {
                    hand_len_after > 0
                        || !state.draw_pile.is_empty()
                        || !state.discard_pile.is_empty()
                }
                Power::Philosophy => match rs.philosophy_mode() {
                    None => true,
                    Some(PhilosophyMode::KeepGoalHand) => hand_len_after > 0,
                    Some(PhilosophyMode::DiscardDraw1Hand) => {
                        !state.draw_pile.is_empty()
                            || !state.discard_pile.is_empty()
                            || me.goal_card_id.is_some()
                    }
                    Some(PhilosophyMode::DiscardBlindTop | PhilosophyMode::DiscardDraw2Pick1) => {
                        !state.draw_pile.is_empty() || !state.discard_pile.is_empty()
                    }
                },
                Power::Luck => match rs.defense {
                    DefenseSlot::Luck { .. } => true,
                    DefenseSlot::None { .. }
                    | DefenseSlot::KnowHow { .. }
                    | DefenseSlot::Philosophy { .. } => {
                        hand_len_after > 0
                            || !state.draw_pile.is_empty()
                            || !state.discard_pile.is_empty()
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

fn check_choose_power_is_live(state: &GameState, power: Power) -> bool {
    let GamePhase::ChoosePower {
        played_card_id,
        greed_depth,
        side_hustle_chain,
        ..
    } = &state.phase
    else {
        return true;
    };
    let src = PowerSourceKey::Played(*played_card_id);
    let (chain_sources, chain_powers_mask) = match side_hustle_chain {
        Some(sh) => {
            let mut cs = sh.chain_sources.clone();
            cs.push(src);
            (cs, sh.chain_powers_mask | power.bit())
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

/// Fills extended `v13` action features (`a[112..128]`):
/// - `112`: `PickGoalFromHand` indicator
/// - `113..117`: `CharmSwapCards` own/target card match vs own/target Goal
/// - `117`: `PowerStealth` same-card flag
/// - `118`: `PowerStealth` cross-card teleport/shortcut flag
/// - `119`: Card Sanctuary protects a card matching own OR top-threat Goal
/// - `120..126`: rotated 6-edge world-portal bits
/// - `126..128`: `ChoosePower` / `DeclinePower` true liveness + spatial proximity
pub(super) fn fill_extended_action_features(
    state: &GameState,
    action: GameAction,
    actor_id: PlayerId,
    ctx: &EncodedContext,
    my_coord: Option<HexCoord>,
    a: &mut [f32; ACTION_DIM],
) {
    let me = &state.players[actor_id as usize];
    match action {
        GameAction::PickGoalFromHand { .. } => {
            a[112] = 1.0;
        }
        GameAction::CharmSwapCards {
            own_card_id: Some(own_cid),
            target_card_id: Some(tgt_cid),
        } => {
            a[113] = f32::from(shares_power_with_goal(state, me, own_cid));
            a[114] = f32::from(shares_power_with_goal(state, me, tgt_cid));
            if let GamePhase::CharmSwap {
                target_player_id, ..
            } = state.phase
            {
                let tp = &state.players[target_player_id as usize];
                a[115] = f32::from(shares_power_with_goal(state, tp, own_cid));
                a[116] = f32::from(shares_power_with_goal(state, tp, tgt_cid));
            }
        }
        GameAction::PowerStealth { dest, .. } => {
            if let Some(mc) = my_coord {
                if dest.coord == mc {
                    a[117] = 1.0;
                } else {
                    a[118] = 1.0;
                }
            }
        }
        GameAction::PowerSanctuary {
            target: SanctuaryTarget::Card(cid),
            ..
        } => {
            let my_m = shares_power_with_goal(state, me, cid);
            let t1_m = ctx.t1_opt.is_some_and(|tid| {
                (active_goal_power_mask(state, &state.players[tid as usize])
                    & state.card(cid).power_mask())
                    != 0
            });
            a[119] = if my_m || t1_m { 1.0 } else { 0.0 };
        }
        GameAction::SetupGoal { .. }
        | GameAction::SetupPlace { .. }
        | GameAction::SetupExplorer { .. }
        | GameAction::ChooseTurnOrder { .. }
        | GameAction::StepMove { .. }
        | GameAction::ChooseVoidGoal { .. }
        | GameAction::SelectSwappedGoal { .. }
        | GameAction::PlayCard { .. }
        | GameAction::GreedReinventGoal { .. }
        | GameAction::ChoosePower { .. }
        | GameAction::DeclinePower
        | GameAction::PowerFizzle
        | GameAction::PowerCuriosity { .. }
        | GameAction::PowerCharm { .. }
        | GameAction::CharmSwapCards { .. }
        | GameAction::PowerGusto
        | GameAction::PowerCommand { .. }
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
        | GameAction::DiscardHandCard { .. } => {}
    }

    let portal_spec: Option<(CardId, u8)> = match action {
        GameAction::PlayCard {
            card_id, rotation, ..
        }
        | GameAction::SetupPlace {
            card_id, rotation, ..
        }
        | GameAction::PowerCreativity {
            hand_card_id: card_id,
            rotation,
            ..
        } => Some((card_id, rotation)),
        GameAction::PowerLogic { coord, rotation } => {
            state.board.get(&coord).map(|p| (p.card_id, rotation))
        }
        GameAction::PowerBrawn { from, rotation, .. } => {
            state.board.get(&from).map(|p| (p.card_id, rotation))
        }
        GameAction::SetupGoal { .. }
        | GameAction::SetupExplorer { .. }
        | GameAction::ChooseTurnOrder { .. }
        | GameAction::StepMove { .. }
        | GameAction::ChooseVoidGoal { .. }
        | GameAction::SelectSwappedGoal { .. }
        | GameAction::PickGoalFromHand { .. }
        | GameAction::GreedReinventGoal { .. }
        | GameAction::ChoosePower { .. }
        | GameAction::DeclinePower
        | GameAction::PowerFizzle
        | GameAction::PowerCuriosity { .. }
        | GameAction::PowerCharm { .. }
        | GameAction::CharmSwapCards { .. }
        | GameAction::PowerGusto
        | GameAction::PowerCommand { .. }
        | GameAction::PowerStealth { .. }
        | GameAction::PowerDeviance { .. }
        | GameAction::PowerKnowHow { .. }
        | GameAction::PowerSanctuary { .. }
        | GameAction::PowerLuck
        | GameAction::PowerPhilosophy
        | GameAction::PowerFaith { .. }
        | GameAction::PowerWit { .. }
        | GameAction::PowerGreed
        | GameAction::PowerLust { .. }
        | GameAction::DiscardHandCard { .. } => None,
    };
    if let Some((cid, rot)) = portal_spec {
        let world_mask = rotate_portal_mask(card_outer_portal_mask(&state.cards, cid), rot);
        for e in 0..6usize {
            if (world_mask & (1u8 << e)) != 0 {
                a[120 + e] = 1.0;
            }
        }
    }

    if let GameAction::ChoosePower { power } = action {
        let live = check_choose_power_is_live(state, power);
        a[126] = if live { 1.0 } else { -1.0 };
        if let GamePhase::ChoosePower { played_card_id, .. } = &state.phase
            && let Some(my_ex) = me.explorer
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
