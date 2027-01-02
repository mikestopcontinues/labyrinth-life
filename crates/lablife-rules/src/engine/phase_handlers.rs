use super::actions::{can_chain_into_power, power_is_live};
use super::placement::{has_any_placement_for_hand, validate_single_placement};
use super::powers::finish_after_power;
use super::scoring::{
    apply_score_delta, check_victory_after_score, end_in_draw, finish_hazard_step,
    finish_valid_step, start_move_for_active,
};
use super::turn_flow::{
    complete_post_draw_resume, ensure_draw_pile_for_luck, perform_void_goal_swap,
    replace_player_goal, reshuffle_discard_if_needed, start_active_turn,
};
use super::{move_scorer_id, place_card_in_board, shares_power_with_goal, update_max_board};
use crate::graph::{StepOutcome, is_valid_tile_pos, step_explorer};
use crate::types::{
    ActiveMoveContext, AfterMove, CardId, DEAD_END_PENALTY, EdgeIdx, EngineError, ExplorerState,
    GameAction, GameOverReason, GamePhase, GameState, GoalPickResume, GoalSwapMode, GoalSwapResume,
    HexCoord, PendingPowerContext, PlayerId, Power, PowerSourceKey, SideHustleMode,
    TurnOrderChoice, TurnResume, VOID_PENALTY,
};

fn place_hand_card(
    state: &mut GameState,
    player_idx: usize,
    card_id: CardId,
    coord: HexCoord,
    rotation: EdgeIdx,
    is_setup: bool,
) -> Result<(), EngineError> {
    if !state.players[player_idx].hand.contains(&card_id) {
        return Err(EngineError::InvalidAction("card not in hand"));
    }
    let Some(slot) = validate_single_placement(state, card_id, coord, rotation) else {
        return Err(EngineError::IllegalPlacement(if is_setup {
            "illegal setup placement"
        } else {
            "illegal play-card placement"
        }));
    };
    if let Some(disc) = place_card_in_board(
        &mut state.board,
        card_id,
        coord,
        rotation,
        slot.is_skyscraper,
    ) {
        state.discard_pile.push(disc);
    }
    update_max_board(state);
    let _ = state.players[player_idx].remove_hand_card(card_id);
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
    if state.players[p_idx].remove_hand_card(card_id).is_none() {
        return Err(EngineError::InvalidAction("goal card not in hand"));
    }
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
    } else {
        GamePhase::SetupExplorer { player_index: 0 }
    };
    state.phase = next_phase.clone();

    if let GamePhase::SetupPlace {
        player_index: next_p,
    } = next_phase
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
    if p_idx + 1 >= state.players.len() {
        state.active_player_index = 0;
        state.turn = 1;
        start_active_turn(state);
    } else {
        state.phase = GamePhase::SetupExplorer {
            player_index: player_index + 1,
        };
    }
    Ok(())
}

pub(super) fn apply_choose_turn_order(
    state: &mut GameState,
    action: GameAction,
) -> Result<(), EngineError> {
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
        state.effective_playmat_spec(),
    ) {
        StepOutcome::DeadEnd => {
            state.telemetry.dead_ends += 1;
            let scorer_id = move_scorer_id(state, mv);
            apply_score_delta(state, scorer_id, DEAD_END_PENALTY, false);
            state.players[m_idx].explorer = Some(ExplorerState {
                pos: ex.pos,
                facing: ex.facing.flip(),
            });
            if !check_victory_after_score(state, scorer_id) {
                finish_hazard_step(state, mv);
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
            apply_score_delta(state, scorer_id, VOID_PENALTY, false);
            if check_victory_after_score(state, scorer_id) {
                return Ok(());
            }
            state.players[m_idx].explorer = Some(ExplorerState {
                pos: ex.pos,
                facing: ex.facing.flip(),
            });
            if is_hijack_command {
                finish_hazard_step(state, mv);
                return Ok(());
            }
            match state.ruleset.goal_swap {
                GoalSwapMode::KeepGoalHand => {
                    if !state.players[m_idx].hand.is_empty()
                        && state.players[m_idx].goal_card_id.is_some()
                    {
                        state.phase = GamePhase::ChooseVoidGoal {
                            player_id: mv.target_player_id,
                            mv,
                        };
                    } else {
                        state.telemetry.void_goal_keeps += 1;
                        finish_hazard_step(state, mv);
                    }
                }
                GoalSwapMode::BlindTop | GoalSwapMode::Draw2Pick1 | GoalSwapMode::Draw1PickHand => {
                    reshuffle_discard_if_needed(state);
                    if !state.draw_pile.is_empty() || !state.discard_pile.is_empty() {
                        state.phase = GamePhase::ChooseVoidGoal {
                            player_id: mv.target_player_id,
                            mv,
                        };
                    } else {
                        state.telemetry.void_goal_keeps += 1;
                        finish_hazard_step(state, mv);
                    }
                }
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
        finish_hazard_step(state, mv);
    }
    Ok(())
}

pub(super) fn apply_select_swapped_goal(
    state: &mut GameState,
    player_id: PlayerId,
    mut candidates: Vec<CardId>,
    resume: GoalSwapResume,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::SelectSwappedGoal { card_id } = action else {
        return Err(EngineError::InvalidPhase("expected SelectSwappedGoal"));
    };
    let Some(cpos) = candidates.iter().position(|&c| c == card_id) else {
        return Err(EngineError::IllegalTarget("card not in drawn goal choices"));
    };
    candidates.remove(cpos);
    let m_idx = player_id as usize;
    match resume {
        GoalSwapResume::ChapterPivot => {
            super::chapters::resolve_chapter_pivot_choice(state, player_id, card_id, candidates);
        }
        GoalSwapResume::VoidMove { mv } => {
            replace_player_goal(state, m_idx, card_id);
            state.discard_pile.extend(candidates);
            finish_hazard_step(state, mv);
        }
        GoalSwapResume::Philosophy { is_greed_bonus } => {
            replace_player_goal(state, m_idx, card_id);
            // `1A`: unchosen Draw-2-Pick-1 card goes straight to discard pile.
            state.discard_pile.extend(candidates);
            finish_after_power(state, is_greed_bonus);
        }
    }
    Ok(())
}

pub(super) fn apply_pick_goal_from_hand(
    state: &mut GameState,
    player_id: PlayerId,
    disallow_card_id: Option<CardId>,
    resume: GoalPickResume,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::PickGoalFromHand { card_id } = action else {
        return Err(EngineError::InvalidPhase("expected PickGoalFromHand"));
    };
    if Some(card_id) == disallow_card_id {
        return Err(EngineError::IllegalTarget(
            "must pick a different card from hand as new goal",
        ));
    }
    let p_idx = player_id as usize;
    if state.players[p_idx].remove_hand_card(card_id).is_none() {
        return Err(EngineError::IllegalTarget("picked goal card not in hand"));
    }
    let goal_powers = state.card(card_id).powers;
    state.telemetry.hand_cards_played[goal_powers[0].index()] += 1;
    state.telemetry.hand_cards_played[goal_powers[1].index()] += 1;
    state.players[p_idx].goal_card_id = Some(card_id);
    match resume {
        GoalPickResume::VoidMove { mv } => finish_hazard_step(state, mv),
        GoalPickResume::Philosophy { is_greed_bonus } => {
            finish_after_power(state, is_greed_bonus);
        }
    }
    Ok(())
}

pub(super) fn apply_charm_swap_phase(
    state: &mut GameState,
    target_player_id: PlayerId,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::CharmSwapCards {
        own_card_id,
        target_card_id,
    } = action
    else {
        return Err(EngineError::InvalidPhase("expected CharmSwapCards"));
    };
    match (own_card_id, target_card_id) {
        (None, None) => {}
        (Some(own_cid), Some(tgt_cid)) => {
            let caster_id = state.active_player_index;
            let a_idx = caster_id as usize;
            let t_idx = target_player_id as usize;
            if !state.players[a_idx].hand.contains(&own_cid) {
                return Err(EngineError::IllegalTarget("own swap card not in hand"));
            }
            if !state.players[t_idx].hand.contains(&tgt_cid) {
                return Err(EngineError::IllegalTarget("target swap card not in hand"));
            }
            let _ = state.players[a_idx].remove_hand_card(own_cid);
            let _ = state.players[t_idx].remove_hand_card(tgt_cid);
            // Each trader knows the exact card they handed across; third-party peek bits are cleared
            // on traded cards since swaps happen face-down to non-participants.
            state.players[t_idx].push_hand_card(own_cid, 1u8 << caster_id);
            state.players[a_idx].push_hand_card(tgt_cid, 1u8 << target_player_id);
            state.telemetry.charm_swaps += 1;
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(EngineError::InvalidAction(
                "charm swap must specify both cards or neither",
            ));
        }
    }
    finish_after_power(state, is_greed_bonus);
    Ok(())
}

pub(super) fn apply_play_card_phase(
    state: &mut GameState,
    is_greed_bonus: bool,
    greed_depth: u8,
    action: GameAction,
) -> Result<(), EngineError> {
    if let GameAction::GreedReinventGoal { card_id } = action {
        if !is_greed_bonus || !state.ruleset.greed_reinvention {
            return Err(EngineError::InvalidAction("greed reinvention not active"));
        }
        let a_idx = state.active_player_index as usize;
        if state.players[a_idx].remove_hand_card(card_id).is_none() {
            return Err(EngineError::InvalidAction("reinvention card not in hand"));
        }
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
    state.phase = GamePhase::ChoosePower {
        played_card_id: card_id,
        is_greed_bonus,
        greed_depth,
        side_hustle_chain: None,
    };
    Ok(())
}

pub(super) fn apply_choose_power_phase(
    state: &mut GameState,
    played_card_id: CardId,
    is_greed_bonus: bool,
    greed_depth: u8,
    side_hustle_chain: Option<Box<crate::types::SideHustleChainState>>,
    action: GameAction,
) -> Result<(), EngineError> {
    if matches!(action, GameAction::DeclinePower) {
        if side_hustle_chain.is_none() {
            for p in state.card(played_card_id).powers {
                state.telemetry.power_offered[p.index()] += 1;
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
    if let Some(sh) = side_hustle_chain {
        let src = PowerSourceKey::Played(played_card_id);
        let pseudo_parent = PendingPowerContext {
            power: Power::Luck,
            source_key: src,
            chain_sources: sh.chain_sources,
            chain_powers_mask: sh.chain_powers_mask,
            greed_depth,
        };
        if !can_chain_into_power(&pseudo_parent, power) {
            return Err(EngineError::IllegalTarget(
                "side hustle cannot repeat first power",
            ));
        }
        let child = pseudo_parent.chain_child(src, power);
        if !power_is_live(state, &child) {
            return Err(EngineError::IllegalTarget("side hustle power is dead"));
        }
        state.phase = GamePhase::ResolvePower {
            pending: child,
            is_greed_bonus,
        };
        return Ok(());
    }
    for p in card_powers {
        state.telemetry.power_offered[p.index()] += 1;
    }
    state.telemetry.power_chosen[power.index()] += 1;
    if !is_greed_bonus && state.side_hustle_followup.is_none() {
        let side_ok = match state.ruleset.side_hustle {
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
    if power == Power::Luck {
        ensure_draw_pile_for_luck(state);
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
    resume: TurnResume,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::DiscardHandCard { card_id } = action else {
        return Err(EngineError::InvalidPhase("expected DiscardHandCard"));
    };
    let a_idx = state.active_player_index as usize;
    if state.players[a_idx].remove_hand_card(card_id).is_none() {
        return Err(EngineError::IllegalTarget("discard card not in hand"));
    }
    state.discard_pile.push(card_id);
    if state.players[a_idx].hand.len() <= max_hand as usize {
        complete_post_draw_resume(state, resume);
    }
    Ok(())
}
