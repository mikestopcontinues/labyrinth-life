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

/// Sets up the starting board, Explorer, and archetype-specific state from a shuffled `pool`.
pub fn setup_archetype(
    config: &crate::config::SoloConfig,
    cards: &[CardDef],
    pool: &mut Vec<CardId>,
) -> Result<(BoardMap, ExplorerState, ArchetypeState, SoloPhase), String> {
    let mut board = BoardMap::new();
    let playmat = config.common.board.playmat_spec();
    let geom = config.common.board;

    let take_card = |pool: &mut Vec<CardId>| -> Result<CardId, String> {
        if pool.is_empty() {
            return Err("shuffled playable pool exhausted during setup".into());
        }
        Ok(pool.remove(0))
    };

    // Place center card at (0,0).
    let center_id = take_card(pool)?;
    place_setup_card(&mut board, center_id, HexCoord::ORIGIN, 0);

    // Starting 7-card flower (or 3-card line if starting_flower == false).
    if config.common.starting_flower {
        for edge in ALL_EDGES {
            let cid = take_card(pool)?;
            let coord = neighbor_coord(HexCoord::ORIGIN, edge);
            let rot = find_connecting_rotation(&board, cards, cid, coord, playmat);
            place_setup_card(&mut board, cid, coord, rot);
        }
    } else {
        for edge in [0u8, 3u8] {
            let cid = take_card(pool)?;
            let coord = neighbor_coord(HexCoord::ORIGIN, edge);
            let rot = find_connecting_rotation(&board, cards, cid, coord, playmat);
            place_setup_card(&mut board, cid, coord, rot);
        }
    }

    let default_explorer = best_connected_explorer_on(&board, cards, HexCoord::ORIGIN, playmat)
        .ok_or_else(|| "center card has no valid explorer position".to_string())?;

    let mut initial_phase = match config.common.turn_order {
        lablife_rules::types::TurnOrderMode::MoveThenPlay => SoloPhase::Move {
            actor: SoloActor::Primary,
            steps_remaining: 5,
            kind: crate::types::MoveKind::Normal,
            after: AfterSoloMove::PlayCard,
            start_coord: default_explorer.pos.coord,
            hit_hazard_this_move: false,
            entered_other_hex_this_move: false,
        },
        lablife_rules::types::TurnOrderMode::PlayThenMove => SoloPhase::PlayCard {
            is_greed_bonus: false,
            greed_depth: 0,
        },
        lablife_rules::types::TurnOrderMode::ChoicePerTurn => SoloPhase::ChooseTurnOrder,
    };

    match &config.archetype {
        SoloArchetypeConfig::TheOtherYou {
            cadence,
            lives,
            choose_lead,
            follow_steps,
            ..
        } => {
            let c_a = neighbor_coord(HexCoord::ORIGIN, 0);
            let c_b = neighbor_coord(HexCoord::ORIGIN, 3);
            let exp_a = best_connected_explorer_on(&board, cards, c_a, playmat)
                .unwrap_or(default_explorer);
            let exp_b = best_connected_explorer_on(&board, cards, c_b, playmat)
                .unwrap_or(default_explorer);
            let goal_a = take_card(pool)?;
            let goal_b = match take_disjoint_card(cards, pool, goal_a) {
                Some(c) => c,
                None => take_card(pool)?,
            };
            let lead_steps = if *cadence == crate::config::DualCadence::Both4 {
                4
            } else {
                5
            };
            let shadow_steps = (*follow_steps).min(lead_steps);
            if *choose_lead {
                initial_phase = SoloPhase::ChooseLead;
            } else if matches!(initial_phase, SoloPhase::Move { .. }) {
                initial_phase = SoloPhase::Move {
                    actor: SoloActor::Primary,
                    steps_remaining: lead_steps,
                    kind: crate::types::MoveKind::Normal,
                    after: match cadence {
                        crate::config::DualCadence::Alternate => AfterSoloMove::PlayCard,
                        crate::config::DualCadence::Both4 | crate::config::DualCadence::Both5 => {
                            AfterSoloMove::SecondExplorerMove {
                                actor: SoloActor::Partner,
                                steps: shadow_steps,
                                then_play_card: true,
                            }
                        }
                    },
                    start_coord: exp_a.pos.coord,
                    hit_hazard_this_move: false,
                    entered_other_hex_this_move: false,
                };
            }
            Ok((
                board,
                exp_a,
                ArchetypeState::OtherYou(OtherYouState {
                    partner: exp_b,
                    goal_a: Some(goal_a),
                    goal_b: Some(goal_b),
                    hits_a: 0,
                    hits_b: 0,
                    banked_a: Vec::new(),
                    banked_b: Vec::new(),
                    pending_bank_a: false,
                    pending_bank_b: false,
                    lead_is_a: true,
                    lives: *lives,
                    partner_triggered_hex: None,
                    hit_a_this_turn: false,
                    hit_b_this_turn: false,
                    used_cc_this_turn: false,
                    swapped_goals_this_turn: false,
                    synergy_triggers: 0,
                    goal_swaps: 0,
                    spent_a: false,
                    spent_b: false,
                    mentor_persona: None,
                    mentor_triggered_this_turn: false,
                    mentor_triggers: 0,
                }),
                initial_phase,
            ))
        }
        SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            torches,
            open_goal_count,
            ..
        } => {
            let n_goals = (*open_goal_count as usize).max(1);
            let mut goals = Vec::with_capacity(n_goals);
            for _ in 0..n_goals {
                goals.push(Some(take_card(pool)?));
            }
            let mut hunters = Vec::with_capacity(*hunter_count as usize);
            let h0_coord = neighbor_coord(HexCoord::ORIGIN, 0);
            let h0_pos = best_connected_explorer_on(&board, cards, h0_coord, playmat)
                .ok_or_else(|| "no valid hunter 0 position".to_string())?;
            hunters.push(HunterPawn {
                pos: h0_pos,
                triggered_devour: false,
                moved_last_turn: false,
                idle_turns: 0,
                mislead_edge: None,
                command_moved_this_turn: false,
                gaze_edge: 3, // Starts at neighbor(0), facing toward (0,0) along edge 3.
                gaze_locked_this_turn: false,
                stunned: false,
            });
            if *hunter_count >= 2 {
                let h1_coord = neighbor_coord(HexCoord::ORIGIN, 3);
                let h1_pos = best_connected_explorer_on(&board, cards, h1_coord, playmat)
                    .ok_or_else(|| "no valid hunter 1 position".to_string())?;
                hunters.push(HunterPawn {
                    pos: h1_pos,
                    triggered_devour: false,
                    moved_last_turn: false,
                    idle_turns: 0,
                    mislead_edge: None,
                    command_moved_this_turn: false,
                    gaze_edge: 0, // Starts at neighbor(3), facing toward (0,0) along edge 0.
                    gaze_locked_this_turn: false,
                    stunned: false,
                });
            }
            Ok((
                board,
                default_explorer,
                ArchetypeState::ShadowHunt(ShadowHuntState {
                    hunters,
                    goals,
                    goal_hits: vec![0; n_goals],
                    banked_goals: Vec::new(),
                    points: 0,
                    torches: *torches,
                    wall_phase_parity: false,
                    stalker_persona: None,
                    dares_scored: 0,
                    dared_this_turn: false,
                    dared_bounty_this_turn: false,
                    banked_this_turn: false,
                    bounties_scored: 0,
                    gaze_strikes: 0,
                    blood_scent_strikes: 0,
                }),
                initial_phase,
            ))
        }
        SoloArchetypeConfig::DevilsArithmetic {
            sub_mode,
            tribute_split,
            lives,
            contract_law,
            ..
        } => {
            let c0 = take_card(pool)?;
            let c1 = take_card(pool)?;
            let c2 = take_card(pool)?;
            let contracts = [c0, c1, c2];
            let mut tribute_piles: [Vec<CardId>; 3] = [Vec::new(), Vec::new(), Vec::new()];
            let mut tribute_counts = [0u8; 3];
            let mut locked_power = [None; 3];
            if *sub_mode == ArithmeticSubMode::ExactTribute {
                for (i, &cnt) in tribute_split.iter().enumerate() {
                    tribute_counts[i] = cnt;
                    for _ in 0..cnt {
                        tribute_piles[i].push(take_card(pool)?);
                    }
                    if *contract_law == ArithmeticContractLaw::FinePrint && cnt == 1 {
                        locked_power[i] = Some(cards[(contracts[i] as usize) - 1].powers[1]);
                    }
                }
                let all_equal =
                    tribute_split[0] == tribute_split[1] && tribute_split[1] == tribute_split[2];
                if !all_equal {
                    initial_phase = SoloPhase::SetupAssignTributes;
                }
            }
            Ok((
                board,
                default_explorer,
                ArchetypeState::DevilsArithmetic(DevilsArithmeticState {
                    contracts,
                    tribute_counts,
                    tribute_piles,
                    contradiction_scores: [0, 0, 0],
                    role_offset: 0,
                    lives: *lives,
                    overpay_events: 0,
                    locked_power,
                    turn_locked_power: [None; 3],
                    muted_slot: None,
                    dividend_used: [false; 3],
                    pending_dividend_cards: Vec::new(),
                }),
                initial_phase,
            ))
        }
        SoloArchetypeConfig::NoHonorAmongThieves {
            sub_mode,
            escapes,
            lives,
            ..
        } => {
            if *sub_mode == HeistSubMode::WatchmanSpotlight {
                let (exp, nh_state) = heist_watchman::setup_heist_watchman(
                    &board,
                    cards,
                    playmat,
                    pool,
                    default_explorer,
                )?;
                if let SoloPhase::Move { start_coord, .. } = &mut initial_phase {
                    *start_coord = exp.pos.coord;
                }
                return Ok((board, exp, ArchetypeState::NoHonor(nh_state), initial_phase));
            }
            let goal = take_card(pool)?;
            Ok((
                board,
                default_explorer,
                ArchetypeState::NoHonor(NoHonorState {
                    goal: Some(goal),
                    haul: Vec::new(),
                    bank: Vec::new(),
                    delve: 0,
                    bank_points: 0,
                    escapes_remaining: *escapes,
                    lives: *lives,
                    cased_this_turn: false,
                    escaped_this_turn: false,
                    concealed_power: None,
                    busts: 0,
                    max_haul_seen: 0,
                    cash_out_sizes: Vec::new(),
                    vault_slots: Vec::new(),
                    watchman: None,
                    watchman_edge: 0,
                    watchman_locked_this_turn: false,
                    watchman_command_moved_this_turn: false,
                    watchman_confiscations: 0,
                    stashed_this_turn: false,
                }),
                initial_phase,
            ))
        }
        SoloArchetypeConfig::UsurpersWake {
            market_width,
            rival_board_mode,
            ..
        } => {
            if *rival_board_mode != RivalBoardMode::OffBoardMarket {
                let (exp, uw_state) = on_maze_rival::setup_on_maze_rival(
                    &board,
                    cards,
                    playmat,
                    pool,
                    *market_width,
                    default_explorer,
                )?;
                if let SoloPhase::Move { start_coord, .. } = &mut initial_phase {
                    *start_coord = exp.pos.coord;
                }
                return Ok((board, exp, ArchetypeState::UsurpersWake(uw_state), initial_phase));
            }
            let w = *market_width as usize;
            let mut slots = Vec::with_capacity(w);
            for _ in 0..w {
                slots.push(Some(take_card(pool)?));
            }
            Ok((
                board,
                default_explorer,
                ArchetypeState::UsurpersWake(UsurpersWakeState {
                    slots,
                    protected_this_turn: vec![false; w],
                    pending_refill: vec![false; w],
                    rival_slot: 0,
                    rival_dir_right: true,
                    player_claimed: Vec::new(),
                    rival_claimed: Vec::new(),
                    hazard_debt: 0,
                    claims_this_turn: 0,
                    rival_frozen_this_turn: false,
                    rival_embargoed_this_turn: false,
                    rival_steals: 0,
                    rival_denials: 0,
                    usurper_persona: None,
                    rival_stunned: false,
                    rival_stunned_pending: false,
                    denied_rival_this_turn: false,
                    lead_streak: 0,
                    obsession_triggers: 0,
                    ended_by_coup: false,
                    rival_pawn: None,
                    rival_edge: 0,
                    rival_edge_locked_this_turn: false,
                    rival_command_moved_this_turn: false,
                    score_points: 0,
                    spotlight_heists: 0,
                    spotlight_catches: 0,
                }),
                initial_phase,
            ))
        }
        SoloArchetypeConfig::PatronTour {
            open_commissions, ..
        } => {
            let (exp, pt_state) = patron_tour::setup_patron_tour(
                &board,
                cards,
                playmat,
                pool,
                *open_commissions,
                config.common.starting_flower,
                default_explorer,
            )?;
            if let SoloPhase::Move { start_coord, .. } = &mut initial_phase {
                *start_coord = exp.pos.coord;
            }
            Ok((board, exp, ArchetypeState::PatronTour(pt_state), initial_phase))
        }
        SoloArchetypeConfig::TheFerryman {
            travel_allowance, ..
        } => {
            let goal = take_card(pool)?;
            let passenger_coord = neighbor_coord(HexCoord::ORIGIN, 0);
            let dest_coord = neighbor_coord(HexCoord::ORIGIN, 3);
            Ok((
                board,
                default_explorer,
                ArchetypeState::Ferryman(FerrymanState {
                    goal: Some(goal),
                    passenger_coord,
                    dest_coord,
                    carrying: false,
                    validation_mask: 0,
                    delivered_fares: Vec::new(),
                    travel_allowance: *travel_allowance,
                    last_placed_coord: None,
                    prev_turn_placed_coord: None,
                    delivered_this_turn: false,
                    total_pickups: 0,
                    total_validations: 0,
                }),
                initial_phase,
            ))
        }
        SoloArchetypeConfig::OuroborosHex {
            gate_ring,
            filter_single_exit_gates,
            lives,
            ..
        } => {
            if *gate_ring == crate::config::GateRing::Radius3 {
                for ac in ouroboros_r3_arm_coords() {
                    let cid = take_card(pool)?;
                    let rot = find_connecting_rotation(&board, cards, cid, ac, playmat);
                    place_setup_card(&mut board, cid, ac, rot);
                }
            }
            let gate_coords = ouroboros_gate_coords(*gate_ring);
            for gc in gate_coords {
                let mut picked_idx: Option<(usize, u8)> = None;
                for (idx, &cid) in pool.iter().enumerate() {
                    if *filter_single_exit_gates
                        && !gate_has_usable_through_route(&cards[(cid as usize) - 1].tiles)
                    {
                        continue;
                    }
                    if let Some(rot) = find_gate_setup_rotation(&board, cards, cid, gc, geom) {
                        picked_idx = Some((idx, rot));
                        break;
                    }
                }
                let (cid, rot) = if let Some((idx, r)) = picked_idx {
                    (pool.remove(idx), r)
                } else if *filter_single_exit_gates
                    && let Some(idx) = pool
                        .iter()
                        .position(|&c| gate_has_usable_through_route(&cards[(c as usize) - 1].tiles))
                {
                    let cid = pool.remove(idx);
                    let r = find_connecting_rotation(&board, cards, cid, gc, playmat);
                    (cid, r)
                } else {
                    let cid = take_card(pool)?;
                    let r = find_connecting_rotation(&board, cards, cid, gc, playmat);
                    (cid, r)
                };
                place_setup_card(&mut board, cid, gc, rot);
            }
            let goal = take_card(pool)?;
            Ok((
                board,
                default_explorer,
                ArchetypeState::Ouroboros(OuroborosState {
                    goal: Some(goal),
                    gate_coords,
                    lives: *lives,
                    circuit_complete: false,
                    circuit_length_cards: 0,
                    reward_available: false,
                    reward_used_this_turn: false,
                }),
                initial_phase,
            ))
        }
    }
}

fn take_disjoint_card(cards: &[CardDef], pool: &mut Vec<CardId>, avoid: CardId) -> Option<CardId> {
    let idx = pool.iter().position(|&c| !shares_any_power(cards, c, avoid))?;
    Some(pool.remove(idx))
}
