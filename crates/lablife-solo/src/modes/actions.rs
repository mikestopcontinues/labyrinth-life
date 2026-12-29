use super::dispatch::non_lead_actor;
use super::on_maze_rival;
use super::queries::active_goal_actor;
use crate::config::{HunterMotion, ShadowPredatorMode, SoloArchetypeConfig};
use crate::types::{ArchetypeState, SoloAction, SoloActor, SoloState, UsurpersWakeState};
use lablife_rules::graph::resolve_outer_neighbor;
use lablife_rules::hex::ALL_EDGES;
use lablife_rules::types::Facing;

pub(super) fn push_charm_other_you(state: &SoloState, out: &mut Vec<SoloAction>) {
    if let ArchetypeState::OtherYou(oy) = &state.mode {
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
}

pub(super) fn push_charm_shadow_hunt(state: &SoloState, out: &mut Vec<SoloAction>) {
    if let (
        SoloArchetypeConfig::ShadowHunt {
            hunter_motion,
            predator_mode,
            ..
        },
        ArchetypeState::ShadowHunt(sh),
    ) = (&state.config.archetype, &state.mode)
    {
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
}

pub(super) fn push_command_usurpers_offboard(uw: &UsurpersWakeState, out: &mut Vec<SoloAction>) {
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

pub(super) fn push_philosophy_usurpers(state: &SoloState, out: &mut Vec<SoloAction>) {
    if let ArchetypeState::UsurpersWake(uw) = &state.mode {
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
}

pub(super) fn push_philosophy_shadow_hunt(state: &SoloState, out: &mut Vec<SoloAction>) {
    if state.draw_pile.is_empty() {
        return;
    }
    if let ArchetypeState::ShadowHunt(sh) = &state.mode {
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
}

pub(super) fn push_philosophy_other_you(state: &SoloState, out: &mut Vec<SoloAction>) {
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
