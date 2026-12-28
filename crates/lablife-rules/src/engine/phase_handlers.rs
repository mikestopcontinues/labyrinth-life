use super::actions::{can_chain_into_power, power_is_live};
use super::placement::{has_any_placement_for_hand, validate_single_placement};
use super::powers::{apply_avatar_ability, finish_after_power};
use super::scoring::{
    apply_shielded_score_delta, check_victory_after_score, end_in_draw, finish_hazard_step,
    finish_valid_step, start_move_for_active,
};
use super::turn_flow::{
    can_invoke_armageddon, complete_post_draw_resume, ensure_draw_pile_for_luck, invoke_armageddon,
    invoke_sudden_death, perform_void_goal_swap, refill_crossroads_if_available,
    replace_player_goal, reshuffle_discard_if_needed, start_active_turn,
};
use super::{move_scorer_id, place_card_in_board, shares_power_with_goal, update_max_board};
use crate::graph::{StepOutcome, is_valid_tile_pos, step_explorer};
use crate::types::{
    ActiveMoveContext, AfterMove, DeadlockMode, EngineError, ExhaustionChoice, ExhaustionResume,
    ExplorerState, GameAction, GameOverReason, GamePhase, GameState, GoalSwapMode, GoalSwapSource,
    HexCoord, LuckChainState, PendingPowerContext, PlayerId, Power, PowerSourceKey, STEPS_PER_MOVE,
    SideHustleMode, TurnOrderChoice, VoidBehavior,
};
use lablife_core::{CardId, EdgeIdx};

fn place_hand_card(
    state: &mut GameState,
    player_idx: usize,
    card_id: CardId,
    coord: HexCoord,
    rotation: EdgeIdx,
    is_setup: bool,
) -> Result<(), EngineError> {
    let Some(hpos) = state.players[player_idx]
        .hand
        .iter()
        .position(|&c| c == card_id)
    else {
        return Err(EngineError::InvalidAction("card not in hand"));
    };
    let Some(slot) = validate_single_placement(state, card_id, coord, rotation, is_setup) else {
        return Err(EngineError::IllegalPlacement(if is_setup {
            "illegal setup placement"
        } else {
            "illegal play-card placement"
        }));
    };
    let overflow = state.ruleset.placement_overflow_mode;
    if let Some(disc) = place_card_in_board(
        &mut state.board,
        card_id,
        coord,
        rotation,
        slot.is_skyscraper,
        overflow,
    ) {
        state.discard_pile.push(disc);
    }
    update_max_board(state);
    state.players[player_idx].hand.remove(hpos);
    Ok(())
}

pub(super) fn apply_setup_goal(
    state: &mut GameState,
    player_index: PlayerId,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::SetupGoal { card_id } = action else {
        return Err(EngineError::InvalidPhase("expected SetupGoal"));
    };
    let p_idx = player_index as usize;
    let Some(pos) = state.players[p_idx].hand.iter().position(|&c| c == card_id) else {
        return Err(EngineError::InvalidAction("goal card not in hand"));
    };
    state.players[p_idx].hand.remove(pos);
    state.players[p_idx].goal_card_id = Some(card_id);
    state.phase = if p_idx + 1 < state.players.len() {
        GamePhase::SetupGoal {
            player_index: player_index + 1,
        }
    } else {
        GamePhase::SetupPlace { player_index: 0 }
    };
    Ok(())
}

pub(super) fn apply_setup_place(
    state: &mut GameState,
    player_index: PlayerId,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::SetupPlace {
        card_id,
        coord,
        rotation,
    } = action
    else {
        return Err(EngineError::InvalidPhase("expected SetupPlace"));
    };
    let p_idx = player_index as usize;
    place_hand_card(state, p_idx, card_id, coord, rotation, true)?;
    let next_phase = if p_idx + 1 < state.players.len() {
        GamePhase::SetupPlace {
            player_index: player_index + 1,
        }
    } else if state.ruleset.last_lap_finale {
        GamePhase::SetupExplorer {
            player_index: (state.players.len() - 1) as PlayerId,
        }
    } else {
        GamePhase::SetupExplorer { player_index: 0 }
    };
    state.phase = next_phase.clone();

    if let GamePhase::SetupPlace {
        player_index: next_p,
    } = next_phase
        && state.ruleset.deadlock_mode == DeadlockMode::DrawTie
    {
        let next_hand = state.players[next_p as usize].hand.clone();
        if !has_any_placement_for_hand(state, &next_hand) {
            end_in_draw(state, GameOverReason::DeadlockTie);
        }
    }
    Ok(())
}

pub(super) fn apply_setup_explorer(
    state: &mut GameState,
    player_index: PlayerId,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::SetupExplorer { pos, facing } = action else {
        return Err(EngineError::InvalidPhase("expected SetupExplorer"));
    };
    if !is_valid_tile_pos(&state.board, &state.cards, pos) {
        return Err(EngineError::IllegalTarget("invalid starting tile"));
    }
    let p_idx = player_index as usize;
    state.players[p_idx].explorer = Some(ExplorerState { pos, facing });
    let (all_placed, next_setup_idx) = if state.ruleset.last_lap_finale {
        (p_idx == 0, player_index.saturating_sub(1))
    } else {
        (p_idx + 1 >= state.players.len(), player_index + 1)
    };
    if all_placed {
        state.active_player_index = 0;
        state.turn = 1;
        start_active_turn(state);
    } else {
        state.phase = GamePhase::SetupExplorer {
            player_index: next_setup_idx,
        };
    }
    Ok(())
}

pub(super) fn apply_choose_turn_order(
    state: &mut GameState,
    action: GameAction,
) -> Result<(), EngineError> {
    if matches!(action, GameAction::UseAvatarAbility) {
        return apply_avatar_ability(state);
    }
    let GameAction::ChooseTurnOrder { order } = action else {
        return Err(EngineError::InvalidPhase("expected ChooseTurnOrder"));
    };
    match order {
        TurnOrderChoice::MoveFirst => start_move_for_active(state, AfterMove::PlayCard),
        TurnOrderChoice::PlayFirst => {
            let hand = state.players[state.active_player_index as usize]
                .hand
                .clone();
            if has_any_placement_for_hand(state, &hand) {
                state.phase = GamePhase::PlayCard {
                    is_greed_bonus: false,
                    greed_depth: 0,
                };
            } else {
                start_move_for_active(state, AfterMove::EndTurn);
            }
        }
    }
    Ok(())
}

pub(super) fn apply_move_phase(
    state: &mut GameState,
    mv: ActiveMoveContext,
    action: GameAction,
) -> Result<(), EngineError> {
    if matches!(action, GameAction::UseAvatarAbility) {
        return apply_avatar_ability(state);
    }
    if matches!(action, GameAction::PauseMoveToPlay) {
        if !state.ruleset.mid_stride_play
            || state.turn_played_card
            || mv.controller_player_id != mv.target_player_id
        {
            return Err(EngineError::InvalidAction("cannot pause move to play"));
        }
        let active_idx = state.active_player_index as usize;
        let hand = state.players[active_idx].hand.clone();
        if hand.is_empty() || !has_any_placement_for_hand(state, &hand) {
            return Err(EngineError::IllegalPlacement(
                "no legal placement for mid-stride play",
            ));
        }
        state.paused_move = Some(mv);
        state.telemetry.mid_stride_pauses += 1;
        if mv.steps_remaining >= STEPS_PER_MOVE {
            state.telemetry.mid_stride_pause_step0 += 1;
        } else if mv.steps_remaining <= 1 {
            state.telemetry.mid_stride_pause_last += 1;
        } else {
            state.telemetry.mid_stride_pause_mid += 1;
        }
        state.phase = GamePhase::PlayCard {
            is_greed_bonus: false,
            greed_depth: 0,
        };
        return Ok(());
    }
    let GameAction::StepMove { branch } = action else {
        return Err(EngineError::InvalidPhase("expected StepMove"));
    };
    let m_idx = mv.target_player_id as usize;
    let Some(ex) = state.players[m_idx].explorer else {
        return Err(EngineError::InvalidAction("explorer not on board"));
    };

    match step_explorer(
        &state.board,
        &state.cards,
        ex,
        state.ruleset.effective_playmat_spec(),
    ) {
        StepOutcome::DeadEnd => {
            state.telemetry.dead_ends += 1;
            if mv.target_player_id == state.active_player_index
                && mv.controller_player_id == mv.target_player_id
                && state.move_start_had_safe_neg_path
                && state.ruleset.dead_end_penalty == 0
            {
                state.telemetry.dead_end_dodges += 1;
                state.move_start_had_safe_neg_path = false;
            }
            let scorer_id = move_scorer_id(state, mv);
            apply_shielded_score_delta(
                state,
                scorer_id,
                mv.target_player_id,
                state.ruleset.dead_end_penalty,
                false,
            );
            state.players[m_idx].explorer = Some(ExplorerState {
                pos: ex.pos,
                facing: ex.facing.flip(),
            });
            if !check_victory_after_score(state, scorer_id) {
                finish_hazard_step(state, mv, false);
            }
            Ok(())
        }
        StepOutcome::Void => {
            state.telemetry.voids += 1;
            let scorer_id = move_scorer_id(state, mv);
            let is_hijack_command = scorer_id != mv.target_player_id;
            if state.move_start_had_safe_path
                && mv.target_player_id == state.active_player_index
                && mv.controller_player_id == mv.target_player_id
            {
                let goal_matches = state
                    .board
                    .values()
                    .filter(|p| shares_power_with_goal(state, &state.players[m_idx], p.card_id))
                    .count();
                if goal_matches >= 2 {
                    state.telemetry.voluntary_voids_live_goal += 1;
                    state.move_start_had_safe_path = false;
                }
            }
            let raw_vp = state.ruleset.void_points;
            if raw_vp != 0 {
                apply_shielded_score_delta(state, scorer_id, mv.target_player_id, raw_vp, false);
            }
            if check_victory_after_score(state, scorer_id) {
                return Ok(());
            }
            state.players[m_idx].explorer = Some(ExplorerState {
                pos: ex.pos,
                facing: ex.facing.flip(),
            });
            if is_hijack_command {
                finish_hazard_step(state, mv, true);
                return Ok(());
            }
            match state.ruleset.void_behavior {
                VoidBehavior::KeepGoal => finish_hazard_step(state, mv, true),
                VoidBehavior::OptionalSwap => {
                    if reshuffle_discard_if_needed(state) {
                        return Ok(());
                    }
                    let has_swap_pool = !state.draw_pile.is_empty()
                        || (state.ruleset.goal_swap_mode == GoalSwapMode::Crossroads3
                            && !state.crossroads_cards.is_empty());
                    if has_swap_pool || !state.sudden_death {
                        state.phase = GamePhase::ChooseVoidGoal {
                            player_id: mv.target_player_id,
                            mv,
                        };
                    } else {
                        state.telemetry.void_goal_keeps += 1;
                        finish_hazard_step(state, mv, true);
                    }
                }
                VoidBehavior::ReplaceGoal => perform_void_goal_swap(state, mv),
            }
            Ok(())
        }
        StepOutcome::Move {
            next,
            entered_coord,
        } => {
            finish_valid_step(state, mv, next, entered_coord);
            Ok(())
        }
        StepOutcome::Choice { options } => {
            let chosen = options
                .into_iter()
                .find(|o| Some(o.branch) == branch)
                .ok_or(EngineError::InvalidAction("invalid fork branch"))?;
            finish_valid_step(state, mv, chosen.next, chosen.entered_coord);
            Ok(())
        }
    }
}

pub(super) fn apply_choose_void_goal(
    state: &mut GameState,
    mv: ActiveMoveContext,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::ChooseVoidGoal { swap_goal } = action else {
        return Err(EngineError::InvalidPhase("expected ChooseVoidGoal"));
    };
    if swap_goal {
        state.telemetry.void_goal_swaps += 1;
        perform_void_goal_swap(state, mv);
    } else {
        state.telemetry.void_goal_keeps += 1;
        finish_hazard_step(state, mv, true);
    }
    Ok(())
}

pub(super) fn apply_select_swapped_goal(
    state: &mut GameState,
    player_id: PlayerId,
    source: GoalSwapSource,
    mv: ActiveMoveContext,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::SelectSwappedGoal { card_id } = action else {
        return Err(EngineError::InvalidPhase("expected SelectSwappedGoal"));
    };
    let m_idx = player_id as usize;
    match source {
        GoalSwapSource::Crossroads => {
            let Some(cpos) = state.crossroads_cards.iter().position(|&c| c == card_id) else {
                return Err(EngineError::IllegalTarget("card not in crossroads"));
            };
            state.crossroads_cards.remove(cpos);
            replace_player_goal(state, m_idx, card_id);
            if refill_crossroads_if_available(state) {
                return Ok(());
            }
            finish_hazard_step(state, mv, true);
        }
        GoalSwapSource::Drawn(mut cands) => {
            let Some(cpos) = cands.iter().position(|&c| c == card_id) else {
                return Err(EngineError::IllegalTarget("card not in drawn goal choices"));
            };
            cands.remove(cpos);
            if mv.after_move == AfterMove::ChapterPivotEndTurn {
                super::chapters::resolve_chapter_pivot_choice(state, player_id, card_id, cands);
            } else {
                replace_player_goal(state, m_idx, card_id);
                state.discard_pile.extend(cands);
                finish_hazard_step(state, mv, true);
            }
        }
    }
    Ok(())
}

pub(super) fn apply_play_card_phase(
    state: &mut GameState,
    is_greed_bonus: bool,
    greed_depth: u8,
    action: GameAction,
) -> Result<(), EngineError> {
    if matches!(action, GameAction::UseAvatarAbility) {
        return apply_avatar_ability(state);
    }
    if let GameAction::GreedReinventGoal { card_id } = action {
        if !is_greed_bonus || !state.ruleset.greed_reinvention {
            return Err(EngineError::InvalidAction("greed reinvention not active"));
        }
        let a_idx = state.active_player_index as usize;
        let Some(hpos) = state.players[a_idx].hand.iter().position(|&c| c == card_id) else {
            return Err(EngineError::InvalidAction("reinvention card not in hand"));
        };
        state.players[a_idx].hand.remove(hpos);
        replace_player_goal(state, a_idx, card_id);
        let reinv_powers = state.card(card_id).powers;
        state.telemetry.hand_cards_played[reinv_powers[0].index()] += 1;
        state.telemetry.hand_cards_played[reinv_powers[1].index()] += 1;
        state.telemetry.greed_reinventions += 1;
        state.side_hustle_followup = None;
        finish_after_power(state, true);
        return Ok(());
    }
    let GameAction::PlayCard {
        card_id,
        coord,
        rotation,
    } = action
    else {
        return Err(EngineError::InvalidPhase("expected PlayCard"));
    };
    let a_idx = state.active_player_index as usize;
    place_hand_card(state, a_idx, card_id, coord, rotation, false)?;
    let played_powers = state.card(card_id).powers;
    state.telemetry.hand_cards_played[played_powers[0].index()] += 1;
    state.telemetry.hand_cards_played[played_powers[1].index()] += 1;
    state.turn_played_card = true;
    enter_choose_power_or_skip(state, card_id, is_greed_bonus, greed_depth);
    Ok(())
}

pub(super) fn enter_choose_power_or_skip(
    state: &mut GameState,
    played_card_id: CardId,
    is_greed_bonus: bool,
    greed_depth: u8,
) {
    let card_powers = state.card(played_card_id).powers;
    if state.ruleset.is_power_disabled(card_powers[0])
        && state.ruleset.is_power_disabled(card_powers[1])
    {
        finish_after_power(state, is_greed_bonus);
        return;
    }
    state.phase = GamePhase::ChoosePower {
        played_card_id,
        is_greed_bonus,
        greed_depth,
        luck_chain: None,
    };
}

pub(super) fn apply_choose_power_phase(
    state: &mut GameState,
    played_card_id: CardId,
    is_greed_bonus: bool,
    greed_depth: u8,
    luck_chain: Option<Box<LuckChainState>>,
    action: GameAction,
) -> Result<(), EngineError> {
    if matches!(action, GameAction::DeclinePower) {
        let all_disabled = luck_chain.is_none()
            && state
                .card(played_card_id)
                .powers
                .iter()
                .all(|&p| state.ruleset.is_power_disabled(p));
        if !state.ruleset.optional_power && !all_disabled {
            return Err(EngineError::InvalidAction("power use is mandatory"));
        }
        if luck_chain.is_none() {
            for p in state.card(played_card_id).powers {
                if !state.ruleset.is_power_disabled(p) {
                    state.telemetry.power_offered[p.index()] += 1;
                }
            }
        }
        state.telemetry.powers_declined += 1;
        finish_after_power(state, is_greed_bonus);
        return Ok(());
    }
    let GameAction::ChoosePower { power } = action else {
        return Err(EngineError::InvalidPhase("expected ChoosePower"));
    };
    let card_powers = state.card(played_card_id).powers;
    if !state.card(played_card_id).has_power(power) {
        return Err(EngineError::InvalidAction("power not on played card"));
    }
    if let Some(lc) = luck_chain {
        let is_side_hustle = lc
            .chain_sources
            .contains(&PowerSourceKey::Played(played_card_id));
        let src = PowerSourceKey::Luck(played_card_id);
        let pseudo_parent = PendingPowerContext {
            power: Power::Luck,
            source_key: src,
            chain_sources: lc.chain_sources,
            chain_powers_mask: lc.chain_powers_mask,
            greed_depth,
        };
        if is_side_hustle {
            if state.ruleset.is_power_disabled(power)
                || (pseudo_parent.chain_powers_mask & power.bit()) != 0
            {
                return Err(EngineError::IllegalTarget(
                    "side hustle cannot repeat first power or use disabled power",
                ));
            }
        } else if !can_chain_into_power(&state.ruleset, &pseudo_parent, src, power) {
            return Err(EngineError::IllegalTarget("illegal top-deck luck chain"));
        }
        let child = pseudo_parent.chain_child(src, power);
        if !power_is_live(state, &child) {
            return Err(EngineError::IllegalTarget("top-deck luck power is dead"));
        }
        state.phase = GamePhase::ResolvePower {
            pending: child,
            is_greed_bonus,
        };
        return Ok(());
    }
    if state.ruleset.is_power_disabled(power) {
        return Err(EngineError::IllegalTarget("power disabled"));
    }
    for p in card_powers {
        if !state.ruleset.is_power_disabled(p) {
            state.telemetry.power_offered[p.index()] += 1;
        }
    }
    state.telemetry.power_chosen[power.index()] += 1;
    if !is_greed_bonus && state.side_hustle_followup.is_none() {
        let side_ok = match state.ruleset.side_hustle_mode {
            SideHustleMode::Off => false,
            SideHustleMode::LuckOnly => power == Power::Luck,
            SideHustleMode::KnowHowOnly => power == Power::KnowHow,
            SideHustleMode::GreedOnly => power == Power::Greed,
        };
        if side_ok {
            let other = if card_powers[0] == power {
                card_powers[1]
            } else {
                card_powers[0]
            };
            state.side_hustle_followup = Some((played_card_id, other, power.bit()));
        }
    }
    if power == Power::Luck && ensure_draw_pile_for_luck(state) {
        return Ok(());
    }
    let src = PowerSourceKey::Played(played_card_id);
    state.phase = GamePhase::ResolvePower {
        pending: PendingPowerContext {
            power,
            source_key: src,
            chain_sources: vec![src],
            chain_powers_mask: power.bit(),
            greed_depth,
        },
        is_greed_bonus,
    };
    Ok(())
}

pub(super) fn apply_trim_hand_phase(
    state: &mut GameState,
    max_hand: u8,
    resume: ExhaustionResume,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::DiscardHandCard { card_id } = action else {
        return Err(EngineError::InvalidPhase("expected DiscardHandCard"));
    };
    let a_idx = state.active_player_index as usize;
    let Some(hpos) = state.players[a_idx].hand.iter().position(|&c| c == card_id) else {
        return Err(EngineError::IllegalTarget("discard card not in hand"));
    };
    state.players[a_idx].hand.remove(hpos);
    state.discard_pile.push(card_id);
    if state.players[a_idx].hand.len() <= max_hand as usize {
        complete_post_draw_resume(state, resume);
    }
    Ok(())
}

pub(super) fn apply_draw_exhausted_phase(
    state: &mut GameState,
    resume: ExhaustionResume,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::ChooseExhaustion { mode } = action else {
        return Err(EngineError::InvalidPhase("expected ChooseExhaustion"));
    };
    match mode {
        ExhaustionChoice::Armageddon => {
            if !can_invoke_armageddon(state) {
                return Err(EngineError::InvalidAction("armageddon unavailable"));
            }
            invoke_armageddon(state, resume);
        }
        ExhaustionChoice::SuddenDeath => invoke_sudden_death(state, resume),
    }
    Ok(())
}
