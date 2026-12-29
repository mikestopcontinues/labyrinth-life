use super::{SoloMode, SoloModeHooks, default_empty_outcome};
use crate::board::{
    CoordSet8, best_connected_explorer_on, predict_next_sightline_ray_with_overlay, sightline_ray,
};
use crate::cards::draw_top;
use crate::config::{
    RivalBoardMode, RivalSanctuaryMode, SoloArchetypeConfig, SoloConfig, UsurperObsession,
};
use crate::error::SoloError;
use crate::modes::end_turn::end_of_turn_usurpers_offboard;
use crate::modes::entry::on_hex_entered_usurpers_offboard;
use crate::modes::setup::setup_usurpers_offboard;
use crate::modes::{actions, on_maze_rival};
use crate::types::{
    AfterSoloMove, ArchetypeState, SoloAction, SoloActor, SoloDefeatReason, SoloOutcome, SoloPhase,
    SoloState,
};
use lablife_rules::graph::{BoardOverlay2, is_valid_tile_pos};
use lablife_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, HexCoord, PlaymatSpec,
};

pub struct UsurpersWakeMode;

impl SoloModeHooks for UsurpersWakeMode {
    const MODE: SoloMode = SoloMode::UsurpersWake;

    fn setup(
        config: &SoloConfig,
        board: &BoardMap,
        cards: &[CardDef],
        playmat: Option<PlaymatSpec>,
        pool: &mut Vec<CardId>,
        default_explorer: ExplorerState,
        initial_phase: &mut SoloPhase,
    ) -> Result<(ExplorerState, ArchetypeState), SoloError> {
        let SoloArchetypeConfig::UsurpersWake {
            market_width,
            rival_board_mode,
            ..
        } = &config.archetype
        else {
            return Err(SoloError::InvalidSetupPosition(
                "mismatched UsurpersWake config",
            ));
        };
        if *rival_board_mode != RivalBoardMode::OffBoardMarket {
            let (exp, uw_state) = on_maze_rival::setup_on_maze_rival(
                board,
                cards,
                playmat,
                pool,
                *market_width,
                default_explorer,
            )?;
            if let SoloPhase::Move { start_coord, .. } = initial_phase {
                *start_coord = exp.pos.coord;
            }
            return Ok((exp, ArchetypeState::UsurpersWake(uw_state)));
        }
        setup_usurpers_offboard(*market_width, pool, default_explorer)
    }

    fn deal_reserve_persona(
        config: &SoloConfig,
        _cards: &[CardDef],
        mode: &mut ArchetypeState,
        unseen_reserve: &mut Vec<CardId>,
    ) {
        if let (
            SoloArchetypeConfig::UsurpersWake {
                obsession,
                rival_starting_claims,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) = (&config.archetype, mode)
        {
            if *obsession != UsurperObsession::None
                && let Some(p) = unseen_reserve.pop()
            {
                uw.usurper_persona = Some(p);
            }
            for _ in 0..*rival_starting_claims {
                if let Some(c) = unseen_reserve.pop() {
                    uw.rival_claimed.push(c);
                }
            }
        }
    }

    fn active_goal_power_mask(state: &SoloState) -> u16 {
        let ArchetypeState::UsurpersWake(uw) = &state.mode else {
            return 0;
        };
        uw.slots
            .iter()
            .flatten()
            .fold(0u16, |acc, &c| acc | state.card(c).power_mask())
    }

    fn objective_anchors(state: &SoloState, anchors: &mut Vec<HexCoord>) {
        let ArchetypeState::UsurpersWake(uw) = &state.mode else {
            return;
        };
        if let Some(rp) = uw.rival_pawn {
            anchors.push(rp.pos.coord);
            if matches!(
                state.config.archetype,
                SoloArchetypeConfig::UsurpersWake {
                    auditor_spotlight: true,
                    ..
                }
            ) {
                let playmat = state.config.common.board.playmat_spec();
                let (_, ext) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge, playmat);
                if let Some(ec) = ext {
                    anchors.push(ec);
                }
            }
        }
    }

    fn has_swappable_goal(state: &SoloState, _actor: SoloActor) -> bool {
        let ArchetypeState::UsurpersWake(uw) = &state.mode else {
            return false;
        };
        if uw.rival_pawn.is_some() {
            uw.slots.iter().any(Option::is_some)
        } else {
            uw.slots
                .get(uw.rival_slot as usize)
                .is_some_and(Option::is_some)
        }
    }

    fn replace_active_goal(state: &mut SoloState, _actor: SoloActor, new_card_id: CardId) {
        let ArchetypeState::UsurpersWake(uw) = &mut state.mode else {
            state.discard_pile.push(new_card_id);
            return;
        };
        let s = if uw.rival_pawn.is_some() {
            uw.slots.iter().position(Option::is_some)
        } else {
            let rs = uw.rival_slot as usize;
            uw.slots.get(rs).is_some_and(Option::is_some).then_some(rs)
        };
        if let Some(idx) = s {
            if let Some(old) = uw.slots[idx].replace(new_card_id) {
                state.discard_pile.push(old);
            }
            uw.pending_refill[idx] = false;
        } else {
            state.discard_pile.push(new_card_id);
        }
    }

    fn lead_actor(_state: &SoloState) -> SoloActor {
        SoloActor::Primary
    }

    fn non_lead_actor(_state: &SoloState) -> SoloActor {
        SoloActor::Primary
    }

    fn on_hex_entered(
        state: &mut SoloState,
        actor: SoloActor,
        coord: HexCoord,
        card_mask: u16,
    ) -> bool {
        if let SoloArchetypeConfig::UsurpersWake {
            rival_board_mode, ..
        } = &state.config.archetype
            && *rival_board_mode != RivalBoardMode::OffBoardMarket
        {
            return on_maze_rival::on_hex_entered_on_maze_rival(state, actor, coord, card_mask);
        }
        on_hex_entered_usurpers_offboard(state, actor, coord, card_mask)
    }

    fn on_hazard_hit(state: &mut SoloState) -> bool {
        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
            uw.hazard_debt += 1;
            if matches!(
                state.config.archetype,
                SoloArchetypeConfig::UsurpersWake {
                    win_race_target: Some(_),
                    ..
                }
            ) {
                uw.score_points = (uw.score_points - 1).max(0);
            }
        }
        false
    }

    fn on_restless_violation(state: &mut SoloState) {
        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
            uw.hazard_debt += 1;
            let burn_cards = if let SoloArchetypeConfig::UsurpersWake {
                win_race_target: Some(_),
                restless_burn_cards,
                ..
            } = state.config.archetype
            {
                restless_burn_cards.max(1)
            } else {
                0
            };
            for _ in 0..burn_cards {
                if let Some(c) = draw_top(state) {
                    state.discard_pile.push(c);
                } else {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                    };
                    break;
                }
            }
        }
    }

    fn end_of_turn(state: &mut SoloState) -> bool {
        let is_offboard = matches!(
            state.config.archetype,
            SoloArchetypeConfig::UsurpersWake {
                rival_board_mode: RivalBoardMode::OffBoardMarket,
                ..
            }
        );
        if is_offboard {
            end_of_turn_usurpers_offboard(state)
        } else {
            on_maze_rival::end_of_turn_on_maze_rival(state)
        }
    }

    fn on_deck_or_clock_empty(state: &SoloState, is_separate_clock: bool) -> SoloOutcome {
        if let (
            SoloArchetypeConfig::UsurpersWake {
                net_target,
                win_race_target: None,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) = (&state.config.archetype, &state.mode)
        {
            let net = uw.player_claimed.len() as i16 - uw.hazard_debt;
            let won = net > uw.rival_claimed.len() as i16 && net >= *net_target;
            return if won {
                SoloOutcome::Victory
            } else {
                SoloOutcome::Defeat(SoloDefeatReason::RivalBeatTarget)
            };
        }
        default_empty_outcome(is_separate_clock)
    }

    fn push_charm_actions(state: &SoloState, out: &mut Vec<SoloAction>, verbatim_only: bool) {
        if let SoloArchetypeConfig::UsurpersWake {
            rival_board_mode, ..
        } = &state.config.archetype
            && *rival_board_mode != RivalBoardMode::OffBoardMarket
        {
            on_maze_rival::push_charm_on_maze_rival(state, out);
        } else if !verbatim_only {
            out.push(SoloAction::PowerCharmRivalBounce);
        }
    }

    fn push_command_actions(state: &SoloState, out: &mut Vec<SoloAction>, verbatim_only: bool) {
        if let ArchetypeState::UsurpersWake(uw) = &state.mode {
            if uw.rival_pawn.is_some() {
                on_maze_rival::push_command_on_maze_rival(out);
            } else if !verbatim_only {
                actions::push_command_usurpers_offboard(uw, out);
            }
        }
    }

    fn push_philosophy_actions(state: &SoloState, out: &mut Vec<SoloAction>) {
        actions::push_philosophy_usurpers(state, out);
    }

    fn on_charm_dir(state: &mut SoloState, _hunter_idx: u8, edge: EdgeIdx) {
        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
            uw.rival_edge = edge % 6;
            uw.rival_edge_locked_this_turn = true;
        }
    }

    fn command_pawn_params(state: &mut SoloState, _target: SoloActor) -> (u8, bool) {
        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
            uw.rival_command_moved_this_turn = true;
        }
        (5u8, true)
    }

    fn on_sanctuary_activated(state: &mut SoloState) {
        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
            match &state.config.archetype {
                SoloArchetypeConfig::UsurpersWake {
                    rival_sanctuary: RivalSanctuaryMode::Embargo,
                    ..
                } => uw.rival_embargoed_this_turn = true,
                SoloArchetypeConfig::UsurpersWake {
                    rival_sanctuary: RivalSanctuaryMode::Freeze,
                    ..
                } => uw.rival_frozen_this_turn = true,
                SoloArchetypeConfig::TheOtherYou { .. }
                | SoloArchetypeConfig::ShadowHunt { .. }
                | SoloArchetypeConfig::PatronTour { .. } => {}
            }
        }
    }

    fn apply_philosophy_swap(state: &mut SoloState, hand_card_id: CardId, slot: u8) {
        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
            let s = slot as usize;
            if uw.slots.get(s).is_some_and(Option::is_some)
                && let Some(pos) = state.hand.iter().position(|&c| c == hand_card_id)
            {
                state.hand.remove(pos);
                if let Some(o) = uw.slots[s].replace(hand_card_id) {
                    state.hand.push(o);
                }
            }
        }
    }

    fn validate_pawns_after_rollover(state: &mut SoloState, playmat: Option<PlaymatSpec>) {
        if let ArchetypeState::UsurpersWake(uw) = &state.mode
            && let Some(rp) = uw.rival_pawn
            && !is_valid_tile_pos(&state.board, &state.cards, rp.pos)
            && let Some(e) =
                best_connected_explorer_on(&state.board, &state.cards, rp.pos.coord, playmat)
            && let ArchetypeState::UsurpersWake(uw_mut) = &mut state.mode
        {
            uw_mut.rival_pawn = Some(e);
        }
    }

    fn start_turn_phase(_state: &SoloState) -> Option<SoloPhase> {
        None
    }

    fn lead_move_cadence(_state: &SoloState, after: AfterSoloMove) -> (u8, AfterSoloMove) {
        (5u8, after)
    }

    fn append_tier1_placement_anchors(
        state: &SoloState,
        playmat: Option<PlaymatSpec>,
        tier1: &mut CoordSet8,
    ) {
        if let (
            SoloArchetypeConfig::UsurpersWake {
                rival_board_mode, ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) = (&state.config.archetype, &state.mode)
            && *rival_board_mode != RivalBoardMode::OffBoardMarket
            && let Some(rp) = uw.rival_pawn
        {
            if let Some(ec) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge, playmat).1 {
                tier1.push(ec);
            }
            if let Some((_, Some(nec))) =
                predict_next_sightline_ray_with_overlay(state, BoardOverlay2::None)
            {
                tier1.push(nec);
            }
        }
    }

    fn cumulative_score(state: &SoloState) -> i32 {
        let (
            SoloArchetypeConfig::UsurpersWake {
                win_race_target, ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) = (&state.config.archetype, &state.mode)
        else {
            return 0;
        };
        if win_race_target.is_some() {
            i32::from(uw.score_points)
        } else {
            uw.player_claimed.len() as i32 - i32::from(uw.hazard_debt)
        }
    }

    fn target_points(config: &SoloConfig) -> u32 {
        match &config.archetype {
            SoloArchetypeConfig::UsurpersWake {
                net_target,
                win_race_target,
                ..
            } => win_race_target.map_or((*net_target).max(1) as u32, |wt| u32::from(wt).max(1)),
            SoloArchetypeConfig::TheOtherYou { .. }
            | SoloArchetypeConfig::ShadowHunt { .. }
            | SoloArchetypeConfig::PatronTour { .. } => 1,
        }
    }
}
