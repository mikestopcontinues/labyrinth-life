use super::{SoloMode, SoloModeHooks, default_empty_outcome};
use crate::board::{
    CoordSet8, best_connected_explorer_on, predict_next_sightline_ray_with_overlay, sightline_ray,
};
use crate::config::{SoloArchetypeConfig, SoloConfig};
use crate::error::SoloError;
use crate::modes::patron_tour;
use crate::types::{
    AfterSoloMove, ArchetypeState, SoloAction, SoloActor, SoloOutcome, SoloPhase, SoloState,
};
use lablife_rules::graph::{BoardOverlay2, is_valid_tile_pos};
use lablife_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, HexCoord, PlaymatSpec,
};

pub struct PatronTourMode;

impl SoloModeHooks for PatronTourMode {
    const MODE: SoloMode = SoloMode::PatronTour;

    fn setup(
        config: &SoloConfig,
        board: &BoardMap,
        cards: &[CardDef],
        playmat: Option<PlaymatSpec>,
        pool: &mut Vec<CardId>,
        default_explorer: ExplorerState,
        initial_phase: &mut SoloPhase,
    ) -> Result<(ExplorerState, ArchetypeState), SoloError> {
        let SoloArchetypeConfig::PatronTour {
            open_commissions, ..
        } = &config.archetype
        else {
            return Err(SoloError::InvalidSetupPosition(
                "mismatched PatronTour config",
            ));
        };
        let (exp, pt_state) = patron_tour::setup_patron_tour(
            board,
            cards,
            playmat,
            pool,
            *open_commissions,
            config.common.starting_flower,
            default_explorer,
        )?;
        if let SoloPhase::Move { start_coord, .. } = initial_phase {
            *start_coord = exp.pos.coord;
        }
        Ok((exp, ArchetypeState::PatronTour(pt_state)))
    }

    fn deal_reserve_persona(
        config: &SoloConfig,
        _cards: &[CardDef],
        mode: &mut ArchetypeState,
        unseen_reserve: &mut Vec<CardId>,
    ) {
        if let (
            SoloArchetypeConfig::PatronTour {
                taste_persona: true,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) = (&config.archetype, mode)
        {
            pt.taste_persona = unseen_reserve.pop();
        }
    }

    fn active_goal_power_mask(state: &SoloState) -> u16 {
        let ArchetypeState::PatronTour(pt) = &state.mode else {
            return 0;
        };
        pt.commissions
            .iter()
            .flatten()
            .fold(0u16, |acc, &c| acc | state.card(c).power_mask())
    }

    fn objective_anchors(state: &SoloState, anchors: &mut Vec<HexCoord>) {
        if let ArchetypeState::PatronTour(pt) = &state.mode {
            let playmat = state.config.common.board.playmat_spec();
            anchors.push(pt.patron.pos.coord);
            let (_, ext) =
                sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge, playmat);
            if let Some(ec) = ext {
                anchors.push(ec);
            }
        }
    }

    fn has_swappable_goal(_state: &SoloState, _actor: SoloActor) -> bool {
        // Audit Loop 5 [HIGH-4]: zero-penalty Void bumps in PatronTour must NOT grant free Commission mulligans!
        false
    }

    fn replace_active_goal(state: &mut SoloState, _actor: SoloActor, new_card_id: CardId) {
        if let ArchetypeState::PatronTour(pt) = &mut state.mode
            && let Some(idx) = pt.commissions.iter().position(Option::is_some)
        {
            if let Some(old) = pt.commissions[idx].replace(new_card_id) {
                state.discard_pile.push(old);
            }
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
        patron_tour::on_hex_entered_patron_tour(state, actor, coord, card_mask)
    }

    fn on_hazard_hit(_state: &mut SoloState) -> bool {
        false
    }

    fn on_restless_violation(state: &mut SoloState) {
        patron_tour::on_restless_patron_tour(state);
    }

    fn end_of_turn(state: &mut SoloState) -> bool {
        patron_tour::end_of_turn_patron_tour(state)
    }

    fn on_deck_or_clock_empty(_state: &SoloState, is_separate_clock: bool) -> SoloOutcome {
        default_empty_outcome(is_separate_clock)
    }

    fn push_charm_actions(state: &SoloState, out: &mut Vec<SoloAction>, _verbatim_only: bool) {
        patron_tour::push_charm_patron_tour(state, out);
    }

    fn push_command_actions(_state: &SoloState, out: &mut Vec<SoloAction>, _verbatim_only: bool) {
        patron_tour::push_command_patron_tour(out);
    }

    fn push_philosophy_actions(state: &SoloState, out: &mut Vec<SoloAction>) {
        patron_tour::push_philosophy_patron_tour(state, out);
    }

    fn on_charm_dir(state: &mut SoloState, _hunter_idx: u8, edge: EdgeIdx) {
        if let ArchetypeState::PatronTour(pt) = &mut state.mode {
            pt.patron_edge = edge % 6;
            pt.patron_locked_this_turn = true;
        }
    }

    fn command_pawn_params(state: &mut SoloState, _target: SoloActor) -> (u8, bool) {
        if let ArchetypeState::PatronTour(pt) = &mut state.mode {
            pt.patron_command_moved_this_turn = true;
        }
        (5u8, true)
    }

    fn on_sanctuary_activated(_state: &mut SoloState) {}

    fn apply_philosophy_swap(state: &mut SoloState, hand_card_id: CardId, slot: u8) {
        if let ArchetypeState::PatronTour(pt) = &mut state.mode {
            let s = slot as usize;
            if pt.commissions.get(s).is_some_and(Option::is_some)
                && let Some(pos) = state.hand.iter().position(|&c| c == hand_card_id)
            {
                state.hand.remove(pos);
                if let Some(o) = pt.commissions[s].replace(hand_card_id) {
                    state.hand.push(o);
                }
            }
        }
    }

    fn validate_pawns_after_rollover(state: &mut SoloState, playmat: Option<PlaymatSpec>) {
        if let ArchetypeState::PatronTour(pt) = &state.mode
            && !is_valid_tile_pos(&state.board, &state.cards, pt.patron.pos)
            && let Some(e) =
                best_connected_explorer_on(&state.board, &state.cards, pt.patron.pos.coord, playmat)
            && let ArchetypeState::PatronTour(pt_mut) = &mut state.mode
        {
            pt_mut.patron = e;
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
        if let ArchetypeState::PatronTour(pt) = &state.mode {
            if let Some(ec) =
                sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge, playmat).1
            {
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
        match &state.mode {
            ArchetypeState::PatronTour(pt) => i32::from(pt.points),
            ArchetypeState::OtherYou(_)
            | ArchetypeState::ShadowHunt(_)
            | ArchetypeState::UsurpersWake(_) => 0,
        }
    }

    fn target_points(config: &SoloConfig) -> u32 {
        match &config.archetype {
            SoloArchetypeConfig::PatronTour { target_points, .. } => (*target_points).max(1) as u32,
            SoloArchetypeConfig::TheOtherYou { .. }
            | SoloArchetypeConfig::ShadowHunt { .. }
            | SoloArchetypeConfig::UsurpersWake { .. } => 1,
        }
    }
}
