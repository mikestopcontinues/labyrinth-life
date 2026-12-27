use super::actions::{
    can_chain_into_power, get_legal_power_actions, has_any_placement_for_hand,
    is_maze_sealed_deadlock,
};
use super::scoring::{
    adjust_score, check_victory_after_score, draw_card_for_active_or_exhaust, end_in_draw,
    ensure_draw_pile_for_luck, finish_or_trim_hand, reshuffle_discard_if_needed,
};
use super::{
    active_goal_power_mask, get_inhabited_coords, is_coord_in_scope, is_coord_perimeter_shielded,
    is_player_sabotage_protected, is_player_warded, place_card_in_board, remove_card_from_board,
    shares_power_with_goal, update_max_board,
};
use crate::graph::{
    get_candidate_placement_coords, get_stealth_shortcuts, is_board_connectivity_valid,
};
use crate::types::{
    ActiveMoveContext, AfterMove, DevianceMode, EngineError, ExhaustionResume, STEPS_PER_MOVE,
    ExplorerState, GameAction, GameOverReason, GamePhase, GameState, HexCoord, KnowHowMode,
    LuckMode, PendingPowerContext, Power, PowerSourceKey, SanctuaryMode, StealthScoring,
};

pub(super) fn enter_greed_play(state: &mut GameState, greed_depth: u8) {
    let active_idx = state.active_player_index as usize;
    if !state.players[active_idx].hand.is_empty() {
        let hand = state.players[active_idx].hand.clone();
        if has_any_placement_for_hand(state, &hand) || state.ruleset.greed_reinvention {
            state.phase = GamePhase::PlayCard {
                is_greed_bonus: true,
                greed_depth,
            };
            return;
        }
        if is_maze_sealed_deadlock(state) {
            end_in_draw(state, GameOverReason::DeadlockTie);
            return;
        }
    }
    state.pending_hand_trim = true;
    if state.turn_moved {
        finish_or_trim_hand(state, ExhaustionResume::EndTurn);
    } else {
        finish_or_trim_hand(state, ExhaustionResume::AfterPlayMove);
    }
}

pub(super) fn finish_after_power_no_draw(state: &mut GameState) {
    let needs_post_play_move = state.paused_move.is_some()
        || (!state.turn_moved
            && state.ruleset.turn_order_mode != crate::types::TurnOrderMode::MoveThenPlay);
    if needs_post_play_move {
        finish_or_trim_hand(state, ExhaustionResume::AfterPlayMove);
    } else {
        finish_or_trim_hand(state, ExhaustionResume::EndTurn);
    }
}

pub(super) fn finish_after_power(state: &mut GameState, is_greed_bonus: bool) {
    let needs_post_play_move = state.paused_move.is_some()
        || (!state.turn_moved
            && state.ruleset.turn_order_mode != crate::types::TurnOrderMode::MoveThenPlay);
    if is_greed_bonus {
        if needs_post_play_move {
            finish_or_trim_hand(state, ExhaustionResume::AfterPlayMove);
        } else {
            finish_or_trim_hand(state, ExhaustionResume::EndTurn);
        }
    } else if needs_post_play_move {
        draw_card_for_active_or_exhaust(state, ExhaustionResume::AfterPlayMove);
    } else {
        draw_card_for_active_or_exhaust(state, ExhaustionResume::EndTurn);
    }
}


fn apply_sanctuary_action(
    state: &mut GameState,
    a_idx: usize,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::PowerSanctuary { protect_perimeter } = action else {
        return Err(EngineError::InvalidAction("expected PowerSanctuary"));
    };
    let n = state.players.len() as u32;
    let until = state.turn + n;
    match state.ruleset.sanctuary_mode {
        SanctuaryMode::SelfOrPerimeter => {
            if protect_perimeter {
                let Some(ex) = state.players[a_idx].explorer else {
                    return Err(EngineError::IllegalTarget(
                        "no explorer for perimeter sanctuary",
                    ));
                };
                state.players[a_idx].perimeter_shield_coord = Some(ex.pos.coord);
                state.players[a_idx].perimeter_shield_until_turn = until;
                state.players[a_idx].perimeter_protects_inhabitants = false;
                state.telemetry.sanctuary_perimeter_uses += 1;
            } else {
                state.players[a_idx].sabotage_immune_until_turn = until;
                state.telemetry.sanctuary_self_uses += 1;
            }
        }
        SanctuaryMode::SelfOnly => {
            if protect_perimeter {
                return Err(EngineError::InvalidAction(
                    "SelfOnly sanctuary cannot protect perimeter",
                ));
            }
            state.players[a_idx].sabotage_immune_until_turn = until;
            state.telemetry.sanctuary_self_uses += 1;
        }
        SanctuaryMode::PerimeterOnly => {
            if !protect_perimeter {
                return Err(EngineError::InvalidAction(
                    "PerimeterOnly sanctuary must protect perimeter",
                ));
            }
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget(
                    "no explorer for perimeter sanctuary",
                ));
            };
            state.players[a_idx].perimeter_shield_coord = Some(ex.pos.coord);
            state.players[a_idx].perimeter_shield_until_turn = until;
            state.players[a_idx].perimeter_protects_inhabitants = false;
            state.telemetry.sanctuary_perimeter_uses += 1;
        }
        SanctuaryMode::SelfAndPerimeter => {
            let has_explorer = state.players[a_idx].explorer.is_some();
            if protect_perimeter != has_explorer {
                return Err(EngineError::InvalidAction(
                    "SelfAndPerimeter protect_perimeter must match explorer presence",
                ));
            }
            state.players[a_idx].sabotage_immune_until_turn = until;
            state.telemetry.sanctuary_self_uses += 1;
            if let Some(ex) = state.players[a_idx].explorer {
                state.players[a_idx].perimeter_shield_coord = Some(ex.pos.coord);
                state.players[a_idx].perimeter_shield_until_turn = until;
                state.players[a_idx].perimeter_protects_inhabitants = false;
                state.telemetry.sanctuary_perimeter_uses += 1;
            }
        }
        SanctuaryMode::PerimeterAndInhabitants => {
            if !protect_perimeter {
                return Err(EngineError::InvalidAction(
                    "PerimeterAndInhabitants sanctuary must protect perimeter",
                ));
            }
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget(
                    "no explorer for perimeter sanctuary",
                ));
            };
            state.players[a_idx].perimeter_shield_coord = Some(ex.pos.coord);
            state.players[a_idx].perimeter_shield_until_turn = until;
            state.players[a_idx].perimeter_protects_inhabitants = true;
            state.telemetry.sanctuary_perimeter_uses += 1;
        }
    }
    finish_after_power(state, is_greed_bonus);
    Ok(())
}

pub(super) fn apply_power_action(
    state: &mut GameState,
    pending: &PendingPowerContext,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    if matches!(action, GameAction::PowerFizzle) {
        let legal = get_legal_power_actions(state, pending, 1);
        let only_fizzle = legal.len() == 1 && matches!(legal[0], GameAction::PowerFizzle);
        if !only_fizzle {
            return Err(EngineError::InvalidAction("power cannot fizzle"));
        }
        state.telemetry.power_fizzles[pending.power.index()] += 1;
        finish_after_power(state, is_greed_bonus);
        return Ok(());
    }

    if state.ruleset.is_power_disabled(pending.power) {
        return Err(EngineError::IllegalTarget("power disabled"));
    }

    let fizzles_before = state.telemetry.power_fizzles[pending.power.index()];
    apply_power_action_inner(state, pending, is_greed_bonus, action)?;

    if state.telemetry.power_fizzles[pending.power.index()] == fizzles_before {
        state.telemetry.total_powers += 1;
        state.telemetry.power_usage[pending.power.index()] += 1;
        if pending.power.is_sabotage() {
            state.telemetry.sabotage_powers += 1;
        }
    }
    Ok(())
}

fn apply_power_action_inner(
    state: &mut GameState,
    pending: &PendingPowerContext,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    let a_idx = state.active_player_index as usize;
    let playmat_radius = state.ruleset.effective_playmat_spec();
    let effective_radius = state.ruleset.effective_board_radius();

    match pending.power {
        Power::Curiosity => {
            let GameAction::PowerCuriosity { facing } = action else {
                return Err(EngineError::InvalidAction("expected PowerCuriosity"));
            };
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget("no explorer"));
            };
            if state.ruleset.reorient_must_flip && facing == ex.facing {
                return Err(EngineError::IllegalTarget("must flip facing"));
            }
            state.players[a_idx].explorer = Some(ExplorerState { pos: ex.pos, facing });
            finish_after_power(state, is_greed_bonus);
            Ok(())
        }
        Power::Charm => {
            let GameAction::PowerCharm {
                target_player_id,
                facing,
            } = action
            else {
                return Err(EngineError::InvalidAction("expected PowerCharm"));
            };
            let t_idx = target_player_id as usize;
            if t_idx >= state.players.len()
                || t_idx == a_idx
                || is_player_sabotage_protected(state, target_player_id)
            {
                return Err(EngineError::IllegalTarget("invalid charm target"));
            }
            let Some(ex) = state.players[t_idx].explorer else {
                return Err(EngineError::IllegalTarget("target has no explorer"));
            };
            if state.ruleset.reorient_must_flip && facing == ex.facing {
                return Err(EngineError::IllegalTarget("charm must flip facing"));
            }
            state.players[t_idx].explorer = Some(ExplorerState { pos: ex.pos, facing });
            let cd = state.ruleset.sabotage_cooldown_turns as u32;
            if cd > 0 {
                let n = state.players.len() as u32;
                state.players[t_idx].sabotage_immune_until_turn = state.turn + cd * n;
            }
            finish_after_power(state, is_greed_bonus);
            Ok(())
        }
        Power::Gusto => {
            if !matches!(action, GameAction::PowerGusto) {
                return Err(EngineError::InvalidAction("expected PowerGusto"));
            }
            if state.players[a_idx].explorer.is_none() {
                return Err(EngineError::IllegalTarget("no explorer"));
            }
            super::scoring::start_move_for_active_steps(
                state,
                STEPS_PER_MOVE,
                AfterMove::FinishPower { is_greed_bonus },
            );
            Ok(())
        }
        Power::Command => {
            let GameAction::PowerCommand { target_player_id } = action else {
                return Err(EngineError::InvalidAction("expected PowerCommand"));
            };
            let t_idx = target_player_id as usize;
            if t_idx >= state.players.len()
                || t_idx == a_idx
                || state.players[t_idx].explorer.is_none()
                || is_player_sabotage_protected(state, target_player_id)
            {
                return Err(EngineError::IllegalTarget("invalid command target"));
            }
            let cd = state.ruleset.sabotage_cooldown_turns as u32;
            if cd > 0 {
                let n = state.players.len() as u32;
                state.players[t_idx].sabotage_immune_until_turn = state.turn + cd * n;
            }
            state.phase = GamePhase::Move(ActiveMoveContext {
                target_player_id,
                controller_player_id: state.active_player_index,
                steps_remaining: state.ruleset.command_steps,
                after_move: AfterMove::FinishPower { is_greed_bonus },
            });
            Ok(())
        }
        Power::Stealth => {
            let GameAction::PowerStealth { dest, facing } = action else {
                return Err(EngineError::InvalidAction("expected PowerStealth"));
            };
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget("no explorer"));
            };
            let shortcuts = get_stealth_shortcuts(
                &state.board,
                &state.cards,
                ex.pos,
                state.ruleset.stealth_allow_revisit_card,
            );
            let Some(sc) = shortcuts.into_iter().find(|s| s.dest == dest) else {
                return Err(EngineError::IllegalTarget("unreachable stealth dest"));
            };
            let scored_coords: Vec<HexCoord> = match state.ruleset.stealth_scoring {
                StealthScoring::AllEntered => sc.entered_coords,
                StealthScoring::DestinationOnly => {
                    if sc.dest.coord == ex.pos.coord {
                        Vec::new()
                    } else {
                        vec![sc.dest.coord]
                    }
                }
            };
            state.players[a_idx].explorer = Some(ExplorerState { pos: dest, facing });
            let match_pts = state.effective_match_points();
            let mismatch_pts = state.ruleset.mismatch_points;
            let allow_neg = state.ruleset.allow_negative_scores;
            let turn = state.turn;
            let warded = is_player_warded(state, state.active_player_index);
            for coord in scored_coords {
                let Some(placed) = state.board.get(&coord) else {
                    continue;
                };
                let cid = placed.card_id;
                let matches = shares_power_with_goal(state, &state.players[a_idx], cid);
                let raw_delta = if matches {
                    if state.ruleset.fresh_hex_mode == crate::types::FreshHexMode::Off {
                        match_pts
                    } else {
                        let key = (state.active_player_index, coord);
                        if state.turn_scored_coords.contains(&key) {
                            state.telemetry.same_turn_rescore_blocked += 1;
                            0
                        } else {
                            state.turn_scored_coords.push(key);
                            match_pts
                        }
                    }
                } else {
                    mismatch_pts
                };
                let delta = if warded && raw_delta < 0 { 0 } else { raw_delta };
                state.turn_raw_score_delta = state.turn_raw_score_delta.saturating_add(delta);
                if delta > 0 {
                    state.turn_scored_positive = true;
                    state.telemetry.self_move_gain_pts += delta as u32;
                }
                adjust_score(&mut state.players[a_idx], delta, turn, allow_neg);
            }
            if !check_victory_after_score(state, state.active_player_index) {
                finish_after_power(state, is_greed_bonus);
            }
            Ok(())
        }
        Power::Logic => {
            let GameAction::PowerLogic { coord, rotation } = action else {
                return Err(EngineError::InvalidAction("expected PowerLogic"));
            };
            let inhabited = get_inhabited_coords(state);
            let Some(placed) = state.board.get(&coord) else {
                return Err(EngineError::IllegalTarget("missing logic card"));
            };
            if inhabited.contains(&coord)
                || is_coord_perimeter_shielded(state, coord)
                || placed.rotation == rotation
                || !is_coord_in_scope(state, coord, state.ruleset.board_modify_scope, &inhabited)
            {
                return Err(EngineError::IllegalTarget("invalid logic target"));
            }
            let mut nb = state.board.clone();
            let Some(entry) = nb.get_mut(&coord) else {
                return Err(EngineError::IllegalTarget("missing logic card"));
            };
            entry.rotation = rotation;
            if !is_board_connectivity_valid(
                &nb,
                &state.cards,
                &[coord],
                state.ruleset.connectivity_mode,
                playmat_radius,
            ) {
                return Err(EngineError::IllegalPlacement("logic breaks connectivity"));
            }
            state.board = nb;
            finish_after_power(state, is_greed_bonus);
            Ok(())
        }
        Power::Brawn => {
            let GameAction::PowerBrawn { from, to, rotation } = action else {
                return Err(EngineError::InvalidAction("expected PowerBrawn"));
            };
            let inhabited = get_inhabited_coords(state);
            if !state.board.contains_key(&from)
                || inhabited.contains(&from)
                || is_coord_perimeter_shielded(state, from)
                || from == to
                || !is_coord_in_scope(state, from, state.ruleset.board_modify_scope, &inhabited)
            {
                return Err(EngineError::IllegalTarget("invalid brawn target"));
            }
            let mut without = state.board.clone();
            let Some(removed_id) = remove_card_from_board(&mut without, from) else {
                return Err(EngineError::IllegalTarget("missing brawn card"));
            };
            let (coords, is_sky) =
                get_candidate_placement_coords(&without, &inhabited, effective_radius);
            if !coords.contains(&to) {
                return Err(EngineError::IllegalPlacement("invalid brawn destination"));
            }
            let mut nb = without.clone();
            let disc = place_card_in_board(
                &mut nb,
                removed_id,
                to,
                rotation,
                is_sky,
                state.ruleset.placement_overflow_mode,
            );
            let touched = if without.contains_key(&from) {
                vec![from, to]
            } else {
                vec![to]
            };
            if !is_board_connectivity_valid(
                &nb,
                &state.cards,
                &touched,
                state.ruleset.connectivity_mode,
                playmat_radius,
            ) {
                return Err(EngineError::IllegalPlacement("brawn breaks connectivity"));
            }
            state.board = nb;
            if let Some(d) = disc {
                state.discard_pile.push(d);
            }
            update_max_board(state);
            finish_after_power(state, is_greed_bonus);
            Ok(())
        }
        Power::Deviance => {
            if state.ruleset.deviance_mode == DevianceMode::Sanctuary {
                return apply_sanctuary_action(state, a_idx, is_greed_bonus, action);
            }
            let GameAction::PowerDeviance {
                coord_a,
                coord_b,
                rotation_a,
                rotation_b,
            } = action
            else {
                return Err(EngineError::InvalidAction("expected PowerDeviance"));
            };
            let inhabited = get_inhabited_coords(state);
            let scope = state.ruleset.board_modify_scope;
            if coord_a == coord_b
                || !state.board.contains_key(&coord_a)
                || !state.board.contains_key(&coord_b)
                || inhabited.contains(&coord_a)
                || inhabited.contains(&coord_b)
                || is_coord_perimeter_shielded(state, coord_a)
                || is_coord_perimeter_shielded(state, coord_b)
                || !is_coord_in_scope(state, coord_a, scope, &inhabited)
                || !is_coord_in_scope(state, coord_b, scope, &inhabited)
            {
                return Err(EngineError::IllegalTarget("invalid deviance targets"));
            }
            let Some(cid_a) = state.board.get(&coord_a).map(|p| p.card_id) else {
                return Err(EngineError::IllegalTarget("missing deviance card a"));
            };
            let Some(cid_b) = state.board.get(&coord_b).map(|p| p.card_id) else {
                return Err(EngineError::IllegalTarget("missing deviance card b"));
            };
            let mut nb = state.board.clone();
            if let Some(ea) = nb.get_mut(&coord_a) {
                ea.card_id = cid_b;
                ea.rotation = rotation_a;
            }
            if let Some(eb) = nb.get_mut(&coord_b) {
                eb.card_id = cid_a;
                eb.rotation = rotation_b;
            }
            if !is_board_connectivity_valid(
                &nb,
                &state.cards,
                &[coord_a, coord_b],
                state.ruleset.connectivity_mode,
                playmat_radius,
            ) {
                return Err(EngineError::IllegalPlacement("deviance breaks connectivity"));
            }
            state.board = nb;
            finish_after_power(state, is_greed_bonus);
            Ok(())
        }
        Power::Creativity => {
            let GameAction::PowerCreativity {
                hand_card_id,
                target,
                rotation,
            } = action
            else {
                return Err(EngineError::InvalidAction("expected PowerCreativity"));
            };
            let inhabited = get_inhabited_coords(state);
            if !state.board.contains_key(&target)
                || inhabited.contains(&target)
                || is_coord_perimeter_shielded(state, target)
                || !is_coord_in_scope(state, target, state.ruleset.board_modify_scope, &inhabited)
            {
                return Err(EngineError::IllegalTarget("invalid creativity target"));
            }
            let Some(hpos) = state.players[a_idx]
                .hand
                .iter()
                .position(|&c| c == hand_card_id)
            else {
                return Err(EngineError::IllegalTarget("hand card missing"));
            };
            let Some(old_board_card) = state.board.get(&target).map(|p| p.card_id) else {
                return Err(EngineError::IllegalTarget("missing creativity card"));
            };
            let mut nb = state.board.clone();
            let Some(entry) = nb.get_mut(&target) else {
                return Err(EngineError::IllegalTarget("missing creativity card"));
            };
            entry.card_id = hand_card_id;
            entry.rotation = rotation;
            if !is_board_connectivity_valid(
                &nb,
                &state.cards,
                &[target],
                state.ruleset.connectivity_mode,
                playmat_radius,
            ) {
                return Err(EngineError::IllegalPlacement("creativity breaks connectivity"));
            }
            state.board = nb;
            state.players[a_idx].hand.remove(hpos);
            let swapped_powers = state.card(hand_card_id).powers;
            state.telemetry.hand_cards_played[swapped_powers[0].index()] += 1;
            state.telemetry.hand_cards_played[swapped_powers[1].index()] += 1;
            state.players[a_idx].hand.push(old_board_card);
            finish_after_power(state, is_greed_bonus);
            Ok(())
        }
        Power::KnowHow => {
            if state.ruleset.know_how_mode == KnowHowMode::Sanctuary {
                return apply_sanctuary_action(state, a_idx, is_greed_bonus, action);
            }
            let GameAction::PowerKnowHow { coord } = action else {
                return Err(EngineError::InvalidAction("expected PowerKnowHow"));
            };
            let inhabited = get_inhabited_coords(state);
            if !state.board.contains_key(&coord)
                || inhabited.contains(&coord)
                || is_coord_perimeter_shielded(state, coord)
                || !is_coord_in_scope(state, coord, state.ruleset.board_modify_scope, &inhabited)
            {
                return Err(EngineError::IllegalTarget("invalid know-how target"));
            }
            let mut nb = state.board.clone();
            let Some(removed_id) = remove_card_from_board(&mut nb, coord) else {
                return Err(EngineError::IllegalTarget("missing know-how card"));
            };
            if !is_board_connectivity_valid(
                &nb,
                &state.cards,
                &[coord],
                state.ruleset.connectivity_mode,
                playmat_radius,
            ) {
                return Err(EngineError::IllegalPlacement("know-how breaks connectivity"));
            }
            state.board = nb;
            state.discard_pile.push(removed_id);
            if state.ruleset.know_how_mode == KnowHowMode::RemoveAndDraw {
                // Respect the 3-card hand cap: draw 1 bonus card now, and trim back to 3 after
                // the normal end-of-turn / post-play draw!
                state.pending_hand_trim = true;
                draw_card_for_active_or_exhaust(
                    state,
                    ExhaustionResume::PhilosophyDraw { is_greed_bonus },
                );
            } else {
                finish_after_power(state, is_greed_bonus);
            }
            Ok(())
        }
        Power::Luck => match state.ruleset.luck_mode {
            LuckMode::Sanctuary => apply_sanctuary_action(state, a_idx, is_greed_bonus, action),
            LuckMode::DiscardAndDraw => {
                if !matches!(action, GameAction::PowerLuck) {
                    return Err(EngineError::InvalidAction("expected PowerLuck"));
                }
                if state.players[a_idx].hand.is_empty()
                    && state.draw_pile.is_empty()
                    && state.discard_pile.is_empty()
                    && state.sudden_death
                {
                    return Err(EngineError::IllegalTarget(
                        "luck discard-and-draw cannot fire in empty sudden death",
                    ));
                }
                let discarded = std::mem::take(&mut state.players[a_idx].hand);
                state.discard_pile.extend(discarded);
                let draw_n = state.ruleset.luck_draw_count.max(1);
                draw_card_for_active_or_exhaust(
                    state,
                    ExhaustionResume::LuckDraw {
                        remaining: draw_n,
                        is_greed_bonus,
                    },
                );
                Ok(())
            }
            LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 => {
                if !matches!(action, GameAction::PowerLuck) {
                    return Err(EngineError::InvalidAction("expected PowerLuck"));
                }
                ensure_draw_pile_for_luck(state);
                let draw_cnt = if state.ruleset.luck_mode == LuckMode::Draw2Keep3 { 2 } else { 3 };
                let n_draw = draw_cnt.min(state.draw_pile.len());
                if n_draw == 0 {
                    return Err(EngineError::IllegalTarget("no cards to draw for luck"));
                }
                let drawn: Vec<_> = state.draw_pile.drain(0..n_draw).collect();
                state.players[a_idx].hand.extend(drawn);
                state.pending_hand_trim = true;
                // Keep-3 trims hand back to 3 via GamePhase::TrimHand (no duplicate end-of-turn draw!).
                finish_after_power_no_draw(state);
                Ok(())
            }
            LuckMode::TopDeckPower => {
                if !matches!(action, GameAction::PowerLuck) {
                    return Err(EngineError::InvalidAction("expected PowerLuck"));
                }
                reshuffle_discard_if_needed(state);
                if state.draw_pile.is_empty() {
                    return Err(EngineError::IllegalTarget(
                        "no cards in draw pile for top-deck luck",
                    ));
                }
                let top_id = state.draw_pile.remove(0);
                // Immediately place flipped card in discard pile to maintain strict 120-card conservation!
                state.discard_pile.push(top_id);
                let src = PowerSourceKey::Luck(top_id);
                let next_mask = pending.chain_powers_mask | Power::Luck.bit();
                let parent_sources = pending.chain_sources.clone();
                let pseudo_parent = PendingPowerContext {
                    power: Power::Luck,
                    source_key: pending.source_key,
                    chain_sources: parent_sources.clone(),
                    chain_powers_mask: next_mask,
                    greed_depth: pending.greed_depth,
                };
                let flipped_powers = state.card(top_id).powers;
                let has_live_power = flipped_powers.iter().any(|&p| {
                    if !can_chain_into_power(&state.ruleset, &pseudo_parent, src, p) {
                        return false;
                    }
                    let mut child_sources = parent_sources.clone();
                    child_sources.push(src);
                    let child = PendingPowerContext {
                        power: p,
                        source_key: src,
                        chain_sources: child_sources,
                        chain_powers_mask: next_mask | p.bit(),
                        greed_depth: pending.greed_depth,
                    };
                    super::actions::power_is_live(state, &child)
                });
                if !has_live_power {
                    state.telemetry.power_fizzles[Power::Luck.index()] += 1;
                    finish_after_power(state, is_greed_bonus);
                    return Ok(());
                }
                state.phase = GamePhase::ChoosePower {
                    played_card_id: top_id,
                    is_greed_bonus,
                    greed_depth: pending.greed_depth,
                    luck_chain: Some(Box::new(crate::types::LuckChainState {
                        chain_sources: parent_sources,
                        chain_powers_mask: next_mask,
                    })),
                };
                Ok(())
            }
        },
        Power::Philosophy => {
            // Philosophy stays strictly hand-to-Goal.
            let GameAction::PowerPhilosophy { new_goal_card_id } = action else {
                return Err(EngineError::InvalidAction("expected PowerPhilosophy"));
            };
            let Some(hpos) = state.players[a_idx]
                .hand
                .iter()
                .position(|&c| c == new_goal_card_id)
            else {
                return Err(EngineError::IllegalTarget("invalid philosophy goal"));
            };
            if let Some(old_goal) = state.players[a_idx].goal_card_id {
                state.discard_pile.push(old_goal);
            }
            state.players[a_idx].hand.remove(hpos);
            let goal_powers = state.card(new_goal_card_id).powers;
            state.telemetry.hand_cards_played[goal_powers[0].index()] += 1;
            state.telemetry.hand_cards_played[goal_powers[1].index()] += 1;
            state.players[a_idx].goal_card_id = Some(new_goal_card_id);
            draw_card_for_active_or_exhaust(
                state,
                ExhaustionResume::PhilosophyDraw { is_greed_bonus },
            );
            Ok(())
        }
        Power::Faith => {
            let GameAction::PowerFaith { power } = action else {
                return Err(EngineError::InvalidAction("expected PowerFaith"));
            };
            let Some(goal_id) = state.players[a_idx].goal_card_id else {
                return Err(EngineError::IllegalTarget("no goal card"));
            };
            let src = PowerSourceKey::Faith(goal_id);
            let goal_mask = active_goal_power_mask(state, &state.players[a_idx]);
            if (goal_mask & power.bit()) == 0
                || !can_chain_into_power(&state.ruleset, pending, src, power)
            {
                return Err(EngineError::IllegalTarget("illegal faith chain"));
            }
            let mut chain_sources = pending.chain_sources.clone();
            chain_sources.push(src);
            let child = PendingPowerContext {
                power,
                source_key: src,
                chain_sources,
                chain_powers_mask: pending.chain_powers_mask | power.bit(),
                greed_depth: pending.greed_depth,
            };
            if !super::actions::power_is_live(state, &child) {
                return Err(EngineError::IllegalTarget("faith target power is dead"));
            }
            if power == Power::Luck {
                ensure_draw_pile_for_luck(state);
            }
            state.phase = GamePhase::ResolvePower {
                pending: child,
                is_greed_bonus,
            };
            Ok(())
        }
        Power::Wit => {
            let GameAction::PowerWit { power } = action else {
                return Err(EngineError::InvalidAction("expected PowerWit"));
            };
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget("no explorer"));
            };
            let Some(placed) = state.board.get(&ex.pos.coord) else {
                return Err(EngineError::IllegalTarget("missing explorer card"));
            };
            let src = PowerSourceKey::Wit(ex.pos.coord);
            if !state.card(placed.card_id).has_power(power)
                || !can_chain_into_power(&state.ruleset, pending, src, power)
            {
                return Err(EngineError::IllegalTarget("illegal wit chain"));
            }
            let mut chain_sources = pending.chain_sources.clone();
            chain_sources.push(src);
            let child = PendingPowerContext {
                power,
                source_key: src,
                chain_sources,
                chain_powers_mask: pending.chain_powers_mask | power.bit(),
                greed_depth: pending.greed_depth,
            };
            if !super::actions::power_is_live(state, &child) {
                return Err(EngineError::IllegalTarget("wit target power is dead"));
            }
            if power == Power::Luck {
                ensure_draw_pile_for_luck(state);
            }
            state.phase = GamePhase::ResolvePower {
                pending: child,
                is_greed_bonus,
            };
            Ok(())
        }
        Power::Greed => {
            if !matches!(action, GameAction::PowerGreed) {
                return Err(EngineError::InvalidAction("expected PowerGreed"));
            }
            let within = state
                .ruleset
                .greed_chain_limit
                .is_none_or(|lim| pending.greed_depth < lim);
            let can_play = !state.players[a_idx].hand.is_empty()
                || !state.draw_pile.is_empty()
                || (!state.sudden_death
                    && matches!(
                        state.ruleset.deck_exhaustion_mode,
                        crate::types::DeckExhaustionMode::ReshuffleDiscard
                            | crate::types::DeckExhaustionMode::ReshuffleThenSuddenDeath
                    )
                    && !state.discard_pile.is_empty())
                || (state.ruleset.deck_exhaustion_mode
                    == crate::types::DeckExhaustionMode::ArmageddonOnly
                    && super::scoring::can_invoke_armageddon(state))
                || (state.ruleset.deck_exhaustion_mode
                    == crate::types::DeckExhaustionMode::SuddenDeathOrArmageddon
                    && !state.sudden_death);
            if !within || !can_play {
                return Err(EngineError::IllegalTarget("greed unavailable"));
            }
            let next_depth = pending.greed_depth.saturating_add(1);
            // Clear any non-GreedOnly stashed side hustle so Greed bonus chains never bypass `greed_chain_limit`!
            if state.ruleset.side_hustle_mode != crate::types::SideHustleMode::GreedOnly {
                state.side_hustle_followup = None;
            }
            // Wave-A Mid-Stride: defer Greed bonus play cleanly until the active stride finishes!
            if state.paused_move.is_some() {
                state.deferred_greed_depth = Some(next_depth);
                finish_after_power(state, is_greed_bonus);
                return Ok(());
            }
            if is_greed_bonus {
                draw_card_for_active_or_exhaust(
                    state,
                    ExhaustionResume::GreedBonus {
                        greed_depth: next_depth,
                    },
                );
                return Ok(());
            }
            reshuffle_discard_if_needed(state);
            if !state.draw_pile.is_empty() {
                let first_draw = state.draw_pile.remove(0);
                state.players[a_idx].hand.push(first_draw);
            }
            draw_card_for_active_or_exhaust(
                state,
                ExhaustionResume::GreedBonus {
                    greed_depth: next_depth,
                },
            );
            Ok(())
        }
        Power::Lust => {
            let GameAction::PowerLust {
                hand_card_id,
                power,
            } = action
            else {
                return Err(EngineError::InvalidAction("expected PowerLust"));
            };
            if !state.players[a_idx].hand.contains(&hand_card_id) {
                return Err(EngineError::IllegalTarget("lust hand card missing"));
            }
            let src = PowerSourceKey::Lust(hand_card_id);
            if !state.card(hand_card_id).has_power(power)
                || !can_chain_into_power(&state.ruleset, pending, src, power)
            {
                return Err(EngineError::IllegalTarget("illegal lust chain"));
            }
            let mut chain_sources = pending.chain_sources.clone();
            chain_sources.push(src);
            let child = PendingPowerContext {
                power,
                source_key: src,
                chain_sources,
                chain_powers_mask: pending.chain_powers_mask | power.bit(),
                greed_depth: pending.greed_depth,
            };
            if !super::actions::power_is_live(state, &child) {
                return Err(EngineError::IllegalTarget("lust target power is dead"));
            }
            state.telemetry.hand_cards_played[power.index()] += 1;
            if power == Power::Luck {
                ensure_draw_pile_for_luck(state);
            }
            state.phase = GamePhase::ResolvePower {
                pending: child,
                is_greed_bonus,
            };
            Ok(())
        }
    }
}

