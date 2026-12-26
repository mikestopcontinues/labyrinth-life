pub mod heist_watchman;
pub mod on_maze_rival;
pub mod patron_tour;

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
use labyrinth_rules::graph::StepOutcome;
use labyrinth_rules::hex::{hex_distance, neighbor_coord, ALL_EDGES};
use labyrinth_rules::types::{BoardMap, CardDef, CardId, ExplorerState, Facing, HexCoord, Power};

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
        labyrinth_rules::types::TurnOrderMode::MoveThenPlay => SoloPhase::Move {
            actor: SoloActor::Primary,
            steps_remaining: 5,
            kind: crate::types::MoveKind::Normal,
            after: AfterSoloMove::PlayCard,
            start_coord: default_explorer.pos.coord,
            hit_hazard_this_move: false,
            entered_other_hex_this_move: false,
        },
        labyrinth_rules::types::TurnOrderMode::PlayThenMove => SoloPhase::PlayCard {
            is_greed_bonus: false,
            greed_depth: 0,
        },
        labyrinth_rules::types::TurnOrderMode::ChoicePerTurn => SoloPhase::ChooseTurnOrder,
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

/// Active goal power bitmask for `Faith` / erosion / heuristics.
pub fn active_goal_power_mask(state: &SoloState) -> u16 {
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            let g = if oy.lead_is_a {
                oy.goal_a.or(oy.goal_b)
            } else {
                oy.goal_b.or(oy.goal_a)
            };
            g.map_or(0, |id| state.card(id).power_mask())
        }
        ArchetypeState::ShadowHunt(sh) => sh
            .goals
            .iter()
            .flatten()
            .fold(0u16, |acc, &id| acc | state.card(id).power_mask()),
        ArchetypeState::DevilsArithmetic(da) => da
            .contracts
            .iter()
            .fold(0u16, |acc, &c| acc | state.card(c).power_mask()),
        ArchetypeState::NoHonor(nh) => {
            if nh.vault_slots.is_empty() {
                nh.goal.map_or(0, |id| state.card(id).power_mask())
            } else {
                nh.vault_slots
                    .iter()
                    .flatten()
                    .fold(0u16, |acc, &id| acc | state.card(id).power_mask())
            }
        }
        ArchetypeState::UsurpersWake(uw) => uw
            .slots
            .iter()
            .flatten()
            .fold(0u16, |acc, &c| acc | state.card(c).power_mask()),
        ArchetypeState::PatronTour(pt) => pt
            .commissions
            .iter()
            .flatten()
            .fold(0u16, |acc, &c| acc | state.card(c).power_mask()),
        ArchetypeState::Ferryman(f) => f.goal.map_or(0, |id| state.card(id).power_mask()),
        ArchetypeState::Ouroboros(ob) => ob.goal.map_or(0, |id| state.card(id).power_mask()),
    }
}

/// Objective coordinates anchoring placement / Stealth candidate truncation (fixes M4!).
pub fn objective_anchors(state: &SoloState) -> Vec<HexCoord> {
    let mut anchors = Vec::with_capacity(8);
    anchors.push(state.explorer.pos.coord);
    match &state.mode {
        ArchetypeState::OtherYou(oy) => anchors.push(oy.partner.pos.coord),
        ArchetypeState::ShadowHunt(sh) => {
            for h in &sh.hunters {
                anchors.push(h.pos.pos.coord);
            }
        }
        ArchetypeState::NoHonor(nh) => {
            anchors.push(HexCoord::ORIGIN);
            if let Some(w) = nh.watchman {
                anchors.push(w.pos.coord);
            }
        }
        ArchetypeState::Ferryman(f) => {
            anchors.push(if f.carrying {
                f.dest_coord
            } else {
                f.passenger_coord
            });
            anchors.push(f.dest_coord);
        }
        ArchetypeState::Ouroboros(ob) => anchors.extend_from_slice(&ob.gate_coords),
        ArchetypeState::UsurpersWake(uw) => {
            if let Some(rp) = uw.rival_pawn {
                anchors.push(rp.pos.coord);
                if matches!(
                    state.config.archetype,
                    SoloArchetypeConfig::UsurpersWake {
                        auditor_spotlight: true,
                        ..
                    }
                ) {
                    // Audit Loop 5 [MEDIUM-2]: anchor `[explorer, rival, ext]` (omitting occupied ray
                    // tiles so off-axis empty cells beside the ray don't crowd Explorer's frontier!).
                    let (_, ext) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge);
                    if let Some(ec) = ext {
                        anchors.push(ec);
                    }
                }
            }
        }
        ArchetypeState::PatronTour(pt) => {
            anchors.push(pt.patron.pos.coord);
            let (_, ext) = if matches!(
                state.config.archetype,
                SoloArchetypeConfig::PatronTour {
                    scoring: crate::config::PatronScoring::ReverseLantern,
                    ..
                }
            ) {
                sightline_ray(
                    &state.board,
                    state.explorer.pos.coord,
                    explorer_sightline_edge(state.explorer),
                )
            } else {
                sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge)
            };
            if let Some(ec) = ext {
                anchors.push(ec);
            }
        }
        ArchetypeState::DevilsArithmetic(_) => {}
    }
    anchors
}

/// Returns whether `actor` currently holds a live replaceable Goal (for Void optional swap).
pub fn has_swappable_goal(state: &SoloState, actor: SoloActor) -> bool {
    match &state.mode {
        ArchetypeState::OtherYou(oy) => match actor {
            SoloActor::Primary => oy.goal_a.is_some(),
            SoloActor::Partner => oy.goal_b.is_some(),
            SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => false,
        },
        ArchetypeState::ShadowHunt(sh) => sh.goals.iter().any(Option::is_some),
        ArchetypeState::NoHonor(nh) => nh.watchman.is_none() && nh.goal.is_some(),
        ArchetypeState::Ferryman(f) => f.goal.is_some(),
        ArchetypeState::Ouroboros(ob) => ob.goal.is_some(),
        ArchetypeState::UsurpersWake(uw) => {
            if uw.rival_pawn.is_some() {
                uw.slots.iter().any(Option::is_some)
            } else {
                uw.slots
                    .get(uw.rival_slot as usize)
                    .is_some_and(Option::is_some)
            }
        }
        // Audit Loop 5 [HIGH-4]: zero-penalty Void bumps in PatronTour must NOT grant free Commission mulligans!
        ArchetypeState::DevilsArithmetic(_) | ArchetypeState::PatronTour(_) => false,
    }
}

/// Returns the actor owning a live replaceable Goal for `PowerPhilosophy` (Audit Loop 2 M4:
/// in `OtherYou`, falls back to the non-lead Twin when the lead Twin already finished its quota).
pub fn active_goal_actor(state: &SoloState) -> Option<SoloActor> {
    let lead = lead_actor(state);
    if has_swappable_goal(state, lead) {
        return Some(lead);
    }
    let other = non_lead_actor(state);
    if other != lead && has_swappable_goal(state, other) {
        return Some(other);
    }
    None
}

pub fn replace_active_goal(state: &mut SoloState, actor: SoloActor, new_card_id: CardId) {
    match &mut state.mode {
        ArchetypeState::OtherYou(oy) => match actor {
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
        },
        ArchetypeState::ShadowHunt(sh) => {
            // Replace lowest-progress live open Goal slot (ties leftmost).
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
        ArchetypeState::NoHonor(nh) => {
            if let Some(old) = nh.goal.replace(new_card_id) {
                state.discard_pile.push(old);
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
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
        ArchetypeState::PatronTour(pt) => {
            if let Some(idx) = pt.commissions.iter().position(Option::is_some) {
                if let Some(old) = pt.commissions[idx].replace(new_card_id) {
                    state.discard_pile.push(old);
                }
            } else {
                state.discard_pile.push(new_card_id);
            }
        }
        ArchetypeState::Ferryman(f) => {
            if let Some(old) = f.goal.replace(new_card_id) {
                state.discard_pile.push(old);
            }
            f.validation_mask = 0;
        }
        ArchetypeState::Ouroboros(ob) => {
            if let Some(old) = ob.goal.replace(new_card_id) {
                state.discard_pile.push(old);
            }
        }
        ArchetypeState::DevilsArithmetic(_) => {
            state.discard_pile.push(new_card_id);
        }
    }
}

pub fn lead_actor(state: &SoloState) -> SoloActor {
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            if oy.lead_is_a {
                SoloActor::Primary
            } else {
                SoloActor::Partner
            }
        }
        ArchetypeState::ShadowHunt(_)
        | ArchetypeState::DevilsArithmetic(_)
        | ArchetypeState::NoHonor(_)
        | ArchetypeState::UsurpersWake(_)
        | ArchetypeState::Ferryman(_)
        | ArchetypeState::Ouroboros(_)
        | ArchetypeState::PatronTour(_) => SoloActor::Primary,
    }
}

pub fn non_lead_actor(state: &SoloState) -> SoloActor {
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            if oy.lead_is_a {
                SoloActor::Partner
            } else {
                SoloActor::Primary
            }
        }
        ArchetypeState::ShadowHunt(_)
        | ArchetypeState::DevilsArithmetic(_)
        | ArchetypeState::NoHonor(_)
        | ArchetypeState::UsurpersWake(_)
        | ArchetypeState::Ferryman(_)
        | ArchetypeState::Ouroboros(_)
        | ArchetypeState::PatronTour(_) => SoloActor::Primary,
    }
}

/// Clears `spent_a`/`spent_b` whenever Twins in `TheOtherYou` meet (`dist <= 1`), preventing
/// end-of-quota Reunion deadlock (Carbon High Wave-3 Review Trap B).
pub fn check_other_you_reunion(state: &mut SoloState) {
    if let ArchetypeState::OtherYou(oy) = &mut state.mode
        && hex_distance(state.explorer.pos.coord, oy.partner.pos.coord) <= 1
    {
        oy.spent_a = false;
        oy.spent_b = false;
    }
}

pub fn record_scored_coord(state: &mut SoloState, coord: HexCoord) {
    record_scored_telemetry(&mut state.telemetry, coord);
}

fn record_scored_telemetry(telemetry: &mut crate::types::SoloTelemetry, coord: HexCoord) {
    telemetry.scoring_entries += 1;
    if !telemetry.unique_scored_coords.contains(&coord) {
        telemetry.unique_scored_coords.push(coord);
    }
    telemetry.made_progress_this_turn = true;
}

struct ShadowGoalPick {
    key: (i16, u8, u8, u8, i32),
    idx: usize,
    is_dare: bool,
    will_bank: bool,
    bounty_bonus: i16,
}

/// Called whenever an Explorer enters a hex (`entered_coord: Some(coord)`).
/// Returns `true` if `WakeCollapse` should mark this hex so it crumbles when exited (fixes C5!).
pub fn on_hex_entered(state: &mut SoloState, actor: SoloActor, coord: HexCoord) -> bool {
    let Some(placed_id) = state.board.get(&coord).map(|p| p.card_id) else {
        return false;
    };
    let card_mask = state.card(placed_id).power_mask();
    let cfg = state.config.clone();
    let sanc_active = state.sanctuary_active_turn == Some(state.turn);

    match (&cfg.archetype, &mut state.mode) {
        (
            SoloArchetypeConfig::TheOtherYou {
                goal_entries_to_bank,
                goal_quota_each,
                synergy,
                collision_rule,
                zero_death_burn_cards,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            // Check twin collision first!
            let (my_coord, other_coord) = match actor {
                SoloActor::Primary => (coord, oy.partner.pos.coord),
                SoloActor::Partner => (coord, state.explorer.pos.coord),
                SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => return false,
            };
            let dist = hex_distance(my_coord, other_coord);
            // Wave-3 Spent/Reunion: meeting within dist <= 1 immediately refreshes both Twins!
            if dist <= 1 {
                oy.spent_a = false;
                oy.spent_b = false;
            }
            if my_coord == other_coord {
                match collision_rule {
                    TwinCollisionRule::LoseLife => {
                        if !sanc_active {
                            state.telemetry.partner_collisions += 1;
                            if *zero_death_burn_cards > 0 {
                                if state.draw_pile.is_empty() {
                                    state.phase = SoloPhase::GameOver {
                                        outcome: SoloOutcome::Defeat(
                                            SoloDefeatReason::DeckExhausted,
                                        ),
                                    };
                                    return false;
                                }
                                let c = state.draw_pile.remove(0);
                                state.known_top_deck_count =
                                    state.known_top_deck_count.saturating_sub(1);
                                state.known_bottom_deck_count =
                                    state.known_bottom_deck_count.min(state.draw_pile.len());
                                state.discard_pile.push(c);
                            } else {
                                if oy.lives > 0 {
                                    oy.lives -= 1;
                                }
                                if oy.lives == 0 {
                                    state.phase = SoloPhase::GameOver {
                                        outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                                    };
                                    return false;
                                }
                            }
                        }
                    }
                    TwinCollisionRule::SwapGoals => {
                        if !oy.swapped_goals_this_turn
                            && oy.goal_a.is_some()
                            && oy.goal_b.is_some()
                        {
                            std::mem::swap(&mut oy.goal_a, &mut oy.goal_b);
                            oy.swapped_goals_this_turn = true;
                            oy.goal_swaps += 1;
                        }
                    }
                }
            }
            let in_harmonic_orbit = match synergy {
                OtherYouSynergy::HarmonicOrbit | OtherYouSynergy::CrossTwinResonance => {
                    (2..=3).contains(&dist)
                }
                OtherYouSynergy::TwinSightline => {
                    let (my_exp, other_exp) = match actor {
                        SoloActor::Primary => (state.explorer, oy.partner),
                        SoloActor::Partner => (oy.partner, state.explorer),
                        SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {
                            return false;
                        }
                    };
                    let my_in_other = is_on_sightline(
                        &state.board,
                        other_coord,
                        explorer_sightline_edge(other_exp),
                        my_coord,
                    )
                    .is_some();
                    let other_in_my = is_on_sightline(
                        &state.board,
                        my_coord,
                        explorer_sightline_edge(my_exp),
                        other_coord,
                    )
                    .is_some();
                    my_in_other || other_in_my
                }
                OtherYouSynergy::None | OtherYouSynergy::InHarmony | OtherYouSynergy::BandEcho => {
                    false
                }
            };
            let eye_contact = *synergy == OtherYouSynergy::TwinSightline && {
                let (my_exp, other_exp) = match actor {
                    SoloActor::Primary => (state.explorer, oy.partner),
                    SoloActor::Partner => (oy.partner, state.explorer),
                    SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => return false,
                };
                is_on_sightline(
                    &state.board,
                    other_coord,
                    explorer_sightline_edge(other_exp),
                    my_coord,
                )
                .is_some()
                    && is_on_sightline(
                        &state.board,
                        my_coord,
                        explorer_sightline_edge(my_exp),
                        other_coord,
                    )
                    .is_some()
            };
            let hit_step: u8 = if eye_contact && !oy.mentor_triggered_this_turn {
                2
            } else {
                1
            };
            let mut scored_any = false;
            let mut used_eye_contact = false;
            // Check active Twin's own Goal (and sibling's Goal when in Harmonic Orbit / Twin Sightline!),
            // respecting Spent state (`spent_a`/`spent_b` block scoring until Reunion or sibling bank).
            let check_a = !oy.spent_a && (matches!(actor, SoloActor::Primary) || in_harmonic_orbit);
            let check_b = !oy.spent_b && (matches!(actor, SoloActor::Partner) || in_harmonic_orbit);
            if check_a
                && oy.banked_a.len() < *goal_quota_each as usize
                && !oy.pending_bank_a
                && let Some(gid) = oy.goal_a
                && (card_mask & state.cards[(gid as usize) - 1].power_mask()) != 0
                && !state.turn_scored_coords.contains(&(SoloActor::Primary, coord))
            {
                state.turn_scored_coords.push((SoloActor::Primary, coord));
                let step = if used_eye_contact { 1 } else { hit_step };
                if step >= 2 {
                    used_eye_contact = true;
                }
                oy.hits_a = oy.hits_a.saturating_add(step).min(*goal_entries_to_bank);
                if oy.hits_a >= *goal_entries_to_bank {
                    oy.pending_bank_a = true;
                }
                oy.hit_a_this_turn = true;
                if matches!(actor, SoloActor::Partner) || eye_contact {
                    oy.synergy_triggers += 1;
                }
                scored_any = true;
            }
            if check_b
                && oy.banked_b.len() < *goal_quota_each as usize
                && !oy.pending_bank_b
                && let Some(gid) = oy.goal_b
                && (card_mask & state.cards[(gid as usize) - 1].power_mask()) != 0
                && !state.turn_scored_coords.contains(&(SoloActor::Partner, coord))
            {
                state.turn_scored_coords.push((SoloActor::Partner, coord));
                let step = if used_eye_contact { 1 } else { hit_step };
                if step >= 2 {
                    used_eye_contact = true;
                }
                oy.hits_b = oy.hits_b.saturating_add(step).min(*goal_entries_to_bank);
                if oy.hits_b >= *goal_entries_to_bank {
                    oy.pending_bank_b = true;
                }
                oy.hit_b_this_turn = true;
                if matches!(actor, SoloActor::Primary) || eye_contact {
                    oy.synergy_triggers += 1;
                }
                scored_any = true;
            }
            if used_eye_contact {
                oy.mentor_triggered_this_turn = true;
                oy.mentor_triggers += 1;
            }
            if scored_any {
                state.turn_score_gained += 1;
                record_scored_coord(state, coord);
                return cfg.common.erosion == crate::config::ErosionRule::WakeCollapse;
            }
            false
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                target_points,
                goal_entries_to_bank,
                strike_severity,
                strike_relocation,
                dare_bonus,
                open_goal_count,
                stalker_bounty,
                gaze_dare,
                stalker_stun_on_match,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            if let SoloActor::Hunter(hi) = actor {
                if coord == state.explorer.pos.coord {
                    apply_hunter_strike(state, hi as usize, *strike_severity, *strike_relocation, None);
                }
                return false;
            }
            if actor != SoloActor::Primary {
                return false;
            }
            // Explorer stepping onto Hunter triggers Strike; if Explorer survives (or Sanctuary
            // repels Hunter), fall through to Goal scoring + WakeCollapse (Audit Loop 2 H2!).
            if let Some(hi) = sh.hunters.iter().position(|h| h.pos.pos.coord == coord) {
                apply_hunter_strike(state, hi, *strike_severity, *strike_relocation, None);
                if matches!(state.phase, SoloPhase::GameOver { .. }) {
                    return false;
                }
            }
            if state.turn_scored_coords.contains(&(actor, coord)) {
                return false;
            }
            let used_command = (state.turn_chain_powers_mask & Power::Command.bit()) != 0;
            // Credit AT MOST ONE open Goal slot per hex entry (fixes Wave-3 multi-goal double-score!).
            let chosen = if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                let is_dare = if *gaze_dare {
                    // Wave-4 S3 (`Gaze-Dare`): +2 pts when scoring INSIDE any unstunned Hunter's
                    // unbroken Gaze beam (zero adjacent-Dare split, zero COMMAND clawback!).
                    sh.hunters.iter().any(|h| {
                        !h.stunned
                            && is_on_sightline(&state.board, h.pos.pos.coord, h.gaze_edge, coord)
                                .is_some()
                    })
                } else {
                    *dare_bonus
                        && !used_command
                        && sh
                            .hunters
                            .iter()
                            .any(|h| hex_distance(h.pos.pos.coord, coord) == 1)
                };
                let base_gain: i16 = if is_dare { 2 } else { 1 };
                let mut best: Option<ShadowGoalPick> = None;
                for (i, slot) in sh.goals.iter().enumerate() {
                    let Some(gid) = *slot else {
                        continue;
                    };
                    if (card_mask & state.cards[(gid as usize) - 1].power_mask()) == 0 {
                        continue;
                    }
                    let cur_hits = sh.goal_hits.get(i).copied().unwrap_or(0);
                    // When open_goal_count >= 2, enforce max 1 bank/turn (skip already-capped slots).
                    let bank_blocked = *open_goal_count >= 2 && sh.banked_this_turn;
                    if bank_blocked && cur_hits >= goal_entries_to_bank.saturating_sub(1) {
                        continue;
                    }
                    let will_bank =
                        !bank_blocked && cur_hits.saturating_add(base_gain as u8) >= *goal_entries_to_bank;
                    let is_bounty_goal = sh
                        .stalker_persona
                        .is_some_and(|sp| shares_any_power(&state.cards, gid, sp));
                    let bounty_bonus: i16 = if will_bank && is_bounty_goal {
                        match stalker_bounty {
                            StalkerBountyMode::None => 0,
                            StalkerBountyMode::AnyBank => 1,
                            StalkerBountyMode::DareOnly => i16::from(is_dare),
                        }
                    } else {
                        0
                    };
                    let stun_prio = i16::from(*stalker_stun_on_match && will_bank && is_bounty_goal);
                    let key = (
                        bounty_bonus + stun_prio,
                        u8::from(will_bank),
                        cur_hits,
                        u8::from(is_bounty_goal),
                        -(i as i32),
                    );
                    if best.as_ref().is_none_or(|b| key > b.key) {
                        best = Some(ShadowGoalPick {
                            key,
                            idx: i,
                            is_dare,
                            will_bank,
                            bounty_bonus,
                        });
                    }
                }
                best
            } else {
                None
            };

            if let Some(ShadowGoalPick {
                idx: best_idx,
                is_dare,
                will_bank,
                bounty_bonus,
                ..
            }) = chosen
                && let ArchetypeState::ShadowHunt(sh) = &mut state.mode
            {
                let bank_blocked = *open_goal_count >= 2 && sh.banked_this_turn;
                let base_gain: i16 = if is_dare { 2 } else { 1 };
                let applied_hits: u8 = if bank_blocked {
                    goal_entries_to_bank
                        .saturating_sub(1)
                        .saturating_sub(sh.goal_hits[best_idx])
                        .min(base_gain as u8)
                } else {
                    base_gain as u8
                };
                let gain = i16::from(applied_hits) + bounty_bonus;
                if is_dare && applied_hits >= 2 {
                    sh.dares_scored += 1;
                    sh.dared_this_turn = true;
                }
                if bounty_bonus > 0 {
                    sh.bounties_scored += 1;
                    if *stalker_bounty == StalkerBountyMode::DareOnly {
                        sh.dared_bounty_this_turn = true;
                    }
                    if *stalker_bounty == StalkerBountyMode::AnyBank {
                        state.turn_loud = true;
                    }
                }
                state.turn_scored_coords.push((actor, coord));
                sh.points += gain;
                sh.goal_hits[best_idx] = sh.goal_hits[best_idx].saturating_add(applied_hits);
                state.turn_score_gained += gain;
                let reached_target = sh.points >= *target_points;
                record_scored_telemetry(&mut state.telemetry, coord);
                if will_bank {
                    if let Some(old_g) = sh.goals[best_idx].take() {
                        // Wave-5 S5 (`stalker_stun_on_match`): banking an Open Goal sharing a power
                        // with today's Stalker card stuns the Hunter for 1 turn (zero Loud lookup!).
                        if *stalker_stun_on_match
                            && sh
                                .stalker_persona
                                .is_some_and(|sp| shares_any_power(&state.cards, old_g, sp))
                        {
                            for h in &mut sh.hunters {
                                h.stunned = true;
                            }
                            sh.bounties_scored += 1;
                        }
                        sh.banked_goals.push(old_g);
                    }
                    sh.goal_hits[best_idx] = 0;
                    sh.banked_this_turn = true;
                    // Wave-2 Cell 9 bit-for-bit parity: refill immediately when open_goal_count == 1;
                    // multi-goal (>= 2) refills empty slots at end-of-turn!
                    if *open_goal_count == 1 && !reached_target {
                        let next_g = if state.crossroads_cards.is_empty() {
                            draw_top(state)
                        } else {
                            Some(state.crossroads_cards.remove(0))
                        };
                        if let ArchetypeState::ShadowHunt(sh2) = &mut state.mode {
                            sh2.goals[best_idx] = next_g;
                        }
                    }
                }
                if reached_target {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Victory,
                    };
                }
                return cfg.common.erosion == crate::config::ErosionRule::WakeCollapse;
            }
            false
        }
        (
            SoloArchetypeConfig::DevilsArithmetic {
                sub_mode,
                overpay_penalty,
                contradiction_target,
                contract_law,
                seal_dividend,
                ..
            },
            ArchetypeState::DevilsArithmetic(da),
        ) => {
            if state.turn_scored_coords.contains(&(actor, coord)) {
                return false;
            }
            let sanc = state.sanctuary_active_turn == Some(state.turn);
            match sub_mode {
                ArithmeticSubMode::ExactTribute => {
                    // Determine effective power mask per contract respecting Mute, TurnLock, and FinePrint!
                    let mut eff_masks = [0u16; 3];
                    for i in 0..3 {
                        if da.muted_slot == Some(i as u8) {
                            eff_masks[i] = 0;
                        } else if let Some(tp) = da.turn_locked_power[i] {
                            eff_masks[i] = tp.bit();
                        } else if da.tribute_counts[i] == 1
                            && *contract_law == ArithmeticContractLaw::FinePrint
                            && let Some(lp) = da.locked_power[i]
                        {
                            eff_masks[i] = lp.bit();
                        } else {
                            eff_masks[i] = state.cards[(da.contracts[i] as usize) - 1].power_mask();
                        }
                    }
                    // Under `LowestMonopoly`, find minimum remaining count among matching open contracts!
                    let min_open_match = if *contract_law == ArithmeticContractLaw::LowestMonopoly {
                        (0..3)
                            .filter(|&i| da.tribute_counts[i] > 0 && (card_mask & eff_masks[i]) != 0)
                            .map(|i| da.tribute_counts[i])
                            .min()
                    } else {
                        None
                    };
                    let mut matched_any = false;
                    let mut overpaid_slots: Vec<usize> = Vec::with_capacity(3);
                    let mut popped = Vec::new();
                    let mut paid_stacks = 0u8;
                    for i in 0..3 {
                        if (card_mask & eff_masks[i]) == 0 {
                            continue;
                        }
                        if da.tribute_counts[i] > 0 {
                            if *contract_law == ArithmeticContractLaw::AscendingSeal
                                && da.tribute_counts[i] == 1
                                && (0..i).any(|j| da.tribute_counts[j] > 0)
                            {
                                // Refused out-of-order seal: tempo loss, no penalty!
                                continue;
                            }
                            if let Some(mo) = min_open_match
                                && (da.tribute_counts[i] != mo || paid_stacks >= 2)
                            {
                                continue;
                            }
                            matched_any = true;
                            paid_stacks += 1;
                            da.tribute_counts[i] -= 1;
                            if let Some(card) = da.tribute_piles[i].pop() {
                                popped.push(card);
                            }
                            if da.tribute_counts[i] == 1
                                && *contract_law == ArithmeticContractLaw::FinePrint
                            {
                                // Rotate 60° so ONLY the OTHER printed Power can seal this Contract!
                                let ps = state.cards[(da.contracts[i] as usize) - 1].powers;
                                let other = if (card_mask & ps[0].bit()) != 0 {
                                    ps[1]
                                } else {
                                    ps[0]
                                };
                                da.locked_power[i] = Some(other);
                            } else if da.tribute_counts[i] == 0 {
                                da.locked_power[i] = None;
                                if *seal_dividend && !da.dividend_used[i] {
                                    da.dividend_used[i] = true;
                                    da.pending_dividend_cards.push(da.contracts[i]);
                                }
                            }
                        } else if !sanc {
                            // Under LowestMonopoly, only reopen if NO open contract paid on this entry!
                            if *contract_law != ArithmeticContractLaw::LowestMonopoly
                                || min_open_match.is_none()
                            {
                                matched_any = true;
                                overpaid_slots.push(i);
                            }
                        }
                    }
                    if matched_any {
                        let scored_positive = !popped.is_empty();
                        if scored_positive {
                            state.turn_scored_coords.push((actor, coord));
                        }
                        state.discard_pile.extend(popped);
                        if !overpaid_slots.is_empty() {
                            da.overpay_events += 1;
                            match overpay_penalty {
                                OverpayPenalty::InstantLoss => {
                                    state.phase = SoloPhase::GameOver {
                                        outcome: SoloOutcome::Defeat(
                                            SoloDefeatReason::OverpaymentPoison,
                                        ),
                                    };
                                    return false;
                                }
                                OverpayPenalty::OneLife => {
                                    if da.lives > 0 {
                                        da.lives -= 1;
                                    }
                                    if da.lives == 0 {
                                        state.phase = SoloPhase::GameOver {
                                            outcome: SoloOutcome::Defeat(
                                                SoloDefeatReason::OverpaymentPoison,
                                            ),
                                        };
                                        return false;
                                    }
                                }
                                OverpayPenalty::SoftReopen => {
                                    // Move 1 top deck card onto the largest overpaid sealed slot (+1, no Life loss)!
                                    let reopen_slot = overpaid_slots[overpaid_slots.len() - 1];
                                    if let Some(top_c) = draw_top(state) {
                                        if let ArchetypeState::DevilsArithmetic(da2) = &mut state.mode {
                                            da2.tribute_piles[reopen_slot].push(top_c);
                                            da2.tribute_counts[reopen_slot] = 1;
                                            da2.locked_power[reopen_slot] = if *contract_law
                                                == ArithmeticContractLaw::FinePrint
                                            {
                                                let ps = state.cards
                                                    [(da2.contracts[reopen_slot] as usize) - 1]
                                                    .powers;
                                                let other = if (card_mask & ps[0].bit()) != 0 {
                                                    ps[1]
                                                } else {
                                                    ps[0]
                                                };
                                                Some(other)
                                            } else {
                                                None
                                            };
                                        }
                                    } else {
                                        state.phase = SoloPhase::GameOver {
                                            outcome: SoloOutcome::Defeat(
                                                SoloDefeatReason::DeckExhausted,
                                            ),
                                        };
                                        return false;
                                    }
                                }
                            }
                        }
                        if scored_positive {
                            state.turn_score_gained += 1;
                            record_scored_telemetry(&mut state.telemetry, coord);
                        }
                        if let ArchetypeState::DevilsArithmetic(da_chk) = &state.mode
                            && da_chk.tribute_counts == [0, 0, 0]
                        {
                            state.phase = SoloPhase::GameOver {
                                outcome: SoloOutcome::Victory,
                            };
                        }
                        return scored_positive
                            && cfg.common.erosion == crate::config::ErosionRule::WakeCollapse;
                    }
                    false
                }
                ArithmeticSubMode::ContradictionRotate => {
                    let seek = da.role_offset as usize;
                    let gate = ((da.role_offset + 1) % 3) as usize;
                    let taboo = ((da.role_offset + 2) % 3) as usize;
                    let seek_m = state.cards[(da.contracts[seek] as usize) - 1].power_mask();
                    let gate_m = state.cards[(da.contracts[gate] as usize) - 1].power_mask();
                    let taboo_m = state.cards[(da.contracts[taboo] as usize) - 1].power_mask();
                    let mut scored_positive = false;
                    let mut hit_gate = false;
                    if (card_mask & seek_m) != 0 {
                        scored_positive = true;
                        da.contradiction_scores[seek] =
                            (da.contradiction_scores[seek] + 1).min(*contradiction_target);
                    }
                    if (card_mask & gate_m) != 0 {
                        scored_positive = true;
                        hit_gate = true;
                        da.contradiction_scores[gate] =
                            (da.contradiction_scores[gate] + 1).min(*contradiction_target);
                    }
                    if (card_mask & taboo_m) != 0 && !sanc {
                        da.overpay_events += 1;
                        match overpay_penalty {
                            OverpayPenalty::InstantLoss => {
                                state.phase = SoloPhase::GameOver {
                                    outcome: SoloOutcome::Defeat(SoloDefeatReason::TabooStrike),
                                };
                                return false;
                            }
                            OverpayPenalty::OneLife | OverpayPenalty::SoftReopen => {
                                if da.lives > 0 {
                                    da.lives -= 1;
                                }
                                if da.lives == 0 {
                                    state.phase = SoloPhase::GameOver {
                                        outcome: SoloOutcome::Defeat(SoloDefeatReason::TabooStrike),
                                    };
                                    return false;
                                }
                            }
                        }
                    }
                    if hit_gate {
                        da.role_offset = (da.role_offset + 1) % 3;
                    }
                    if scored_positive {
                        state.turn_scored_coords.push((actor, coord));
                        state.turn_score_gained += 1;
                        record_scored_telemetry(&mut state.telemetry, coord);
                        if da
                            .contradiction_scores
                            .iter()
                            .all(|&s| s >= *contradiction_target)
                        {
                            state.phase = SoloPhase::GameOver {
                                outcome: SoloOutcome::Victory,
                            };
                        }
                        return cfg.common.erosion == crate::config::ErosionRule::WakeCollapse;
                    }
                    false
                }
            }
        }
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode,
                bank_target,
                extraction_zone,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => {
            if *sub_mode == HeistSubMode::WatchmanSpotlight {
                return heist_watchman::on_hex_entered_heist_watchman(state, actor, coord, card_mask);
            }
            if *extraction_zone == ExtractionZone::OriginReturn
                && coord == HexCoord::ORIGIN
                && !nh.escaped_this_turn
            {
                let can_cash = match sub_mode {
                    HeistSubMode::HaulExtraction => !nh.haul.is_empty(),
                    HeistSubMode::AbyssalWager => nh.delve >= 4,
                    HeistSubMode::WatchmanSpotlight => false,
                };
                if can_cash {
                    perform_heist_cashout(state, *sub_mode, *bank_target);
                    return false;
                }
            }
            if let ArchetypeState::NoHonor(nh2) = &mut state.mode
                && let Some(gid) = nh2.goal
                && (card_mask & state.cards[(gid as usize) - 1].power_mask()) != 0
                && !state.turn_scored_coords.contains(&(actor, coord))
            {
                state.turn_scored_coords.push((actor, coord));
                match sub_mode {
                    HeistSubMode::HaulExtraction => {
                        nh2.cased_this_turn = true;
                    }
                    HeistSubMode::AbyssalWager => {
                        nh2.delve = nh2.delve.saturating_add(2).min(20);
                    }
                    HeistSubMode::WatchmanSpotlight => {}
                }
                state.turn_score_gained += 1;
                record_scored_coord(state, coord);
                return cfg.common.erosion == crate::config::ErosionRule::WakeCollapse;
            }
            false
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                claim_cap_per_turn,
                obsession,
                rival_board_mode,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if *rival_board_mode != RivalBoardMode::OffBoardMarket {
                return on_maze_rival::on_hex_entered_on_maze_rival(state, actor, coord, card_mask);
            }
            if actor != SoloActor::Primary {
                return false;
            }
            if state.turn_scored_coords.contains(&(actor, coord)) {
                return false;
            }
            if claim_cap_per_turn.is_some_and(|cap| uw.claims_this_turn >= cap) {
                return false;
            }
            // Prefer rival's slot first if multiple match (clean tactical denial!), else lowest index.
            let mut chosen: Option<usize> = None;
            let rs = uw.rival_slot as usize;
            if rs < uw.slots.len()
                && !uw.protected_this_turn[rs]
                && let Some(cid) = uw.slots[rs]
                && (card_mask & state.cards[(cid as usize) - 1].power_mask()) != 0
            {
                chosen = Some(rs);
            }
            if chosen.is_none() {
                for (i, slot) in uw.slots.iter().enumerate() {
                    if uw.protected_this_turn[i] {
                        continue;
                    }
                    if let Some(cid) = slot
                        && (card_mask & state.cards[(*cid as usize) - 1].power_mask()) != 0
                    {
                        chosen = Some(i);
                        break;
                    }
                }
            }
            if let Some(idx) = chosen {
                if let Some(claimed) = uw.slots[idx].take() {
                    if idx == rs {
                        uw.rival_denials += 1;
                        uw.denied_rival_this_turn = true;
                        if *obsession == UsurperObsession::FixedRedirectDenyStun
                            && let Some(persona) = uw.usurper_persona
                            && shares_any_power(&state.cards, claimed, persona)
                        {
                            // Denying an Obsessed Contract right under Rival's nose tips/stuns Rival next turn!
                            uw.rival_stunned_pending = true;
                            uw.obsession_triggers += 1;
                        }
                    }
                    uw.player_claimed.push(claimed);
                }
                uw.protected_this_turn[idx] = true;
                // Refill AFTER Rival's end-of-turn check (fixes H3.4!).
                uw.pending_refill[idx] = true;
                uw.claims_this_turn += 1;
                state.turn_scored_coords.push((actor, coord));
                state.turn_score_gained += 1;
                record_scored_coord(state, coord);
                return cfg.common.erosion == crate::config::ErosionRule::WakeCollapse;
            }
            false
        }
        (
            SoloArchetypeConfig::TheFerryman {
                validation,
                min_separation,
                next_destination,
                delivery_quota,
                ..
            },
            ArchetypeState::Ferryman(f),
        ) => {
            if !f.carrying && coord == f.passenger_coord {
                f.carrying = true;
                f.total_pickups += 1;
                state.telemetry.made_progress_this_turn = true;
                return false;
            }
            if f.carrying && coord != f.passenger_coord && coord != f.dest_coord
                && let Some(gid) = f.goal
            {
                let gp = state.cards[(gid as usize) - 1].powers;
                let prev = f.validation_mask;
                match validation {
                    FerryValidation::EitherPower => {
                        if (card_mask & (gp[0].bit() | gp[1].bit())) != 0 {
                            f.validation_mask = 0b11;
                        }
                    }
                    FerryValidation::BothPowersAnyOrder => {
                        if (card_mask & gp[0].bit()) != 0 {
                            f.validation_mask |= 0b01;
                        }
                        if (card_mask & gp[1].bit()) != 0 {
                            f.validation_mask |= 0b10;
                        }
                    }
                }
                if f.validation_mask != prev && f.validation_mask == 0b11 {
                    f.total_validations += 1;
                    state.telemetry.made_progress_this_turn = true;
                }
            }
            if f.carrying && f.validation_mask == 0b11 && !f.delivered_this_turn && coord == f.dest_coord
            {
                let cand = match next_destination {
                    NextDestRule::MandatoryPlacement | NextDestRule::FarthestPlacementThisTurn => {
                        f.last_placed_coord
                    }
                    NextDestRule::PreviousTurnPlacement => f.prev_turn_placed_coord,
                };
                let old_dest = f.dest_coord;
                let next_dest = cand
                    .filter(|&c| {
                        c != old_dest
                            && state.board.contains_key(&c)
                            && hex_distance(old_dest, c) >= *min_separation
                    })
                    .or_else(|| {
                        state
                            .board
                            .keys()
                            .copied()
                            .filter(|&c| c != old_dest && hex_distance(old_dest, c) >= *min_separation)
                            .max_by_key(|&c| (hex_distance(old_dest, c), -c.q, -c.r))
                    });
                if let Some(nd) = next_dest {
                    if let Some(fare) = f.goal.take() {
                        f.delivered_fares.push(fare);
                    }
                    f.passenger_coord = old_dest;
                    f.dest_coord = nd;
                    f.carrying = false;
                    f.validation_mask = 0;
                    f.delivered_this_turn = true;
                    state.turn_score_gained += 1;
                    record_scored_telemetry(&mut state.telemetry, coord);
                    if f.delivered_fares.len() >= *delivery_quota as usize {
                        state.phase = SoloPhase::GameOver {
                            outcome: SoloOutcome::Victory,
                        };
                    } else {
                        let next_goal = draw_top(state);
                        if let ArchetypeState::Ferryman(f2) = &mut state.mode {
                            f2.goal = next_goal;
                        }
                        if next_goal.is_none() {
                            state.phase = SoloPhase::GameOver {
                                outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                            };
                        }
                    }
                    return cfg.common.erosion == crate::config::ErosionRule::WakeCollapse;
                }
            }
            false
        }
        (
            SoloArchetypeConfig::OuroborosHex {
                goal_match_reward, ..
            },
            ArchetypeState::Ouroboros(ob),
        ) => {
            if let Some(gid) = ob.goal
                && (card_mask & state.cards[(gid as usize) - 1].power_mask()) != 0
                && !state.turn_scored_coords.contains(&(actor, coord))
                && !ob.reward_used_this_turn
            {
                state.turn_scored_coords.push((actor, coord));
                state.turn_score_gained += 1;
                record_scored_telemetry(&mut state.telemetry, coord);
                if !matches!(goal_match_reward, OuroborosReward::None) {
                    ob.reward_available = true;
                }
                return cfg.common.erosion == crate::config::ErosionRule::WakeCollapse;
            }
            false
        }
        (SoloArchetypeConfig::PatronTour { .. }, ArchetypeState::PatronTour(_)) => {
            patron_tour::on_hex_entered_patron_tour(state, actor, coord, card_mask)
        }
        _ => false,
    }
}

fn perform_heist_cashout(state: &mut SoloState, sub_mode: HeistSubMode, bank_target: u8) {
    let playmat = state.config.common.board.playmat_spec();
    if let ArchetypeState::NoHonor(nh) = &mut state.mode {
        nh.escapes_remaining = nh.escapes_remaining.saturating_sub(1);
        nh.escaped_this_turn = true;
        nh.cased_this_turn = false;
        match sub_mode {
            HeistSubMode::HaulExtraction => {
                nh.cash_out_sizes.push(nh.haul.len() as u8);
                nh.bank.append(&mut nh.haul);
                let won = nh.bank.len() >= bank_target as usize;
                if won {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Victory,
                    };
                    return;
                }
            }
            HeistSubMode::AbyssalWager => {
                // Pay 2-card Resurface Toll from draw_pile.
                let mut toll = Vec::with_capacity(2);
                for _ in 0..2 {
                    if let Some(c) = draw_top(state) {
                        toll.push(c);
                    } else {
                        state.discard_pile.extend(toll);
                        state.phase = SoloPhase::GameOver {
                            outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                        };
                        return;
                    }
                }
                state.discard_pile.extend(toll);
                if let ArchetypeState::NoHonor(nh2) = &mut state.mode {
                    nh2.cash_out_sizes.push(nh2.delve);
                    nh2.bank_points = nh2.bank_points.saturating_add(nh2.delve);
                    nh2.delve = 0;
                    if nh2.bank_points >= bank_target {
                        state.phase = SoloPhase::GameOver {
                            outcome: SoloOutcome::Victory,
                        };
                        return;
                    }
                }
            }
            HeistSubMode::WatchmanSpotlight => {
                let _ = heist_watchman::cashout_heist_watchman(state, true);
                return;
            }
        }
    }

    // Check OutOfEscapes AFTER Victory check (fixes H3.3!).
    if let ArchetypeState::NoHonor(nh) = &state.mode
        && nh.escapes_remaining == 0
    {
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfEscapes),
        };
        return;
    }

    // Respawn on pinned (0,0), collapsing any vacated WakeCollapse hex (Audit Loop 2 L4).
    if let Some(exp) = best_connected_explorer_on(&state.board, &state.cards, HexCoord::ORIGIN, playmat)
    {
        if let Some(tc) = state.primary_triggered_hex.take()
            && tc != HexCoord::ORIGIN
            && !occupied_or_pinned_coords(state).contains(&tc)
        {
            discard_hex_with_stack(state, tc);
        }
        state.explorer = exp;
    }

    // Swap Goal via Crossroads3 or draw_pile.
    let next_goal = if state.crossroads_cards.is_empty() {
        draw_top(state)
    } else {
        Some(state.crossroads_cards.remove(0))
    };
    if let Some(ng) = next_goal
        && let ArchetypeState::NoHonor(nh) = &mut state.mode
        && let Some(old) = nh.goal.replace(ng)
    {
        state.discard_pile.push(old);
    }
    state.telemetry.made_progress_this_turn = true;
}

/// Helper building occupied coords excluding `hunter_idx` itself so a 2-card board never
/// forces `find_hunter_relocation` to co-locate the Hunter onto `explorer_coord` (Audit Loop 3 L3).
fn other_hunter_and_exp_coords(state: &SoloState, hunter_idx: usize) -> crate::board::CoordSet8 {
    let mut coords = crate::board::CoordSet8::new();
    coords.push(state.explorer.pos.coord);
    if let ArchetypeState::ShadowHunt(sh) = &state.mode {
        for (i, h) in sh.hunters.iter().enumerate() {
            if i != hunter_idx {
                coords.push(h.pos.pos.coord);
            }
        }
    }
    coords
}

/// Resolves a Hunter strike. Returns `true` iff the strike actually landed (not Sanctuary-absorbed).
fn apply_hunter_strike(
    state: &mut SoloState,
    hunter_idx: usize,
    severity: StrikeSeverity,
    relocation: HunterRelocation,
    prev_hunter_pos: Option<ExplorerState>,
) -> bool {
    let exp_coord = state.explorer.pos.coord;
    if state.is_sanctuary_active() {
        // Sanctuary absorbs strike — only bounce if Hunter is actually co-located on Explorer's hex!
        let cur_on_exp = matches!(
            &state.mode,
            ArchetypeState::ShadowHunt(sh)
                if sh.hunters.get(hunter_idx).is_some_and(|h| h.pos.pos.coord == exp_coord)
        );
        if !cur_on_exp {
            return false;
        }
        let restored = prev_hunter_pos
            .filter(|p| p.pos.coord != exp_coord && state.board.contains_key(&p.pos.coord))
            .map(|p| ExplorerState {
                pos: p.pos,
                facing: p.facing.flip(),
            });
        if let Some(rp) = restored {
            if let ArchetypeState::ShadowHunt(sh) = &mut state.mode
                && let Some(h) = sh.hunters.get_mut(hunter_idx)
            {
                h.pos = rp;
            }
            return false;
        }
        let others = other_hunter_and_exp_coords(state, hunter_idx);
        let bounce_pos = find_hunter_relocation(state, exp_coord, 0, others.as_slice(), false);
        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode
            && let Some(h) = sh.hunters.get_mut(hunter_idx)
        {
            if let Some(bp) = bounce_pos {
                h.pos = ExplorerState {
                    pos: bp.pos,
                    facing: bp.facing.flip(),
                };
            } else {
                h.pos.facing = h.pos.facing.flip();
            }
        }
        return false;
    }
    state.telemetry.hunter_strikes += 1;
    let mut burn_cards = 0usize;
    let mut defeated = false;
    if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
        match severity {
            StrikeSeverity::InstantLoss => defeated = true,
            StrikeSeverity::OneTorchOnly => {
                sh.torches = sh.torches.saturating_sub(1);
                defeated = sh.torches == 0;
            }
            StrikeSeverity::OneTorchMinus1 => {
                sh.torches = sh.torches.saturating_sub(1);
                sh.points = (sh.points - 1).max(0);
                defeated = sh.torches == 0;
            }
            StrikeSeverity::OneTorchBurn1Card => {
                sh.torches = sh.torches.saturating_sub(1);
                burn_cards = 1;
                defeated = sh.torches == 0;
            }
            StrikeSeverity::OneTorchBurn2Cards => {
                sh.torches = sh.torches.saturating_sub(1);
                burn_cards = 2;
                defeated = sh.torches == 0;
            }
        }
    }
    for _ in 0..burn_cards {
        if let Some(c) = draw_top(state) {
            state.discard_pile.push(c);
        }
    }
    if defeated {
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Defeat(SoloDefeatReason::HunterCapture),
        };
        return true;
    }
    // Relocate or stun Hunter per `HunterRelocation` (fixes farthest-hex teleport bug!).
    match relocation {
        HunterRelocation::Farthest => {
            let others = other_hunter_and_exp_coords(state, hunter_idx);
            let new_pos = find_hunter_relocation(state, exp_coord, 0, others.as_slice(), true);
            if let (Some(np), ArchetypeState::ShadowHunt(sh)) = (new_pos, &mut state.mode)
                && let Some(h) = sh.hunters.get_mut(hunter_idx)
            {
                h.pos = np;
            }
        }
        HunterRelocation::ClosestMinDist3 => {
            let others = other_hunter_and_exp_coords(state, hunter_idx);
            let new_pos = find_hunter_relocation_min_dist(state, exp_coord, 3, others.as_slice());
            if let (Some(np), ArchetypeState::ShadowHunt(sh)) = (new_pos, &mut state.mode)
                && let Some(h) = sh.hunters.get_mut(hunter_idx)
            {
                h.pos = np;
            }
        }
        HunterRelocation::StayPutStun1 => {
            let cur_on_exp = matches!(
                &state.mode,
                ArchetypeState::ShadowHunt(sh)
                    if sh.hunters.get(hunter_idx).is_some_and(|h| h.pos.pos.coord == exp_coord)
            );
            if cur_on_exp {
                let restored = prev_hunter_pos
                    .filter(|p| p.pos.coord != exp_coord && state.board.contains_key(&p.pos.coord));
                let fallback = if restored.is_none() {
                    let others = other_hunter_and_exp_coords(state, hunter_idx);
                    find_hunter_relocation(state, exp_coord, 0, others.as_slice(), false)
                } else {
                    None
                };
                if let (Some(np), ArchetypeState::ShadowHunt(sh)) =
                    (restored.or(fallback), &mut state.mode)
                    && let Some(h) = sh.hunters.get_mut(hunter_idx)
                {
                    h.pos = np;
                }
            }
            if let ArchetypeState::ShadowHunt(sh) = &mut state.mode
                && let Some(h) = sh.hunters.get_mut(hunter_idx)
            {
                h.stunned = true;
            }
        }
    }
    true
}

/// Applies hazard penalty (Dead End or Void). Returns `true` if movement/turn terminates immediately
/// (`GameOver` or Void Escape).
pub fn on_hazard_hit(state: &mut SoloState, actor: SoloActor, is_void: bool) -> bool {
    // Commanded non-Explorer pawns (Hunter / Rival / Patron) hitting wall/void NEVER penalize Explorer!
    if matches!(
        actor,
        SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron
    ) {
        return false;
    }
    if is_void {
        state.telemetry.voids += 1;
    } else {
        state.telemetry.dead_ends += 1;
    }

    // Check NoHonor Void Leap cash-out first!
    if is_void
        && let (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode,
                bank_target,
                extraction_zone,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) = (state.config.archetype.clone(), &state.mode)
    {
        if sub_mode == HeistSubMode::WatchmanSpotlight {
            if !nh.haul.is_empty() {
                let _ = heist_watchman::cashout_heist_watchman(state, true);
                return true;
            }
        } else if extraction_zone == ExtractionZone::VoidLeap {
            let can_cash = match sub_mode {
                HeistSubMode::HaulExtraction => !nh.haul.is_empty(),
                HeistSubMode::AbyssalWager => nh.delve >= 4,
                HeistSubMode::WatchmanSpotlight => false,
            };
            if can_cash {
                perform_heist_cashout(state, sub_mode, bank_target);
                return true;
            }
        }
    }

    if state.is_sanctuary_active() {
        return false;
    }

    let _ = actor;
    let oy_zero_death = matches!(
        state.config.archetype,
        SoloArchetypeConfig::TheOtherYou {
            zero_death_burn_cards,
            ..
        } if zero_death_burn_cards > 0
    );
    match &mut state.mode {
        ArchetypeState::OtherYou(oy) => {
            if oy_zero_death {
                // Wave-4 O4: zero Shared Lives loss — burn 1 deck card on DeadEnd/Void!
                if let Some(c) = draw_top(state) {
                    state.discard_pile.push(c);
                } else {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                    };
                    return true;
                }
            } else {
                oy.lives = oy.lives.saturating_sub(1);
                if oy.lives == 0 {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                    };
                    return true;
                }
            }
        }
        ArchetypeState::ShadowHunt(sh) => {
            sh.points = (sh.points - 1).max(0);
        }
        ArchetypeState::DevilsArithmetic(da) => {
            da.lives = da.lives.saturating_sub(1);
            if da.lives == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                };
                return true;
            }
        }
        ArchetypeState::NoHonor(nh) => {
            if nh.watchman.is_some() {
                if let Some(c) = draw_top(state) {
                    state.discard_pile.push(c);
                } else {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                    };
                    return true;
                }
            } else {
                nh.cased_this_turn = false;
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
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
        ArchetypeState::PatronTour(_) => {
            // Zero-threat Cozy intact labyrinth: Dead End / Void ends movement & flips Explorer only.
        }
        ArchetypeState::Ferryman(f) => {
            f.travel_allowance = f.travel_allowance.saturating_sub(1);
            if f.travel_allowance == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfAllowance),
                };
                return true;
            }
        }
        ArchetypeState::Ouroboros(ob) => {
            ob.lives = ob.lives.saturating_sub(1);
            if ob.lives == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                };
                return true;
            }
        }
    }
    false
}

/// Engine Law #2: ending a normal move on exact `start_coord` without hitting a hazard triggers penalty.
pub fn on_restless_violation(state: &mut SoloState) {
    if !state.config.common.restless_labyrinth || state.is_sanctuary_active() {
        return;
    }
    let oy_burn = if let SoloArchetypeConfig::TheOtherYou {
        zero_death_burn_cards,
        ..
    } = state.config.archetype
    {
        zero_death_burn_cards
    } else {
        0
    };
    match &mut state.mode {
        ArchetypeState::OtherYou(oy) => {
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
            } else {
                oy.lives = oy.lives.saturating_sub(1);
                if oy.lives == 0 {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                    };
                }
            }
        }
        ArchetypeState::ShadowHunt(sh) => {
            sh.points = (sh.points - 1).max(0);
        }
        ArchetypeState::DevilsArithmetic(da) => {
            da.lives = da.lives.saturating_sub(1);
            if da.lives == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                };
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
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
        ArchetypeState::PatronTour(_) => {
            patron_tour::on_restless_patron_tour(state);
        }
        ArchetypeState::Ferryman(f) => {
            f.travel_allowance = f.travel_allowance.saturating_sub(1);
            if f.travel_allowance == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfAllowance),
                };
            }
        }
        ArchetypeState::Ouroboros(ob) => {
            ob.lives = ob.lives.saturating_sub(1);
            if ob.lives == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                };
            }
        }
        ArchetypeState::NoHonor(nh) => {
            if nh.watchman.is_some() {
                if let Some(c) = draw_top(state) {
                    state.discard_pile.push(c);
                } else {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                    };
                }
            } else {
                nh.cased_this_turn = false;
            }
        }
    }
}

/// Automatically checks Ouroboros closed circuit after board/explorer changes (fixes C2.3!).
pub fn on_post_board_change(state: &mut SoloState) {
    let SoloArchetypeConfig::OuroborosHex {
        max_circuit_cards,
        allow_single_non_gate_revisit,
        ..
    } = state.config.archetype
    else {
        return;
    };
    let ArchetypeState::Ouroboros(ob) = &state.mode else {
        return;
    };
    if ob.circuit_complete {
        return;
    }
    let gates = ob.gate_coords;
    if let Some(len) = verify_ouroboros_circuit(
        &state.board,
        &state.cards,
        state.config.common.board.playmat_spec(),
        gates,
        state.explorer,
        max_circuit_cards,
        allow_single_non_gate_revisit,
    ) {
        if let ArchetypeState::Ouroboros(ob2) = &mut state.mode {
            ob2.circuit_complete = true;
            ob2.circuit_length_cards = len;
        }
        state.telemetry.made_progress_this_turn = true;
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        };
    }
}

/// End-of-turn erosion rule (`RemoveGoalMatching` / `RemoveAnyUninhabited`).
pub fn apply_end_of_turn_erosion(state: &mut SoloState) {
    let erosion = state.config.common.erosion;
    if matches!(
        erosion,
        crate::config::ErosionRule::None | crate::config::ErosionRule::WakeCollapse
    ) {
        return;
    }
    if state.is_sanctuary_active() || state.turn_score_gained <= 0 {
        return;
    }
    let protected = occupied_or_pinned_coords(state);
    let goal_mask = active_goal_power_mask(state);
    let candidate = state
        .board
        .values()
        .filter(|p| !protected.contains(&p.coord))
        .filter(|p| match erosion {
            crate::config::ErosionRule::RemoveGoalMatching => {
                (state.card(p.card_id).power_mask() & goal_mask) != 0
            }
            crate::config::ErosionRule::RemoveAnyUninhabited => true,
            crate::config::ErosionRule::None | crate::config::ErosionRule::WakeCollapse => false,
        })
        .min_by_key(|p| {
            (
                hex_distance(p.coord, state.explorer.pos.coord),
                p.coord.q,
                p.coord.r,
            )
        })
        .map(|p| p.coord);
    if let Some(c) = candidate {
        discard_hex_with_stack(state, c);
    }
}

/// Runs end-of-turn archetype hooks. Returns `true` if the state transitioned into a sub-phase
/// (`GameOver`, `ChooseCasingTheft`, `ChoosePeekOrder`) and should NOT finish turn rollover yet.
pub fn apply_end_of_turn_archetype(state: &mut SoloState) -> bool {
    let cfg = state.config.clone();
    match (&cfg.archetype, &state.mode) {
        (
            SoloArchetypeConfig::TheOtherYou {
                tether_radius,
                max_sync_gap,
                goal_entries_to_bank,
                goal_quota_each,
                lives: max_lives,
                choose_lead,
                synergy,
                spent_reunion,
                zero_death_burn_cards,
                muse_on_bank,
                ..
            },
            ArchetypeState::OtherYou(_),
        ) => {
            // 1. Check tether distance.
            let dist = if let ArchetypeState::OtherYou(oy) = &state.mode {
                hex_distance(state.explorer.pos.coord, oy.partner.pos.coord)
            } else {
                0
            };
            if let Some(tr) = tether_radius
                && dist > i16::from(*tr)
            {
                state.telemetry.tether_violations += 1;
                if !state.is_sanctuary_active() {
                    if *zero_death_burn_cards > 0 {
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
                }
            }
            let in_band = (2..=3).contains(&dist);
            let quota = *goal_quota_each as usize;

            // 2. Wave-2 `BandEcho`: ending In Band after CHARM/COMMAND while non-lead stands on its Goal hex!
            if *synergy == OtherYouSynergy::BandEcho {
                let non_lead = non_lead_actor(state);
                let non_lead_coord = crate::engine::get_actor_explorer(state, non_lead).pos.coord;
                let non_lead_card_mask = state
                    .board
                    .get(&non_lead_coord)
                    .map_or(0u16, |p| state.cards[(p.card_id as usize) - 1].power_mask());
                if let ArchetypeState::OtherYou(oy) = &mut state.mode
                    && oy.used_cc_this_turn
                    && in_band
                {
                    let (goal_opt, hits, pending, banked_len, hit_flag) = match non_lead {
                        SoloActor::Primary => (
                            oy.goal_a,
                            &mut oy.hits_a,
                            &mut oy.pending_bank_a,
                            oy.banked_a.len(),
                            &mut oy.hit_a_this_turn,
                        ),
                        SoloActor::Partner => (
                            oy.goal_b,
                            &mut oy.hits_b,
                            &mut oy.pending_bank_b,
                            oy.banked_b.len(),
                            &mut oy.hit_b_this_turn,
                        ),
                        SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => (
                            None,
                            &mut oy.hits_a,
                            &mut oy.pending_bank_a,
                            quota,
                            &mut oy.hit_a_this_turn,
                        ),
                    };
                    if banked_len < quota
                        && !*pending
                        && let Some(gid) = goal_opt
                        && (non_lead_card_mask & state.cards[(gid as usize) - 1].power_mask()) != 0
                    {
                        *hits = hits.saturating_add(1).min(*goal_entries_to_bank);
                        if *hits >= *goal_entries_to_bank {
                            *pending = true;
                        }
                        *hit_flag = true;
                        oy.synergy_triggers += 1;
                    }
                }
            }

            // 3. Wave-2 `InHarmony`: capture full-life status BEFORE healing so a turn NEVER grants both!
            let was_full_lives = matches!(
                &state.mode,
                ArchetypeState::OtherYou(oy) if oy.lives >= *max_lives
            );
            let mut healed_this_turn = false;
            if *synergy == OtherYouSynergy::InHarmony
                && dist >= 1
                && tether_radius.is_none_or(|tr| dist <= i16::from(tr))
                && let ArchetypeState::OtherYou(oy) = &mut state.mode
                && oy.hit_a_this_turn
                && oy.hit_b_this_turn
                && oy.lives < *max_lives
            {
                oy.lives += 1;
                oy.synergy_triggers += 1;
                healed_this_turn = true;
            }

            // 4. Resolve Wave-1 pending banks respecting `max_sync_gap` (fixes H3.1!), recording
            //    Wave-5 O5 (`muse_on_bank`) triggers without mutating sibling mid-loop!
            let mut want_draw_a = false;
            let mut want_draw_b = false;
            let mut banked_a_this_turn = false;
            let mut banked_b_this_turn = false;
            let mut a_triggered_muse = false;
            let mut b_triggered_muse = false;
            if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                let muse_card = if *muse_on_bank {
                    oy.mentor_persona
                } else {
                    None
                };
                let mut progress = true;
                while progress {
                    progress = false;
                    let a_len = oy.banked_a.len();
                    let b_len = oy.banked_b.len();
                    match max_sync_gap {
                        Some(0) => {
                            if oy.pending_bank_a
                                && oy.pending_bank_b
                                && a_len < quota
                                && b_len < quota
                            {
                                if let Some(ga) = oy.goal_a.take() {
                                    if muse_card.is_some_and(|mp| shares_any_power(&state.cards, ga, mp)) {
                                        a_triggered_muse = true;
                                    }
                                    oy.banked_a.push(ga);
                                }
                                if let Some(gb) = oy.goal_b.take() {
                                    if muse_card.is_some_and(|mp| shares_any_power(&state.cards, gb, mp)) {
                                        b_triggered_muse = true;
                                    }
                                    oy.banked_b.push(gb);
                                }
                                oy.hits_a = 0;
                                oy.hits_b = 0;
                                oy.pending_bank_a = false;
                                oy.pending_bank_b = false;
                                banked_a_this_turn = true;
                                banked_b_this_turn = true;
                                want_draw_a = oy.banked_a.len() < quota;
                                want_draw_b = oy.banked_b.len() < quota;
                                progress = true;
                            } else if oy.pending_bank_a != oy.pending_bank_b {
                                state.telemetry.sync_blocks += 1;
                            }
                        }
                        Some(gap) => {
                            let g = *gap as usize;
                            if oy.pending_bank_a && a_len < quota && (a_len + 1) <= b_len + g {
                                if let Some(ga) = oy.goal_a.take() {
                                    if muse_card.is_some_and(|mp| shares_any_power(&state.cards, ga, mp)) {
                                        a_triggered_muse = true;
                                    }
                                    oy.banked_a.push(ga);
                                }
                                oy.hits_a = 0;
                                oy.pending_bank_a = false;
                                banked_a_this_turn = true;
                                want_draw_a = oy.banked_a.len() < quota;
                                progress = true;
                            } else if oy.pending_bank_a && a_len < quota {
                                state.telemetry.sync_blocks += 1;
                            }
                            if oy.pending_bank_b && b_len < quota && (b_len + 1) <= oy.banked_a.len() + g {
                                if let Some(gb) = oy.goal_b.take() {
                                    if muse_card.is_some_and(|mp| shares_any_power(&state.cards, gb, mp)) {
                                        b_triggered_muse = true;
                                    }
                                    oy.banked_b.push(gb);
                                }
                                oy.hits_b = 0;
                                oy.pending_bank_b = false;
                                banked_b_this_turn = true;
                                want_draw_b = oy.banked_b.len() < quota;
                                progress = true;
                            } else if oy.pending_bank_b && b_len < quota {
                                state.telemetry.sync_blocks += 1;
                            }
                        }
                        None => {
                            if oy.pending_bank_a && a_len < quota {
                                if let Some(ga) = oy.goal_a.take() {
                                    if muse_card.is_some_and(|mp| shares_any_power(&state.cards, ga, mp)) {
                                        a_triggered_muse = true;
                                    }
                                    oy.banked_a.push(ga);
                                }
                                oy.hits_a = 0;
                                oy.pending_bank_a = false;
                                banked_a_this_turn = true;
                                want_draw_a = oy.banked_a.len() < quota;
                            }
                            if oy.pending_bank_b && b_len < quota {
                                if let Some(gb) = oy.goal_b.take() {
                                    if muse_card.is_some_and(|mp| shares_any_power(&state.cards, gb, mp)) {
                                        b_triggered_muse = true;
                                    }
                                    oy.banked_b.push(gb);
                                }
                                oy.hits_b = 0;
                                oy.pending_bank_b = false;
                                banked_b_this_turn = true;
                                want_draw_b = oy.banked_b.len() < quota;
                            }
                        }
                    }
                }
                if oy.banked_a.len() >= quota && oy.banked_b.len() >= quota {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Victory,
                    };
                    return true;
                }
            }
            if want_draw_a {
                let next_a = draw_top(state);
                if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                    oy.goal_a = next_a;
                }
                if next_a.is_none() {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                    };
                    return true;
                }
            }
            if want_draw_b {
                let next_b = draw_top(state);
                if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                    oy.goal_b = next_b;
                }
                if next_b.is_none() {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                    };
                    return true;
                }
            }

            // 4b. Wave-5 O5 (`muse_on_bank`) Wave-2 non-recursive sibling bonus (Carbon High [CRITICAL-A2]):
            //     Runs strictly AFTER Wave-1 replacement draws so simultaneous Tandem Bank cleanly
            //     credits `+1` onto the sibling's freshly drawn Goal, never cascades recursively,
            //     and checks Victory BEFORE `draw_top`!
            if a_triggered_muse {
                let mut draw_b_w2 = false;
                if let ArchetypeState::OtherYou(oy) = &mut state.mode
                    && oy.banked_b.len() < quota
                    && oy.goal_b.is_some()
                {
                    oy.mentor_triggers += 1;
                    oy.hits_b = oy.hits_b.saturating_add(1).min(*goal_entries_to_bank);
                    state.telemetry.made_progress_this_turn = true;
                    if oy.hits_b >= *goal_entries_to_bank {
                        let sync_ok = max_sync_gap.is_none_or(|g| {
                            g > 0 && (oy.banked_b.len() + 1) <= oy.banked_a.len() + g as usize
                        });
                        if sync_ok {
                            if let Some(gb) = oy.goal_b.take() {
                                oy.banked_b.push(gb);
                            }
                            oy.hits_b = 0;
                            oy.pending_bank_b = false;
                            banked_b_this_turn = true;
                            draw_b_w2 = oy.banked_b.len() < quota;
                        } else {
                            oy.pending_bank_b = true;
                        }
                    }
                    if oy.banked_a.len() >= quota && oy.banked_b.len() >= quota {
                        state.phase = SoloPhase::GameOver {
                            outcome: SoloOutcome::Victory,
                        };
                        return true;
                    }
                }
                if draw_b_w2 {
                    let next_b = draw_top(state);
                    if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                        oy.goal_b = next_b;
                    }
                    if next_b.is_none() {
                        state.phase = SoloPhase::GameOver {
                            outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                        };
                        return true;
                    }
                }
            }
            if b_triggered_muse {
                let mut draw_a_w2 = false;
                if let ArchetypeState::OtherYou(oy) = &mut state.mode
                    && oy.banked_a.len() < quota
                    && oy.goal_a.is_some()
                {
                    oy.mentor_triggers += 1;
                    oy.hits_a = oy.hits_a.saturating_add(1).min(*goal_entries_to_bank);
                    state.telemetry.made_progress_this_turn = true;
                    if oy.hits_a >= *goal_entries_to_bank {
                        let sync_ok = max_sync_gap.is_none_or(|g| {
                            g > 0 && (oy.banked_a.len() + 1) <= oy.banked_b.len() + g as usize
                        });
                        if sync_ok {
                            if let Some(ga) = oy.goal_a.take() {
                                oy.banked_a.push(ga);
                            }
                            oy.hits_a = 0;
                            oy.pending_bank_a = false;
                            banked_a_this_turn = true;
                            draw_a_w2 = oy.banked_a.len() < quota;
                        } else {
                            oy.pending_bank_a = true;
                        }
                    }
                    if oy.banked_a.len() >= quota && oy.banked_b.len() >= quota {
                        state.phase = SoloPhase::GameOver {
                            outcome: SoloOutcome::Victory,
                        };
                        return true;
                    }
                }
                if draw_a_w2 {
                    let next_a = draw_top(state);
                    if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                        oy.goal_a = next_a;
                    }
                    if next_a.is_none() {
                        state.phase = SoloPhase::GameOver {
                            outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                        };
                        return true;
                    }
                }
            }

            if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                // Wave-3 `spent_reunion`: simultaneous Tandem Bank leaves NEITHER Spent; single bank
                // marks that Twin Spent unless already reunited (`dist <= 1`), un-spending sibling!
                if *spent_reunion {
                    match (banked_a_this_turn, banked_b_this_turn) {
                        (true, true) => {
                            oy.spent_a = false;
                            oy.spent_b = false;
                        }
                        (true, false) => {
                            oy.spent_b = false;
                            oy.spent_a = dist > 1;
                        }
                        (false, true) => {
                            oy.spent_a = false;
                            oy.spent_b = dist > 1;
                        }
                        (false, false) => {
                            if dist <= 1 {
                                oy.spent_a = false;
                                oy.spent_b = false;
                            }
                        }
                    }
                }
                // Tandem Bank bonus (Audit Loop 3 M1): heal +1 Life if not already healed, OR if
                // ALREADY at full Lives before Step 3, start newly drawn Goals with +1 hit!
                let tandem_bank = banked_a_this_turn && banked_b_this_turn;
                let mut tandem_start_hit = false;
                if tandem_bank {
                    match synergy {
                        OtherYouSynergy::InHarmony => {
                            if !healed_this_turn && oy.lives < *max_lives {
                                oy.lives += 1;
                                oy.synergy_triggers += 1;
                            } else if was_full_lives && !healed_this_turn {
                                tandem_start_hit = true;
                                oy.synergy_triggers += 1;
                            }
                        }
                        OtherYouSynergy::BandEcho if in_band && oy.lives < *max_lives => {
                            oy.lives += 1;
                            oy.synergy_triggers += 1;
                        }
                        OtherYouSynergy::None
                        | OtherYouSynergy::HarmonicOrbit
                        | OtherYouSynergy::CrossTwinResonance
                        | OtherYouSynergy::TwinSightline
                        | OtherYouSynergy::BandEcho => {}
                    }
                }
                if !*choose_lead {
                    oy.lead_is_a = !oy.lead_is_a;
                }
                oy.hit_a_this_turn = false;
                oy.hit_b_this_turn = false;
                oy.used_cc_this_turn = false;
                oy.swapped_goals_this_turn = false;
                oy.mentor_triggered_this_turn = false;
                if tandem_start_hit {
                    if want_draw_a {
                        oy.hits_a = oy.hits_a.max(1u8.min(goal_entries_to_bank.saturating_sub(1)));
                    }
                    if want_draw_b {
                        oy.hits_b = oy.hits_b.max(1u8.min(goal_entries_to_bank.saturating_sub(1)));
                    }
                }
            }
            false
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                hunter_motion,
                hunger_ambush,
                strike_severity,
                strike_relocation,
                predator_mode,
                target_points,
                open_goal_count,
                ..
            },
            ArchetypeState::ShadowHunt(_),
        ) => {
            if let ArchetypeState::ShadowHunt(sh) = &state.mode
                && sh.points >= *target_points
            {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Victory,
                };
                return true;
            }
            if *open_goal_count >= 2 {
                let empty_slots: Vec<usize> = if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                    sh.goals
                        .iter()
                        .enumerate()
                        .filter(|(_, g)| g.is_none())
                        .map(|(i, _)| i)
                        .collect()
                } else {
                    Vec::new()
                };
                for idx in empty_slots {
                    let next_g = if state.crossroads_cards.is_empty() {
                        draw_top(state)
                    } else {
                        Some(state.crossroads_cards.remove(0))
                    };
                    if let ArchetypeState::ShadowHunt(sh2) = &mut state.mode {
                        sh2.goals[idx] = next_g;
                        sh2.goal_hits[idx] = 0;
                    }
                }
            }
            run_hunter_phase(
                state,
                *hunter_motion,
                *hunger_ambush,
                *strike_severity,
                *strike_relocation,
                *predator_mode,
            )
        }
        (SoloArchetypeConfig::DevilsArithmetic { .. }, ArchetypeState::DevilsArithmetic(_)) => {
            if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
                da.muted_slot = None;
                da.turn_locked_power = [None; 3];
            }
            false
        }
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode,
                casing_bonus,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => {
            if *sub_mode == HeistSubMode::WatchmanSpotlight {
                return heist_watchman::end_of_turn_heist_watchman(state);
            }
            if nh.escaped_this_turn {
                if let ArchetypeState::NoHonor(nh2) = &mut state.mode {
                    nh2.escaped_this_turn = false;
                    nh2.cased_this_turn = false;
                    nh2.concealed_power = None;
                }
                return false;
            }
            match sub_mode {
                HeistSubMode::WatchmanSpotlight => false,
                HeistSubMode::HaulExtraction => {
                    if nh.cased_this_turn && state.draw_pile.len() >= 2 {
                        match casing_bonus {
                            CasingBonus::Reveal2Pick1 => {
                                let c0 = draw_top(state);
                                let c1 = draw_top(state);
                                if let (Some(a), Some(b)) = (c0, c1) {
                                    if let ArchetypeState::NoHonor(nh2) = &mut state.mode {
                                        nh2.cased_this_turn = false;
                                    }
                                    state.phase = SoloPhase::ChooseCasingTheft { options: [a, b] };
                                    return true;
                                }
                            }
                            CasingBonus::PeekTop2Reorder => {
                                mark_top_known(state, 2);
                                let top_two = [state.draw_pile[0], state.draw_pile[1]];
                                if let ArchetypeState::NoHonor(nh2) = &mut state.mode {
                                    nh2.cased_this_turn = false;
                                }
                                state.phase = SoloPhase::ChoosePeekOrder { top_two };
                                return true;
                            }
                        }
                    }
                    let Some(card) = draw_top(state) else {
                        state.phase = SoloPhase::GameOver {
                            outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                        };
                        return true;
                    };
                    resolve_haul_theft_card(state, card)
                }
                HeistSubMode::AbyssalWager => {
                    let delve = nh.delve;
                    if delve < 3 || state.is_sanctuary_active() {
                        if let ArchetypeState::NoHonor(nh2) = &mut state.mode {
                            nh2.cased_this_turn = false;
                        }
                        return false;
                    }
                    let flips = if delve >= 6 { 2 } else { 1 };
                    let curr_coord = state.explorer.pos.coord;
                    let curr_mask = state
                        .board
                        .get(&curr_coord)
                        .map_or(0, |p| state.card(p.card_id).power_mask());
                    let mut busted = false;
                    for _ in 0..flips {
                        let Some(c) = draw_top(state) else {
                            state.phase = SoloPhase::GameOver {
                                outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                            };
                            return true;
                        };
                        if (state.card(c).power_mask() & curr_mask) != 0 {
                            busted = true;
                        }
                        state.discard_pile.push(c);
                    }
                    if busted {
                        let playmat = state.config.common.board.playmat_spec();
                        let mut dead = false;
                        if let ArchetypeState::NoHonor(nh2) = &mut state.mode {
                            nh2.delve = 0;
                            nh2.busts += 1;
                            nh2.lives = nh2.lives.saturating_sub(1);
                            dead = nh2.lives == 0;
                        }
                        if dead {
                            state.phase = SoloPhase::GameOver {
                                outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                            };
                            return true;
                        }
                        if curr_coord != HexCoord::ORIGIN {
                            discard_hex_with_stack(state, curr_coord);
                            if let Some(exp) = best_connected_explorer_on(
                                &state.board,
                                &state.cards,
                                HexCoord::ORIGIN,
                                playmat,
                            ) {
                                state.explorer = exp;
                                state.primary_triggered_hex = None;
                            }
                        }
                    }
                    false
                }
            }
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                rival_motion,
                net_target,
                obsession,
                coup,
                rival_board_mode,
                ..
            },
            ArchetypeState::UsurpersWake(_),
        ) => {
            if *rival_board_mode != RivalBoardMode::OffBoardMarket {
                return on_maze_rival::end_of_turn_on_maze_rival(state);
            }
            let mut need_refill_slots = Vec::new();
            let mut deck_out = false;
            let mut coup_outcome: Option<SoloOutcome> = None;
            let mut was_frozen_or_stunned = false;
            if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                was_frozen_or_stunned = uw.rival_frozen_this_turn || uw.rival_stunned;
                let w = uw.slots.len();
                let rs = uw.rival_slot as usize;
                let mut stole = false;
                if !uw.rival_frozen_this_turn
                    && !uw.rival_embargoed_this_turn
                    && !uw.rival_stunned
                    && !uw.protected_this_turn[rs]
                    && let Some(stolen) = uw.slots[rs].take()
                {
                    uw.rival_claimed.push(stolen);
                    uw.pending_refill[rs] = true;
                    uw.rival_steals += 1;
                    stole = true;
                }

                // Wave-2 early Coup / Confirmed Margin evaluation right after collection!
                let net = uw.player_claimed.len() as i16 - uw.hazard_debt;
                let riv = uw.rival_claimed.len() as i16;
                let lead = net - riv;
                match coup {
                    UsurperCoupRule::None => {}
                    UsurperCoupRule::SimpleCoup { target, margin } => {
                        if net >= *target && lead >= *margin {
                            uw.ended_by_coup = true;
                            coup_outcome = Some(SoloOutcome::Victory);
                        } else if riv >= *target && -lead >= *margin {
                            uw.ended_by_coup = true;
                            coup_outcome = Some(SoloOutcome::Defeat(SoloDefeatReason::RivalBeatTarget));
                        }
                    }
                    UsurperCoupRule::DenialCoup { target, margin } => {
                        if net >= *target && lead >= *margin && uw.denied_rival_this_turn {
                            uw.ended_by_coup = true;
                            coup_outcome = Some(SoloOutcome::Victory);
                        } else if riv >= *target && -lead >= *margin {
                            uw.ended_by_coup = true;
                            coup_outcome = Some(SoloOutcome::Defeat(SoloDefeatReason::RivalBeatTarget));
                        }
                    }
                    UsurperCoupRule::ConfirmedMargin { margin, turns } => {
                        if lead >= *margin {
                            uw.lead_streak = uw.lead_streak.max(0).saturating_add(1);
                        } else if -lead >= *margin {
                            uw.lead_streak = uw.lead_streak.min(0).saturating_sub(1);
                        } else {
                            uw.lead_streak = 0;
                        }
                        let t = *turns as i8;
                        if uw.lead_streak >= t {
                            uw.ended_by_coup = true;
                            coup_outcome = Some(SoloOutcome::Victory);
                        } else if uw.lead_streak <= -t {
                            uw.ended_by_coup = true;
                            coup_outcome = Some(SoloOutcome::Defeat(SoloDefeatReason::RivalBeatTarget));
                        }
                    }
                }

                // Advance Rival unless frozen or stunned.
                if coup_outcome.is_none() && !uw.rival_frozen_this_turn && !uw.rival_stunned && w > 1 {
                    let mut redirected = false;
                    if *obsession == UsurperObsession::FixedRedirectDenyStun
                        && let Some(persona) = uw.usurper_persona
                    {
                        let p_mask = state.cards[(persona as usize) - 1].power_mask();
                        let mut match_slot: Option<usize> = None;
                        let mut match_cnt = 0usize;
                        for (i, slot) in uw.slots.iter().enumerate() {
                            if let Some(cid) = slot
                                && (state.cards[(*cid as usize) - 1].power_mask() & p_mask) != 0
                            {
                                match_slot = Some(i);
                                match_cnt += 1;
                            }
                        }
                        if match_cnt == 1
                            && let Some(target_idx) = match_slot
                        {
                            uw.rival_slot = target_idx as u8;
                            uw.obsession_triggers += 1;
                            redirected = true;
                        }
                    }
                    if !redirected {
                        let steps = match rival_motion {
                            RivalMotion::DoubleOnSteal if stole => 2,
                            RivalMotion::Bounce | RivalMotion::Cycle | RivalMotion::DoubleOnSteal => 1,
                        };
                        for _ in 0..steps {
                            match rival_motion {
                                RivalMotion::Cycle => {
                                    uw.rival_slot = ((uw.rival_slot as usize + 1) % w) as u8;
                                }
                                RivalMotion::Bounce | RivalMotion::DoubleOnSteal => {
                                    if uw.rival_dir_right {
                                        if (uw.rival_slot as usize) + 1 >= w {
                                            uw.rival_dir_right = false;
                                            uw.rival_slot = uw.rival_slot.saturating_sub(1);
                                        } else {
                                            uw.rival_slot += 1;
                                        }
                                    } else if uw.rival_slot == 0 {
                                        uw.rival_dir_right = true;
                                        uw.rival_slot += 1;
                                    } else {
                                        uw.rival_slot -= 1;
                                    }
                                }
                            }
                        }
                    }
                }
                for (i, pr) in uw.pending_refill.iter_mut().enumerate() {
                    if *pr {
                        need_refill_slots.push(i);
                        *pr = false;
                    }
                }
                uw.protected_this_turn.fill(false);
                uw.claims_this_turn = 0;
                uw.rival_frozen_this_turn = false;
                uw.rival_embargoed_this_turn = false;
                uw.rival_stunned = uw.rival_stunned_pending;
                uw.rival_stunned_pending = false;
                uw.denied_rival_this_turn = false;
            }
            if let Some(outcome) = coup_outcome {
                state.phase = SoloPhase::GameOver { outcome };
                return true;
            }
            let mut refilled_slots: Vec<usize> = Vec::with_capacity(need_refill_slots.len());
            for idx in need_refill_slots {
                if let Some(c) = draw_top(state) {
                    if let ArchetypeState::UsurpersWake(uw) = &mut state.mode
                        && let Some(prev) = uw.slots[idx].replace(c)
                    {
                        state.discard_pile.push(prev);
                    }
                    refilled_slots.push(idx);
                } else {
                    deck_out = true;
                }
            }
            if deck_out {
                let won = if let ArchetypeState::UsurpersWake(uw) = &state.mode {
                    let net = uw.player_claimed.len() as i16 - uw.hazard_debt;
                    net > uw.rival_claimed.len() as i16 && net >= *net_target
                } else {
                    false
                };
                state.phase = SoloPhase::GameOver {
                    outcome: if won {
                        SoloOutcome::Victory
                    } else {
                        SoloOutcome::Defeat(SoloDefeatReason::RivalBeatTarget)
                    },
                };
                return true;
            }
            // Wave-2 `LivingObsession`: matching refill telegraphs jump unless Rival was Frozen/Stunned!
            if *obsession == UsurperObsession::LivingObsession
                && !was_frozen_or_stunned
                && !refilled_slots.is_empty()
                && let ArchetypeState::UsurpersWake(uw) = &mut state.mode
                && let Some(face_id) = uw.rival_claimed.last().copied().or(uw.usurper_persona)
            {
                let face_mask = state.cards[(face_id as usize) - 1].power_mask();
                let cur_rs = uw.rival_slot as usize;
                let mut best: Option<(usize, usize)> = None;
                for idx in refilled_slots {
                    if let Some(cid) = uw.slots[idx]
                        && (state.cards[(cid as usize) - 1].power_mask() & face_mask) != 0
                    {
                        let key = (idx.abs_diff(cur_rs), idx);
                        if best.is_none_or(|b| key < b) {
                            best = Some(key);
                        }
                    }
                }
                if let Some((_, target_idx)) = best {
                    uw.rival_slot = target_idx as u8;
                    uw.obsession_triggers += 1;
                }
            }
            false
        }
        (SoloArchetypeConfig::TheFerryman { .. }, ArchetypeState::Ferryman(_)) => {
            if let ArchetypeState::Ferryman(f) = &mut state.mode {
                f.prev_turn_placed_coord = f.last_placed_coord;
                f.delivered_this_turn = false;
            }
            false
        }
        (SoloArchetypeConfig::OuroborosHex { .. }, ArchetypeState::Ouroboros(_)) => {
            if let ArchetypeState::Ouroboros(ob) = &mut state.mode {
                ob.reward_used_this_turn = false;
                ob.reward_available = false;
            }
            false
        }
        (SoloArchetypeConfig::PatronTour { .. }, ArchetypeState::PatronTour(_)) => {
            patron_tour::end_of_turn_patron_tour(state)
        }
        _ => false,
    }
}

/// Resolves a single Theft card in `NoHonorAmongThieves::HaulExtraction`. Returns `true` on `GameOver`.
pub fn resolve_haul_theft_card(state: &mut SoloState, card: CardId) -> bool {
    let sanc = state.is_sanctuary_active();
    let card_mask = state.card(card).power_mask();
    let mut busted = false;
    let mut shielded_discard = false;
    let mut dead = false;
    if let ArchetypeState::NoHonor(nh) = &mut state.mode {
        nh.cased_this_turn = false;
        let concealed_mask = nh.concealed_power.map_or(0u16, Power::bit);
        let haul_mask = nh
            .haul
            .iter()
            .fold(0u16, |acc, &id| acc | state.cards[(id as usize) - 1].power_mask())
            & !concealed_mask;
        nh.concealed_power = None;
        if (card_mask & haul_mask) != 0 {
            if sanc {
                shielded_discard = true;
            } else {
                busted = true;
                nh.busts += 1;
                nh.lives = nh.lives.saturating_sub(1);
                dead = nh.lives == 0;
            }
        } else {
            nh.haul.push(card);
            nh.max_haul_seen = nh.max_haul_seen.max(nh.haul.len() as u8);
        }
    }
    if shielded_discard {
        state.discard_pile.push(card);
    } else if busted {
        if let ArchetypeState::NoHonor(nh) = &mut state.mode {
            state.discard_pile.append(&mut nh.haul);
        }
        state.discard_pile.push(card);
        if dead {
            state.phase = SoloPhase::GameOver {
                outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
            };
            return true;
        }
    }
    false
}

fn run_hunter_phase(
    state: &mut SoloState,
    motion: HunterMotion,
    hunger_ambush: bool,
    severity: StrikeSeverity,
    relocation: HunterRelocation,
    predator_mode: ShadowPredatorMode,
) -> bool {
    let playmat = state.config.common.board.playmat_spec();
    let loud = state.turn_loud || state.turn_score_gained >= 2;
    let sanc = state.is_sanctuary_active();
    let mut skip_hunter = [false; 4];
    let mut gaze_locked = [false; 4];
    let hunter_count = if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
        sh.dared_this_turn = false;
        sh.dared_bounty_this_turn = false;
        sh.banked_this_turn = false;
        for (i, h) in sh.hunters.iter_mut().enumerate().take(4) {
            let was_stunned = h.stunned;
            h.stunned = false;
            skip_hunter[i] = h.command_moved_this_turn || was_stunned;
            gaze_locked[i] = h.gaze_locked_this_turn;
            h.command_moved_this_turn = false;
            h.gaze_locked_this_turn = false;
        }
        sh.hunters.len()
    } else {
        return false;
    };

    match motion {
        HunterMotion::PathFollow {
            quiet_steps,
            surge_steps,
        } => {
            let steps = if loud { surge_steps } else { quiet_steps };
            for hi in 0..hunter_count {
                if hi < 4 && skip_hunter[hi] {
                    continue;
                }
                let mut exited_any = false;
                let mut voided = false;
                let mut hit_explorer_prev: Option<ExplorerState> = None;
                for _ in 0..steps {
                    let h_pos = if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                        sh.hunters[hi].pos
                    } else {
                        return false;
                    };
                    let outcome = solo_step_explorer(state, h_pos);
                    let (next_pos, entered) = match outcome {
                        StepOutcome::Move {
                            next,
                            entered_coord,
                        } => (next, entered_coord),
                        StepOutcome::Choice { options } => {
                            let chosen = choose_hunter_branch(
                                &state.board,
                                playmat,
                                h_pos.pos.coord,
                                state.explorer.pos.coord,
                                options,
                            );
                            let picked = if options[0].branch == chosen {
                                options[0]
                            } else {
                                options[1]
                            };
                            (picked.next, picked.entered_coord)
                        }
                        StepOutcome::DeadEnd => {
                            if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                                sh.hunters[hi].pos.facing = sh.hunters[hi].pos.facing.flip();
                            }
                            continue;
                        }
                        StepOutcome::Void => {
                            voided = true;
                            break;
                        }
                    };
                    let prev_coord = h_pos.pos.coord;
                    if let Some(ec) = entered {
                        if ec == state.explorer.pos.coord && sanc {
                            // Sanctuary repels the Hunter before it occupies Explorer's hex or devours prev_coord!
                            hit_explorer_prev = Some(h_pos);
                            break;
                        }
                        exited_any = true;
                        // Move hunter onto `next_pos`.
                        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                            sh.hunters[hi].pos = next_pos;
                        }
                        // Devour exited tile if uninhabited by ANY pawn and not Sanctuary-warded.
                        let other_pawn_on_prev = occupied_or_pinned_coords(state).contains(&prev_coord);
                        let warded = sanc && hex_distance(prev_coord, state.explorer.pos.coord) <= 1;
                        if !other_pawn_on_prev
                            && !warded
                            && discard_hex_with_stack(state, prev_coord)
                        {
                            state.telemetry.hunter_devours += 1;
                        }
                        if ec == state.explorer.pos.coord {
                            hit_explorer_prev = Some(h_pos);
                            break;
                        }
                    } else if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                        sh.hunters[hi].pos = next_pos;
                    }
                }

                if let Some(prev_pos) = hit_explorer_prev {
                    if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                        sh.hunters[hi].idle_turns = 0;
                    }
                    apply_hunter_strike(state, hi, severity, relocation, Some(prev_pos));
                    if matches!(state.phase, SoloPhase::GameOver { .. }) {
                        return true;
                    }
                } else {
                    let trigger_ambush = if voided {
                        true
                    } else if exited_any {
                        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                            sh.hunters[hi].idle_turns = 0;
                        }
                        false
                    } else {
                        let idle = if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                            sh.hunters[hi].idle_turns = sh.hunters[hi].idle_turns.saturating_add(1);
                            sh.hunters[hi].idle_turns
                        } else {
                            0
                        };
                        hunger_ambush && idle >= 2
                    };
                    if trigger_ambush {
                        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                            sh.hunters[hi].idle_turns = 0;
                        }
                        state.telemetry.hunter_ambushes += 1;
                        let goal_mask = active_goal_power_mask(state);
                        let cur_coord = if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                            sh.hunters[hi].pos.pos.coord
                        } else {
                            return false;
                        };
                        let mut others = occupied_or_pinned_coords(state);
                        others.push(cur_coord);
                        if let Some(new_pos) = find_hunter_relocation(
                            state,
                            state.explorer.pos.coord,
                            goal_mask,
                            others.as_slice(),
                            false,
                        ) {
                            if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                                sh.hunters[hi].pos = new_pos;
                            }
                            let warded =
                                sanc && hex_distance(cur_coord, state.explorer.pos.coord) <= 1;
                            let other_on_cur = occupied_or_pinned_coords(state).contains(&cur_coord);
                            if !other_on_cur
                                && !warded
                                && discard_hex_with_stack(state, cur_coord)
                            {
                                state.telemetry.hunter_devours += 1;
                            }
                        }
                    }
                }
            }
        }
        HunterMotion::WallPhaseHalfPerTurn
        | HunterMotion::LoudTriggeredOneHex
        | HunterMotion::AlwaysOneHexToward
        | HunterMotion::ScoreTriggeredOneHex
        | HunterMotion::ClockworkPursue => {
            let is_loud_step = match motion {
                HunterMotion::WallPhaseHalfPerTurn => {
                    if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                        sh.wall_phase_parity = !sh.wall_phase_parity;
                        sh.wall_phase_parity
                    } else {
                        false
                    }
                }
                HunterMotion::LoudTriggeredOneHex => state.turn_loud || state.turn_score_gained >= 1,
                HunterMotion::AlwaysOneHexToward | HunterMotion::ClockworkPursue => true,
                HunterMotion::ScoreTriggeredOneHex => state.turn_score_gained >= 1,
                HunterMotion::PathFollow { .. } => false,
            };
            let exp_coord = state.explorer.pos.coord;
            let exp_on_scored_hex =
                state.has_actor_scored_coord_this_turn(SoloActor::Primary, exp_coord);

            for hi in 0..hunter_count {
                if hi < 4 && skip_hunter[hi] {
                    continue;
                }
                let (h_pos, mislead, mut h_gaze) =
                    if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                        (
                            sh.hunters[hi].pos,
                            sh.hunters[hi].mislead_edge.take(),
                            sh.hunters[hi].gaze_edge,
                        )
                    } else {
                        return false;
                    };
                let h_coord = h_pos.pos.coord;
                let mut other_hunters = crate::board::CoordSet8::new();
                if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                    for (oi, oh) in sh.hunters.iter().enumerate() {
                        if oi != hi {
                            other_hunters.push(oh.pos.pos.coord);
                        }
                    }
                }

                let mut struck_this_hunter = false;
                if is_loud_step {
                    // Honor Charm mislead direction first if occupied & free of other hunters!
                    let forced_adj = mislead.and_then(|edge| {
                        let nc = neighbor_coord(h_coord, edge);
                        (state.board.contains_key(&nc) && !other_hunters.contains(&nc))
                            .then_some((edge, nc))
                    });
                    // Wave-4.5: ClockworkPursue marches straight along Gaze arrow if occupied, else
                    // pivots clockwise to closest occupied neighbor; ALL homing modes break ties
                    // 100% physically clockwise from the Hunter's Gaze arrow (ZERO axial `(q, r)` ties!).
                    let clockwork_fwd = (motion == HunterMotion::ClockworkPursue).then(|| {
                        let nc = neighbor_coord(h_coord, h_gaze);
                        (state.board.contains_key(&nc) && !other_hunters.contains(&nc))
                            .then_some((h_gaze, nc))
                    }).flatten();
                    let best_adj = forced_adj.or(clockwork_fwd).or_else(|| {
                        ALL_EDGES
                            .iter()
                            .map(|&e| (e, neighbor_coord(h_coord, e)))
                            .filter(|(_, c)| state.board.contains_key(c) && !other_hunters.contains(c))
                            .min_by_key(|&(e, c)| (hex_distance(c, exp_coord), (e + 6 - h_gaze) % 6))
                    });
                    if let Some((step_edge, nc)) = best_adj
                        && let Some(np) = first_valid_explorer_on(&state.board, &state.cards, nc)
                    {
                        if !(hi < 4 && gaze_locked[hi]) {
                            h_gaze = step_edge;
                        }
                        if nc == exp_coord {
                            if !sanc
                                && let ArchetypeState::ShadowHunt(sh) = &mut state.mode
                            {
                                sh.hunters[hi].pos = np;
                                sh.hunters[hi].gaze_edge = h_gaze;
                            }
                            apply_hunter_strike(state, hi, severity, relocation, Some(h_pos));
                            if matches!(state.phase, SoloPhase::GameOver { .. }) {
                                return true;
                            }
                            struck_this_hunter = true;
                        } else if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                            sh.hunters[hi].pos = np;
                            sh.hunters[hi].gaze_edge = h_gaze;
                        }
                    }
                } else if predator_mode == ShadowPredatorMode::BloodScentGoalProwl {
                    // Quiet Goal Prowl: step 1 occupied hex toward nearest Goal-matching board hex (never onto Explorer).
                    let goal_mask = active_goal_power_mask(state);
                    let target_goal_coord = if goal_mask != 0 {
                        state
                            .board
                            .values()
                            .filter(|p| {
                                p.coord != h_coord
                                    && (state.cards[(p.card_id as usize) - 1].power_mask() & goal_mask)
                                        != 0
                            })
                            .map(|p| p.coord)
                            .min_by_key(|&c| {
                                (hex_distance(h_coord, c), hex_distance(exp_coord, c), c.q, c.r)
                            })
                    } else {
                        None
                    };
                    if let Some(tg) = target_goal_coord {
                        let forced_adj = mislead.and_then(|edge| {
                            let nc = neighbor_coord(h_coord, edge);
                            (state.board.contains_key(&nc)
                                && nc != exp_coord
                                && !other_hunters.contains(&nc))
                                .then_some(nc)
                        });
                        let best_adj = forced_adj.or_else(|| {
                            ALL_EDGES
                                .iter()
                                .map(|&e| neighbor_coord(h_coord, e))
                                .filter(|c| {
                                    state.board.contains_key(c)
                                        && *c != exp_coord
                                        && !other_hunters.contains(c)
                                })
                                .min_by_key(|c| (hex_distance(*c, tg), hex_distance(*c, exp_coord), c.q, c.r))
                        });
                        if let Some(nc) = best_adj
                            && let Some(np) = first_valid_explorer_on(&state.board, &state.cards, nc)
                            && let ArchetypeState::ShadowHunt(sh) = &mut state.mode
                        {
                            sh.hunters[hi].pos = np;
                        }
                    }
                }

                if struck_this_hunter {
                    continue;
                }

                // Post-step Wave-2 predator strike geometry!
                let cur_h_coord = if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                    sh.hunters[hi].pos.pos.coord
                } else {
                    return false;
                };
                match predator_mode {
                    ShadowPredatorMode::Classic => {}
                    ShadowPredatorMode::BloodScent | ShadowPredatorMode::BloodScentGoalProwl => {
                        if is_loud_step
                            && exp_on_scored_hex
                            && hex_distance(cur_h_coord, exp_coord) == 1
                        {
                            let landed = apply_hunter_strike(state, hi, severity, relocation, None);
                            if landed && let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                                sh.blood_scent_strikes += 1;
                            }
                            if matches!(state.phase, SoloPhase::GameOver { .. }) {
                                return true;
                            }
                        }
                    }
                    ShadowPredatorMode::TheGaze => {
                        // Straight contiguous occupied-hex LOS along `h_gaze` (empty hex blocks LOS!).
                        let skip_charge = matches!(
                            state.config.archetype,
                            SoloArchetypeConfig::ShadowHunt {
                                gaze_dare: true,
                                ..
                            }
                        );
                        if let Some(dist) = is_on_sightline(&state.board, cur_h_coord, h_gaze, exp_coord) {
                            let mut prev_occupied = cur_h_coord;
                            for _ in 1..dist {
                                prev_occupied = neighbor_coord(prev_occupied, h_gaze);
                            }
                            if !skip_charge
                                && !sanc
                                && prev_occupied != cur_h_coord
                                && !other_hunters.contains(&prev_occupied)
                                && let Some(charge_pos) =
                                    first_valid_explorer_on(&state.board, &state.cards, prev_occupied)
                                && let ArchetypeState::ShadowHunt(sh) = &mut state.mode
                            {
                                sh.hunters[hi].pos = charge_pos;
                            }
                            let landed = apply_hunter_strike(state, hi, severity, relocation, None);
                            if landed && let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                                sh.gaze_strikes += 1;
                            }
                            if matches!(state.phase, SoloPhase::GameOver { .. }) {
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }
    false
}

/// Checks clock-end defeat conditions for `SeparateClock` or `DeckAsClock`.
pub fn check_clock_expiration(state: &mut SoloState) -> bool {
    match state.config.common.clock {
        ClockCoupling::SeparateClock { .. } => {
            if let Some(c) = state.clock_pile.pop() {
                state.discard_pile.push(c);
            }
            if state.clock_pile.is_empty() {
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
                    state.phase = SoloPhase::GameOver {
                        outcome: if won {
                            SoloOutcome::Victory
                        } else {
                            SoloOutcome::Defeat(SoloDefeatReason::RivalBeatTarget)
                        },
                    };
                } else {
                    state.phase = SoloPhase::GameOver {
                        outcome: SoloOutcome::Defeat(SoloDefeatReason::ClockExpired),
                    };
                }
                return true;
            }
        }
        ClockCoupling::DeckAsClock { .. } => {}
    }
    false
}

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
                        let t = labyrinth_rules::graph::get_world_tile_type(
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
