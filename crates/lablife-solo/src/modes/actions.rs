#![allow(unused_imports)]
use super::{heist_watchman, on_maze_rival, patron_tour};
use super::queries::{
    active_goal_actor, active_goal_power_mask, check_other_you_reunion, has_swappable_goal,
    lead_actor, non_lead_actor, objective_anchors, record_scored_coord, record_scored_telemetry,
    replace_active_goal,
};
use crate::board::{
    best_connected_explorer_on, choose_hunter_branch, discard_hex_with_stack,
    explorer_sightline_edge, find_connecting_rotation, find_gate_setup_rotation,
    find_hunter_relocation, find_hunter_relocation_min_dist, first_valid_explorer_on,
    gate_has_usable_through_route, is_on_sightline, occupied_or_pinned_coords,
    ouroboros_gate_coords, ouroboros_r3_arm_coords, place_setup_card, sightline_ray,
    solo_step_explorer, verify_ouroboros_circuit,
};
use crate::cards::{draw_top, mark_top_known, shares_any_power};
use crate::config::{
    ArithmeticContractLaw, ArithmeticPhilosophyMode, ArithmeticSubMode, ArithmeticVerbSet,
    CasingBonus, ClockCoupling, ExtractionZone, FerryValidation, HeistSubMode, HunterMotion,
    HunterRelocation, NextDestRule, OtherYouSynergy, OuroborosReward, OverpayPenalty,
    RivalBoardMode, RivalMotion, ShadowPredatorMode, SoloArchetypeConfig, StalkerBountyMode,
    StrikeSeverity, TwinCollisionRule, UsurperCoupRule, UsurperObsession,
};
use crate::types::{
    AfterSoloMove, ArchetypeState, DevilsArithmeticState, FerrymanState, HunterPawn,
    MarketTarget, NoHonorState, OtherYouState, OuroborosState, ShadowHuntState, SoloAction,
    SoloActor, SoloDefeatReason, SoloOutcome, SoloPhase, SoloState, UsurpersWakeState,
};
use lablife_rules::graph::StepOutcome;
use lablife_rules::hex::{hex_distance, neighbor_coord, ALL_EDGES};
use lablife_rules::types::{BoardMap, CardDef, CardId, ExplorerState, Facing, HexCoord, Power};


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
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode: HeistSubMode::WatchmanSpotlight,
                ..
            },
            ArchetypeState::NoHonor(_),
        ) => {
            heist_watchman::push_charm_heist_watchman(state, out);
        }
        (
            SoloArchetypeConfig::DevilsArithmetic {
                sub_mode, verb_set, ..
            },
            ArchetypeState::DevilsArithmetic(da),
        ) => match sub_mode {
            ArithmeticSubMode::ExactTribute => match verb_set {
                ArithmeticVerbSet::LegacySwapAndSplit => {
                    // Swap ANY two unequal Tribute stacks (even shifting a 0-Poison seal onto a scarce
                    // contract in [0,0,k] endgames!) — eliminates 4<->4 no-ops and compulsory 180-deg flips.
                    for (a, b) in [(0u8, 1u8), (0, 2), (1, 2)] {
                        if da.tribute_counts[a as usize] != da.tribute_counts[b as usize] {
                            out.push(SoloAction::PowerCharmSwapTributes {
                                slot_a: a,
                                slot_b: b,
                            });
                        }
                    }
                }
                ArithmeticVerbSet::MuteAndSwapContracts => {
                    for slot in 0..3u8 {
                        out.push(SoloAction::PowerCharmMuteContract { slot });
                    }
                }
                ArithmeticVerbSet::LockPowerAndTransferTribute => {
                    for slot in 0..3u8 {
                        for p in state.card(da.contracts[slot as usize]).powers {
                            out.push(SoloAction::PowerCharmLockContractPower { slot, power: p });
                        }
                    }
                }
            },
            ArithmeticSubMode::ContradictionRotate => {
                out.push(SoloAction::PowerCharmRotateContracts { delta: 1 });
                out.push(SoloAction::PowerCharmRotateContracts { delta: -1 });
            }
        },
        (SoloArchetypeConfig::NoHonorAmongThieves { .. }, ArchetypeState::NoHonor(nh)) => {
            if state.draw_pile.len() >= 2 {
                out.push(SoloAction::PowerCharmPeekTop2);
            }
            let haul_mask = nh
                .haul
                .iter()
                .fold(0u16, |acc, &c| acc | state.card(c).power_mask());
            for p in Power::ALL {
                if (haul_mask & p.bit()) != 0 {
                    out.push(SoloAction::PowerCharmConcealPower { power: p });
                }
            }
        }
        (SoloArchetypeConfig::UsurpersWake { .. }, ArchetypeState::UsurpersWake(_)) => {
            out.push(SoloAction::PowerCharmRivalBounce);
        }
        (
            SoloArchetypeConfig::TheFerryman { min_separation, .. },
            ArchetypeState::Ferryman(f),
        ) => {
            push_ferry_move_actions(state, f, *min_separation, 1, out);
        }
        (SoloArchetypeConfig::OuroborosHex { .. }, ArchetypeState::Ouroboros(ob)) => {
            let playmat = state.config.common.board.playmat_spec();
            for (gi, &gc) in ob.gate_coords.iter().enumerate() {
                if gc == state.explorer.pos.coord {
                    continue;
                }
                let Some(placed) = state.board.get(&gc) else {
                    continue;
                };
                for delta in [1i8, -1i8] {
                    let rot = ((placed.rotation as i8 + delta).rem_euclid(6)) as u8;
                    if crate::engine::rotation_preserves_connectivity(state, gc, rot, playmat) {
                        out.push(SoloAction::PowerCharmRotateGate {
                            gate_idx: gi as u8,
                            delta,
                        });
                    }
                }
            }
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
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode: HeistSubMode::WatchmanSpotlight,
                ..
            },
            ArchetypeState::NoHonor(_),
        ) => {
            heist_watchman::push_charm_heist_watchman(state, out);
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
                    for (i, h) in sh.hunters.iter().enumerate() {
                        let hc = h.pos.pos.coord;
                        for edge in ALL_EDGES {
                            let nc = neighbor_coord(hc, edge);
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
                ArchetypeState::NoHonor(nh) if nh.watchman.is_some() => {
                    heist_watchman::push_command_heist_watchman(out);
                }
                ArchetypeState::DevilsArithmetic(_)
                | ArchetypeState::NoHonor(_)
                | ArchetypeState::Ferryman(_)
                | ArchetypeState::Ouroboros(_) => {}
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
        (
            SoloArchetypeConfig::DevilsArithmetic {
                sub_mode, verb_set, ..
            },
            ArchetypeState::DevilsArithmetic(da),
        ) => match sub_mode {
            ArithmeticSubMode::ExactTribute => match verb_set {
                ArithmeticVerbSet::LegacySwapAndSplit => {
                    out.push(SoloAction::PowerCommandSplitMove);
                }
                ArithmeticVerbSet::MuteAndSwapContracts => {
                    for (a, b) in [(0u8, 1u8), (0, 2), (1, 2)] {
                        out.push(SoloAction::PowerCommandSwapContracts {
                            slot_a: a,
                            slot_b: b,
                        });
                    }
                }
                ArithmeticVerbSet::LockPowerAndTransferTribute => {
                    for from in 0..3u8 {
                        if da.tribute_counts[from as usize] == 0 {
                            continue;
                        }
                        for to in 0..3u8 {
                            if from != to {
                                out.push(SoloAction::PowerCommandTransferTribute {
                                    from_slot: from,
                                    to_slot: to,
                                });
                            }
                        }
                    }
                }
            },
            ArithmeticSubMode::ContradictionRotate => {
                out.push(SoloAction::PowerCommandSwapGateTaboo);
            }
        },
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode: HeistSubMode::WatchmanSpotlight,
                ..
            },
            ArchetypeState::NoHonor(_),
        ) => {
            heist_watchman::push_command_heist_watchman(out);
        }
        (SoloArchetypeConfig::NoHonorAmongThieves { .. }, ArchetypeState::NoHonor(_)) => {
            out.push(SoloAction::PowerCommandSprint);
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
        (
            SoloArchetypeConfig::TheFerryman { min_separation, .. },
            ArchetypeState::Ferryman(f),
        ) => {
            push_ferry_move_actions(state, f, *min_separation, 2, out);
        }
        (SoloArchetypeConfig::OuroborosHex { .. }, ArchetypeState::Ouroboros(ob)) => {
            for (gi, &gc) in ob.gate_coords.iter().enumerate() {
                if let Some(placed) = state.board.get(&gc) {
                    for we in ALL_EDGES {
                        let t = lablife_rules::graph::get_world_tile_type(
                            placed,
                            &state.cards,
                            we,
                        );
                        if t.has_outer_portal() {
                            out.push(SoloAction::PowerCommandTeleportGate {
                                gate_idx: gi as u8,
                                portal_edge: we,
                            });
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn push_ferry_move_actions(
    state: &SoloState,
    f: &FerrymanState,
    min_sep: i16,
    max_dist: i16,
    out: &mut Vec<SoloAction>,
) {
    let targets: &[(MarketTarget, HexCoord, HexCoord)] = if f.carrying {
        &[(MarketTarget::Destination, f.dest_coord, f.passenger_coord)]
    } else {
        &[
            (MarketTarget::Passenger, f.passenger_coord, f.dest_coord),
            (MarketTarget::Destination, f.dest_coord, f.passenger_coord),
        ]
    };
    for &(mt, curr, other) in targets {
        for placed in state.board.values() {
            let c = placed.coord;
            if c == curr || c == state.explorer.pos.coord || c == other {
                continue;
            }
            let step_d = hex_distance(curr, c);
            if step_d >= 1 && step_d <= max_dist && hex_distance(c, other) >= min_sep {
                if max_dist == 1 {
                    out.push(SoloAction::PowerCharmFerryMove {
                        target: mt,
                        coord: c,
                    });
                } else {
                    out.push(SoloAction::PowerCommandFerryMove2 {
                        target: mt,
                        coord: c,
                    });
                }
            }
        }
    }
}

/// Legal `Philosophy` actions.
pub fn push_philosophy_actions(state: &SoloState, out: &mut Vec<SoloAction>) {
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::DevilsArithmetic {
                philosophy_mode, ..
            },
            ArchetypeState::DevilsArithmetic(_),
        ) => match philosophy_mode {
            ArithmeticPhilosophyMode::SwapWithHandKeepCount => {
                for &hc in &state.hand {
                    for slot in 0..3u8 {
                        out.push(SoloAction::PowerPhilosophy {
                            hand_card_id: hc,
                            slot,
                        });
                    }
                }
            }
            ArithmeticPhilosophyMode::PermuteTwoContractsKeepCounts => {
                for (a, b) in [(0u8, 1u8), (0, 2), (1, 2)] {
                    out.push(SoloAction::PowerPhilosophyPermute {
                        slot_a: a,
                        slot_b: b,
                    });
                }
            }
        },
        (_, ArchetypeState::UsurpersWake(uw)) => {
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
        (_, ArchetypeState::PatronTour(_)) => {
            patron_tour::push_philosophy_patron_tour(state, out);
        }
        (_, ArchetypeState::NoHonor(nh)) if nh.watchman.is_some() => {
            heist_watchman::push_philosophy_heist_watchman(state, out);
        }
        (_, ArchetypeState::ShadowHunt(sh)) => {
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
        _ => {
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
