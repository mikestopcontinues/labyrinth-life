use super::{SoloMode, SoloModeHooks, default_empty_outcome, non_lead_actor};
use crate::board::{CoordSet8, best_connected_explorer_on, explorer_sightline_edge, sightline_ray};
use crate::cards::draw_top;
use crate::config::{DualCadence, OtherYouSynergy, SoloArchetypeConfig, SoloConfig};
use crate::error::SoloError;
use crate::modes::actions;
use crate::modes::end_turn::end_of_turn_other_you;
use crate::modes::entry::on_hex_entered_other_you;
use crate::modes::queries::active_goal_actor;
use crate::modes::setup::setup_other_you;
use crate::types::{
    AfterSoloMove, ArchetypeState, SoloAction, SoloActor, SoloDefeatReason, SoloOutcome, SoloPhase,
    SoloState,
};
use lablife_rules::graph::is_valid_tile_pos;
use lablife_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, HexCoord, PlaymatSpec,
};

pub struct TheOtherYouMode;

impl SoloModeHooks for TheOtherYouMode {
    const MODE: SoloMode = SoloMode::TheOtherYou;

    fn setup(
        config: &SoloConfig,
        board: &BoardMap,
        cards: &[CardDef],
        playmat: Option<PlaymatSpec>,
        pool: &mut Vec<CardId>,
        default_explorer: ExplorerState,
        initial_phase: &mut SoloPhase,
    ) -> Result<(ExplorerState, ArchetypeState), SoloError> {
        setup_other_you(
            config,
            board,
            cards,
            playmat,
            pool,
            default_explorer,
            initial_phase,
        )
    }

    fn deal_reserve_persona(
        config: &SoloConfig,
        _cards: &[CardDef],
        mode: &mut ArchetypeState,
        unseen_reserve: &mut Vec<CardId>,
    ) {
        if let (
            SoloArchetypeConfig::TheOtherYou {
                mentor_persona,
                muse_on_bank,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) = (&config.archetype, mode)
            && (*mentor_persona || *muse_on_bank)
        {
            oy.mentor_persona = unseen_reserve.pop();
        }
    }

    fn active_goal_power_mask(state: &SoloState) -> u16 {
        let ArchetypeState::OtherYou(oy) = &state.mode else {
            return 0;
        };
        let g = if oy.lead_is_a {
            oy.goal_a.or(oy.goal_b)
        } else {
            oy.goal_b.or(oy.goal_a)
        };
        g.map_or(0, |id| state.card(id).power_mask())
    }

    fn objective_anchors(state: &SoloState, anchors: &mut Vec<HexCoord>) {
        if let ArchetypeState::OtherYou(oy) = &state.mode {
            anchors.push(oy.partner.pos.coord);
        }
    }

    fn has_swappable_goal(state: &SoloState, actor: SoloActor) -> bool {
        let ArchetypeState::OtherYou(oy) = &state.mode else {
            return false;
        };
        match actor {
            SoloActor::Primary => oy.goal_a.is_some(),
            SoloActor::Partner => oy.goal_b.is_some(),
            SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => false,
        }
    }

    fn replace_active_goal(state: &mut SoloState, actor: SoloActor, new_card_id: CardId) {
        let ArchetypeState::OtherYou(oy) = &mut state.mode else {
            state.discard_pile.push(new_card_id);
            return;
        };
        match actor {
            SoloActor::Primary if oy.goal_a.is_some() => {
                if let Some(old) = oy.goal_a.replace(new_card_id) {
                    state.discard_pile.push(old);
                }
                oy.hits_a = 0;
                oy.pending_bank_a = false;
            }
            SoloActor::Partner if oy.goal_b.is_some() => {
                if let Some(old) = oy.goal_b.replace(new_card_id) {
                    state.discard_pile.push(old);
                }
                oy.hits_b = 0;
                oy.pending_bank_b = false;
            }
            SoloActor::Primary
            | SoloActor::Partner
            | SoloActor::Hunter(_)
            | SoloActor::Rival
            | SoloActor::Patron => {
                state.discard_pile.push(new_card_id);
            }
        }
    }

    fn lead_actor(state: &SoloState) -> SoloActor {
        if let ArchetypeState::OtherYou(oy) = &state.mode
            && !oy.lead_is_a
        {
            SoloActor::Partner
        } else {
            SoloActor::Primary
        }
    }

    fn non_lead_actor(state: &SoloState) -> SoloActor {
        if let ArchetypeState::OtherYou(oy) = &state.mode
            && oy.lead_is_a
        {
            SoloActor::Partner
        } else {
            SoloActor::Primary
        }
    }

    fn on_hex_entered(
        state: &mut SoloState,
        actor: SoloActor,
        coord: HexCoord,
        card_mask: u16,
    ) -> bool {
        on_hex_entered_other_you(state, actor, coord, card_mask)
    }

    fn on_hazard_hit(state: &mut SoloState) -> bool {
        let oy_zero_death = matches!(
            state.config.archetype,
            SoloArchetypeConfig::TheOtherYou {
                zero_death_burn_cards,
                ..
            } if zero_death_burn_cards > 0
        );
        if oy_zero_death {
            if let Some(c) = draw_top(state) {
                state.discard_pile.push(c);
            } else {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                };
                return true;
            }
        } else if let ArchetypeState::OtherYou(oy) = &mut state.mode {
            oy.lives = oy.lives.saturating_sub(1);
            if oy.lives == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                };
                return true;
            }
        }
        false
    }

    fn on_restless_violation(state: &mut SoloState) {
        let oy_burn = if let SoloArchetypeConfig::TheOtherYou {
            zero_death_burn_cards,
            ..
        } = state.config.archetype
        {
            zero_death_burn_cards
        } else {
            0
        };
        if oy_burn > 0 {
            for _ in 0..oy_burn {
                if let Some(c) = draw_top(state) {
                    state.discard_pile.push(c);
                } else {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                    };
                    break;
                }
            }
        } else if let ArchetypeState::OtherYou(oy) = &mut state.mode {
            oy.lives = oy.lives.saturating_sub(1);
            if oy.lives == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                };
            }
        }
    }

    fn end_of_turn(state: &mut SoloState) -> bool {
        end_of_turn_other_you(state)
    }

    fn on_deck_or_clock_empty(_state: &SoloState, is_separate_clock: bool) -> SoloOutcome {
        default_empty_outcome(is_separate_clock)
    }

    fn push_charm_actions(state: &SoloState, out: &mut Vec<SoloAction>, _verbatim_only: bool) {
        actions::push_charm_other_you(state, out);
    }

    fn push_command_actions(state: &SoloState, out: &mut Vec<SoloAction>, _verbatim_only: bool) {
        out.push(SoloAction::PowerCommandPawn {
            target: non_lead_actor(state),
        });
    }

    fn push_philosophy_actions(state: &SoloState, out: &mut Vec<SoloAction>) {
        actions::push_philosophy_other_you(state, out);
    }

    fn on_charm_dir(_state: &mut SoloState, _hunter_idx: u8, _edge: EdgeIdx) {}

    fn command_pawn_params(state: &mut SoloState, _target: SoloActor) -> (u8, bool) {
        if let SoloArchetypeConfig::TheOtherYou { cadence, .. } = &state.config.archetype {
            match cadence {
                DualCadence::Both5 => (5u8, true),
                DualCadence::Both4 | DualCadence::Alternate => (3u8, true),
            }
        } else {
            (5u8, true)
        }
    }

    fn on_sanctuary_activated(_state: &mut SoloState) {}

    fn apply_philosophy_swap(state: &mut SoloState, hand_card_id: CardId, _slot: u8) {
        if let Some(goal_actor) = active_goal_actor(state)
            && let Some(pos) = state.hand.iter().position(|&c| c == hand_card_id)
        {
            state.hand.remove(pos);
            Self::replace_active_goal(state, goal_actor, hand_card_id);
            if let Some(c) = draw_top(state) {
                state.hand.push(c);
            }
        }
    }

    fn validate_pawns_after_rollover(state: &mut SoloState, playmat: Option<PlaymatSpec>) {
        if let ArchetypeState::OtherYou(oy) = &state.mode
            && !is_valid_tile_pos(&state.board, &state.cards, oy.partner.pos)
            && let Some(e) = best_connected_explorer_on(
                &state.board,
                &state.cards,
                oy.partner.pos.coord,
                playmat,
            )
            && let ArchetypeState::OtherYou(oy_mut) = &mut state.mode
        {
            oy_mut.partner = e;
        }
    }

    fn start_turn_phase(state: &SoloState) -> Option<SoloPhase> {
        matches!(
            state.config.archetype,
            SoloArchetypeConfig::TheOtherYou {
                choose_lead: true,
                ..
            }
        )
        .then_some(SoloPhase::ChooseLead)
    }

    fn lead_move_cadence(state: &SoloState, after: AfterSoloMove) -> (u8, AfterSoloMove) {
        let SoloArchetypeConfig::TheOtherYou {
            cadence,
            follow_steps,
            ..
        } = &state.config.archetype
        else {
            return (5u8, after);
        };
        match cadence {
            DualCadence::Both5 => (
                5u8,
                match after {
                    AfterSoloMove::EndTurn => AfterSoloMove::SecondExplorerMove {
                        actor: non_lead_actor(state),
                        steps: (*follow_steps).min(5),
                        then_play_card: false,
                    },
                    AfterSoloMove::PlayCard => AfterSoloMove::SecondExplorerMove {
                        actor: non_lead_actor(state),
                        steps: (*follow_steps).min(5),
                        then_play_card: true,
                    },
                    other @ (AfterSoloMove::ChoosePower { .. }
                    | AfterSoloMove::FinishPower { .. }
                    | AfterSoloMove::SecondExplorerMove { .. }) => other,
                },
            ),
            DualCadence::Both4 => (
                4u8,
                match after {
                    AfterSoloMove::EndTurn => AfterSoloMove::SecondExplorerMove {
                        actor: non_lead_actor(state),
                        steps: (*follow_steps).min(4),
                        then_play_card: false,
                    },
                    AfterSoloMove::PlayCard => AfterSoloMove::SecondExplorerMove {
                        actor: non_lead_actor(state),
                        steps: (*follow_steps).min(4),
                        then_play_card: true,
                    },
                    other @ (AfterSoloMove::ChoosePower { .. }
                    | AfterSoloMove::FinishPower { .. }
                    | AfterSoloMove::SecondExplorerMove { .. }) => other,
                },
            ),
            DualCadence::Alternate => (5u8, after),
        }
    }

    fn append_tier1_placement_anchors(
        state: &SoloState,
        playmat: Option<PlaymatSpec>,
        tier1: &mut CoordSet8,
    ) {
        if let (
            SoloArchetypeConfig::TheOtherYou {
                synergy: OtherYouSynergy::TwinSightline,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) = (&state.config.archetype, &state.mode)
        {
            if let Some(ec) = sightline_ray(
                &state.board,
                state.explorer.pos.coord,
                explorer_sightline_edge(state.explorer),
                playmat,
            )
            .1
            {
                tier1.push(ec);
            }
            if let Some(ec) = sightline_ray(
                &state.board,
                oy.partner.pos.coord,
                explorer_sightline_edge(oy.partner),
                playmat,
            )
            .1
            {
                tier1.push(ec);
            }
        }
    }

    fn cumulative_score(state: &SoloState) -> i32 {
        let (
            SoloArchetypeConfig::TheOtherYou {
                goal_entries_to_bank,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) = (&state.config.archetype, &state.mode)
        else {
            return 0;
        };
        let banked_total = (oy.banked_a.len() + oy.banked_b.len()) as i32;
        banked_total * i32::from(*goal_entries_to_bank)
            + i32::from(oy.hits_a)
            + i32::from(oy.hits_b)
    }

    fn target_points(config: &SoloConfig) -> u32 {
        let SoloArchetypeConfig::TheOtherYou {
            goal_entries_to_bank,
            goal_quota_each,
            ..
        } = &config.archetype
        else {
            return 1;
        };
        u32::from(*goal_entries_to_bank)
            .saturating_mul(u32::from(*goal_quota_each))
            .saturating_mul(2)
            .max(1)
    }
}
