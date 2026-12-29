use super::{SoloMode, SoloModeHooks, default_empty_outcome};
use crate::board::{CoordSet8, sightline_ray};
use crate::cards::{draw_top, shares_any_power};
use crate::config::{ShadowPredatorMode, SoloArchetypeConfig, SoloConfig};
use crate::error::SoloError;
use crate::modes::actions;
use crate::modes::end_turn::end_of_turn_shadow_hunt;
use crate::modes::entry::on_hex_entered_shadow_hunt;
use crate::modes::setup::setup_shadow_hunt;
use crate::types::{
    AfterSoloMove, ArchetypeState, SoloAction, SoloActor, SoloOutcome, SoloPhase, SoloState,
};
use lablife_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, HexCoord, PlaymatSpec,
};

pub struct ShadowHuntMode;

impl SoloModeHooks for ShadowHuntMode {
    const MODE: SoloMode = SoloMode::ShadowHunt;

    fn setup(
        config: &SoloConfig,
        board: &BoardMap,
        cards: &[CardDef],
        playmat: Option<PlaymatSpec>,
        pool: &mut Vec<CardId>,
        default_explorer: ExplorerState,
        _initial_phase: &mut SoloPhase,
    ) -> Result<(ExplorerState, ArchetypeState), SoloError> {
        setup_shadow_hunt(config, board, cards, playmat, pool, default_explorer)
    }

    fn deal_reserve_persona(
        config: &SoloConfig,
        cards: &[CardDef],
        mode: &mut ArchetypeState,
        unseen_reserve: &mut Vec<CardId>,
    ) {
        if let (
            SoloArchetypeConfig::ShadowHunt {
                stalker_signature,
                stalker_stun_on_match,
                open_goal_count,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) = (&config.archetype, mode)
            && (*stalker_signature || *stalker_stun_on_match)
        {
            let pick_idx = if *open_goal_count == 1
                && let Some(Some(goal_id)) = sh.goals.first()
            {
                unseen_reserve
                    .iter()
                    .rposition(|&c| !shares_any_power(cards, c, *goal_id))
                    .or_else(|| unseen_reserve.len().checked_sub(1))
            } else {
                unseen_reserve.len().checked_sub(1)
            };
            if let Some(idx) = pick_idx {
                sh.stalker_persona = Some(unseen_reserve.remove(idx));
            }
        }
    }

    fn active_goal_power_mask(state: &SoloState) -> u16 {
        let ArchetypeState::ShadowHunt(sh) = &state.mode else {
            return 0;
        };
        sh.goals
            .iter()
            .flatten()
            .fold(0u16, |acc, &id| acc | state.card(id).power_mask())
    }

    fn objective_anchors(state: &SoloState, anchors: &mut Vec<HexCoord>) {
        if let ArchetypeState::ShadowHunt(sh) = &state.mode {
            for h in &sh.hunters {
                anchors.push(h.pos.pos.coord);
            }
        }
    }

    fn has_swappable_goal(state: &SoloState, _actor: SoloActor) -> bool {
        matches!(&state.mode, ArchetypeState::ShadowHunt(sh) if sh.goals.iter().any(Option::is_some))
    }

    fn replace_active_goal(state: &mut SoloState, _actor: SoloActor, new_card_id: CardId) {
        let ArchetypeState::ShadowHunt(sh) = &mut state.mode else {
            state.discard_pile.push(new_card_id);
            return;
        };
        let target_slot = sh
            .goals
            .iter()
            .enumerate()
            .filter(|(_, g)| g.is_some())
            .min_by_key(|&(i, _)| (sh.goal_hits.get(i).copied().unwrap_or(0), i))
            .map(|(i, _)| i);
        if let Some(s) = target_slot {
            if let Some(old) = sh.goals[s].replace(new_card_id) {
                state.discard_pile.push(old);
            }
            sh.goal_hits[s] = 0;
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
        on_hex_entered_shadow_hunt(state, actor, coord, card_mask)
    }

    fn on_hazard_hit(state: &mut SoloState) -> bool {
        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
            sh.points = (sh.points - 1).max(0);
        }
        false
    }

    fn on_restless_violation(state: &mut SoloState) {
        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
            sh.points = (sh.points - 1).max(0);
        }
    }

    fn end_of_turn(state: &mut SoloState) -> bool {
        end_of_turn_shadow_hunt(state)
    }

    fn on_deck_or_clock_empty(_state: &SoloState, is_separate_clock: bool) -> SoloOutcome {
        default_empty_outcome(is_separate_clock)
    }

    fn push_charm_actions(state: &SoloState, out: &mut Vec<SoloAction>, _verbatim_only: bool) {
        actions::push_charm_shadow_hunt(state, out);
    }

    fn push_command_actions(state: &SoloState, out: &mut Vec<SoloAction>, _verbatim_only: bool) {
        if let ArchetypeState::ShadowHunt(sh) = &state.mode {
            for i in 0..sh.hunters.len() {
                out.push(SoloAction::PowerCommandPawn {
                    target: SoloActor::Hunter(i as u8),
                });
            }
        }
    }

    fn push_philosophy_actions(state: &SoloState, out: &mut Vec<SoloAction>) {
        actions::push_philosophy_shadow_hunt(state, out);
    }

    fn on_charm_dir(state: &mut SoloState, hunter_idx: u8, edge: EdgeIdx) {
        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
            let is_gaze = matches!(
                state.config.archetype,
                SoloArchetypeConfig::ShadowHunt {
                    predator_mode: ShadowPredatorMode::TheGaze,
                    ..
                }
            );
            if let Some(h) = sh.hunters.get_mut(hunter_idx as usize) {
                if is_gaze {
                    h.gaze_edge = edge % 6;
                    h.gaze_locked_this_turn = true;
                } else {
                    h.mislead_edge = Some(edge % 6);
                }
            }
        }
    }

    fn command_pawn_params(state: &mut SoloState, target: SoloActor) -> (u8, bool) {
        if let (SoloActor::Hunter(hi), ArchetypeState::ShadowHunt(sh)) = (target, &mut state.mode)
            && let Some(h) = sh.hunters.get_mut(hi as usize)
        {
            h.command_moved_this_turn = true;
            h.mislead_edge = None;
        }
        (5u8, true)
    }

    fn on_sanctuary_activated(_state: &mut SoloState) {}

    fn apply_philosophy_swap(state: &mut SoloState, hand_card_id: CardId, slot: u8) {
        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
            let s = slot as usize;
            if sh.goals.get(s).is_some_and(Option::is_some)
                && let Some(pos) = state.hand.iter().position(|&c| c == hand_card_id)
            {
                state.hand.remove(pos);
                if let Some(old) = sh.goals[s].replace(hand_card_id) {
                    state.discard_pile.push(old);
                }
                sh.goal_hits[s] = 0;
                if let Some(c) = draw_top(state) {
                    state.hand.push(c);
                }
            }
        }
    }

    fn validate_pawns_after_rollover(_state: &mut SoloState, _playmat: Option<PlaymatSpec>) {}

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
            SoloArchetypeConfig::ShadowHunt {
                predator_mode: ShadowPredatorMode::TheGaze,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) = (&state.config.archetype, &state.mode)
        {
            for h in &sh.hunters {
                if let Some(ec) =
                    sightline_ray(&state.board, h.pos.pos.coord, h.gaze_edge, playmat).1
                {
                    tier1.push(ec);
                }
            }
        }
    }

    fn cumulative_score(state: &SoloState) -> i32 {
        match &state.mode {
            ArchetypeState::ShadowHunt(sh) => i32::from(sh.points),
            ArchetypeState::OtherYou(_)
            | ArchetypeState::UsurpersWake(_)
            | ArchetypeState::PatronTour(_) => 0,
        }
    }

    fn target_points(config: &SoloConfig) -> u32 {
        match &config.archetype {
            SoloArchetypeConfig::ShadowHunt { target_points, .. } => (*target_points).max(1) as u32,
            SoloArchetypeConfig::TheOtherYou { .. }
            | SoloArchetypeConfig::UsurpersWake { .. }
            | SoloArchetypeConfig::PatronTour { .. } => 1,
        }
    }
}
