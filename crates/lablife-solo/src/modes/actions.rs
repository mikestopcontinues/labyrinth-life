#![allow(unused_imports)]
use super::{on_maze_rival, patron_tour};
use super::queries::{active_goal_actor, lead_actor, non_lead_actor};
use crate::config::{
    HunterMotion, RivalBoardMode, ShadowPredatorMode, SoloArchetypeConfig,
};
use crate::types::{ArchetypeState, SoloAction, SoloActor, SoloState};
use lablife_rules::graph::resolve_outer_neighbor;
use lablife_rules::hex::ALL_EDGES;
use lablife_rules::types::Facing;


/// Mode-specific `Charm` legal actions (`ModeVerb` or `VerbatimPawn`).
pub fn push_charm_actions(state: &SoloState, out: &mut Vec<SoloAction>) {
    match state.config.common.charm_command {
        crate::config::CharmCommandTreatment::StripDeck91
        | crate::config::CharmCommandTreatment::DeadCharmCommand => return,
        crate::config::CharmCommandTreatment::CursedSelf => {
            let lead_exp = crate::engine::get_actor_explorer(state, lead_actor(state));
            out.push(SoloAction::PowerCuriosity {
                facing: lead_exp.facing.flip(),
            });
            return;
        }
        crate::config::CharmCommandTreatment::VerbatimPawn => {
            push_verbatim_pawn_charm(state, out);
            return;
        }
        crate::config::CharmCommandTreatment::ModeVerb => {}
    }

    match (&state.config.archetype, &state.mode) {
        (SoloArchetypeConfig::TheOtherYou { .. }, ArchetypeState::OtherYou(_))
        | (SoloArchetypeConfig::ShadowHunt { .. }, ArchetypeState::ShadowHunt(_))
        | (SoloArchetypeConfig::PatronTour { .. }, ArchetypeState::PatronTour(_)) => {
            push_verbatim_pawn_charm(state, out);
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                rival_board_mode, ..
            },
            ArchetypeState::UsurpersWake(_),
        ) if *rival_board_mode != RivalBoardMode::OffBoardMarket => {
            on_maze_rival::push_charm_on_maze_rival(state, out);
        }
        (SoloArchetypeConfig::UsurpersWake { .. }, ArchetypeState::UsurpersWake(_)) => {
            out.push(SoloAction::PowerCharmRivalBounce);
        }
        _ => {}
    }
}

fn push_verbatim_pawn_charm(state: &SoloState, out: &mut Vec<SoloAction>) {
    match (&state.config.archetype, &state.mode) {
        (SoloArchetypeConfig::TheOtherYou { .. }, ArchetypeState::OtherYou(oy)) => {
            let target = non_lead_actor(state);
            let cur_facing = match target {
                SoloActor::Primary => state.explorer.facing,
                SoloActor::Partner => oy.partner.facing,
                SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => Facing::In,
            };
            // Drop 50% no-op option: Charm strictly flips partner facing!
            out.push(SoloAction::PowerCharmPawn {
                target,
                facing: cur_facing.flip(),
            });
        }
        (SoloArchetypeConfig::PatronTour { .. }, ArchetypeState::PatronTour(_)) => {
            patron_tour::push_charm_patron_tour(state, out);
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                rival_board_mode, ..
            },
            ArchetypeState::UsurpersWake(_),
        ) if *rival_board_mode != RivalBoardMode::OffBoardMarket => {
            on_maze_rival::push_charm_on_maze_rival(state, out);
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                hunter_motion,
                predator_mode,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            if *predator_mode == ShadowPredatorMode::TheGaze {
                // Rotate Hunter's physical Gaze arrow to any of the other 5 facings!
                for (i, h) in sh.hunters.iter().enumerate() {
                    for edge in ALL_EDGES {
                        if edge != h.gaze_edge {
                            out.push(SoloAction::PowerCharmHunterDir {
                                hunter_idx: i as u8,
                                edge,
                            });
                        }
                    }
                }
                return;
            }
            match hunter_motion {
                HunterMotion::PathFollow { .. } => {
                    for (i, h) in sh.hunters.iter().enumerate() {
                        out.push(SoloAction::PowerCharmPawn {
                            target: SoloActor::Hunter(i as u8),
                            facing: h.pos.facing.flip(),
                        });
                    }
                }
                HunterMotion::WallPhaseHalfPerTurn
                | HunterMotion::LoudTriggeredOneHex
                | HunterMotion::AlwaysOneHexToward
                | HunterMotion::ScoreTriggeredOneHex
                | HunterMotion::ClockworkPursue => {
                    let playmat = state.config.common.board.playmat_spec();
                    for (i, h) in sh.hunters.iter().enumerate() {
                        let hc = h.pos.pos.coord;
                        for edge in ALL_EDGES {
                            let (nc, _) = resolve_outer_neighbor(hc, edge, playmat);
                            if state.board.contains_key(&nc) && nc != state.explorer.pos.coord {
                                out.push(SoloAction::PowerCharmHunterDir {
                                    hunter_idx: i as u8,
                                    edge,
                                });
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

/// Mode-specific `Command` legal actions.
pub fn push_command_actions(state: &SoloState, out: &mut Vec<SoloAction>) {
    match state.config.common.charm_command {
        crate::config::CharmCommandTreatment::StripDeck91
        | crate::config::CharmCommandTreatment::DeadCharmCommand => return,
        crate::config::CharmCommandTreatment::CursedSelf => {
            // Deterministic 3-step forward push with fixed portal priority (no chirality!).
            out.push(SoloAction::PowerCommandSprint);
            return;
        }
        crate::config::CharmCommandTreatment::VerbatimPawn => {
            match &state.mode {
                ArchetypeState::OtherYou(_) => {
                    out.push(SoloAction::PowerCommandPawn {
                        target: non_lead_actor(state),
                    });
                }
                ArchetypeState::ShadowHunt(sh) => {
                    for i in 0..sh.hunters.len() {
                        out.push(SoloAction::PowerCommandPawn {
                            target: SoloActor::Hunter(i as u8),
                        });
                    }
                }
                ArchetypeState::PatronTour(_) => {
                    patron_tour::push_command_patron_tour(out);
                }
                ArchetypeState::UsurpersWake(uw) => {
                    if uw.rival_pawn.is_some() {
                        on_maze_rival::push_command_on_maze_rival(out);
                    }
                }
            }
            return;
        }
        crate::config::CharmCommandTreatment::ModeVerb => {}
    }

    match (&state.config.archetype, &state.mode) {
        (SoloArchetypeConfig::TheOtherYou { .. }, ArchetypeState::OtherYou(_)) => {
            out.push(SoloAction::PowerCommandPawn {
                target: non_lead_actor(state),
            });
        }
        (SoloArchetypeConfig::ShadowHunt { .. }, ArchetypeState::ShadowHunt(sh)) => {
            for i in 0..sh.hunters.len() {
                out.push(SoloAction::PowerCommandPawn {
                    target: SoloActor::Hunter(i as u8),
                });
            }
        }
        (SoloArchetypeConfig::PatronTour { .. }, ArchetypeState::PatronTour(_)) => {
            patron_tour::push_command_patron_tour(out);
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                rival_board_mode, ..
            },
            ArchetypeState::UsurpersWake(_),
        ) if *rival_board_mode != RivalBoardMode::OffBoardMarket => {
            on_maze_rival::push_command_on_maze_rival(out);
        }
        (SoloArchetypeConfig::UsurpersWake { .. }, ArchetypeState::UsurpersWake(uw)) => {
            for s in 0..uw.slots.len() {
                if s != uw.rival_slot as usize {
                    out.push(SoloAction::PowerCommandRivalPlace {
                        slot: s as u8,
                        swap_others: false,
                    });
                }
                if uw.slots.len() >= 3 {
                    out.push(SoloAction::PowerCommandRivalPlace {
                        slot: s as u8,
                        swap_others: true,
                    });
                }
            }
        }
        _ => {}
    }
}

/// Legal `Philosophy` actions.
pub fn push_philosophy_actions(state: &SoloState, out: &mut Vec<SoloAction>) {
    match &state.mode {
        ArchetypeState::UsurpersWake(uw) => {
            if uw.rival_pawn.is_some() {
                on_maze_rival::push_philosophy_on_maze_rival(state, out);
            } else if uw
                .slots
                .get(uw.rival_slot as usize)
                .is_some_and(Option::is_some)
            {
                for &hc in &state.hand {
                    out.push(SoloAction::PowerPhilosophy {
                        hand_card_id: hc,
                        slot: uw.rival_slot,
                    });
                }
            }
        }
        ArchetypeState::PatronTour(_) => {
            patron_tour::push_philosophy_patron_tour(state, out);
        }
        ArchetypeState::ShadowHunt(sh) => {
            if state.draw_pile.is_empty() {
                return;
            }
            for (s, g) in sh.goals.iter().enumerate() {
                if g.is_some() {
                    for &hc in &state.hand {
                        out.push(SoloAction::PowerPhilosophy {
                            hand_card_id: hc,
                            slot: s as u8,
                        });
                    }
                }
            }
        }
        ArchetypeState::OtherYou(_) => {
            if state.draw_pile.is_empty() || active_goal_actor(state).is_none() {
                return;
            }
            for &hc in &state.hand {
                out.push(SoloAction::PowerPhilosophy {
                    hand_card_id: hc,
                    slot: 0,
                });
            }
        }
    }
}
