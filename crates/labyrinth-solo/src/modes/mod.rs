use crate::board::{
    best_connected_explorer_on, choose_hunter_branch, discard_hex_with_stack,
    find_connecting_rotation, find_gate_setup_rotation, find_hunter_relocation,
    first_valid_explorer_on, gate_has_usable_through_route, occupied_or_pinned_coords,
    ouroboros_gate_coords, ouroboros_r3_arm_coords, place_setup_card, solo_step_explorer,
    verify_ouroboros_circuit,
};
use crate::cards::{draw_top, mark_top_known, shares_any_power};
use crate::config::{
    ArithmeticPhilosophyMode, ArithmeticSubMode, CasingBonus, ClockCoupling,
    ExtractionZone, FerryValidation, HeistSubMode, HunterMotion, NextDestRule,
    OuroborosReward, OverpayPenalty, RivalMotion, SoloArchetypeConfig,
    StrikeSeverity,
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
        SoloArchetypeConfig::TheOtherYou { cadence, lives, .. } => {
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
            let steps = if *cadence == crate::config::DualCadence::Both4 {
                4
            } else {
                5
            };
            if matches!(initial_phase, SoloPhase::Move { .. }) {
                initial_phase = SoloPhase::Move {
                    actor: SoloActor::Primary,
                    steps_remaining: steps,
                    kind: crate::types::MoveKind::Normal,
                    after: match cadence {
                        crate::config::DualCadence::Alternate => AfterSoloMove::PlayCard,
                        crate::config::DualCadence::Both4 | crate::config::DualCadence::Both5 => {
                            AfterSoloMove::SecondExplorerMove {
                                actor: SoloActor::Partner,
                                steps,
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
                }),
                initial_phase,
            ))
        }
        SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            torches,
            ..
        } => {
            let goal = take_card(pool)?;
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
                });
            }
            Ok((
                board,
                default_explorer,
                ArchetypeState::ShadowHunt(ShadowHuntState {
                    hunters,
                    goal: Some(goal),
                    goal_hits: 0,
                    banked_goals: Vec::new(),
                    points: 0,
                    torches: *torches,
                    wall_phase_parity: false,
                }),
                initial_phase,
            ))
        }
        SoloArchetypeConfig::DevilsArithmetic {
            sub_mode,
            tribute_split,
            lives,
            ..
        } => {
            let c0 = take_card(pool)?;
            let c1 = take_card(pool)?;
            let c2 = take_card(pool)?;
            let mut tribute_piles: [Vec<CardId>; 3] = [Vec::new(), Vec::new(), Vec::new()];
            let mut tribute_counts = [0u8; 3];
            if *sub_mode == ArithmeticSubMode::ExactTribute {
                for (i, &cnt) in tribute_split.iter().enumerate() {
                    tribute_counts[i] = cnt;
                    for _ in 0..cnt {
                        tribute_piles[i].push(take_card(pool)?);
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
                    contracts: [c0, c1, c2],
                    tribute_counts,
                    tribute_piles,
                    contradiction_scores: [0, 0, 0],
                    role_offset: 0,
                    lives: *lives,
                    overpay_events: 0,
                }),
                initial_phase,
            ))
        }
        SoloArchetypeConfig::NoHonorAmongThieves { escapes, lives, .. } => {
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
                }),
                initial_phase,
            ))
        }
        SoloArchetypeConfig::UsurpersWake { market_width, .. } => {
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
                }),
                initial_phase,
            ))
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
        ArchetypeState::ShadowHunt(sh) => sh.goal.map_or(0, |id| state.card(id).power_mask()),
        ArchetypeState::DevilsArithmetic(da) => da
            .contracts
            .iter()
            .fold(0u16, |acc, &c| acc | state.card(c).power_mask()),
        ArchetypeState::NoHonor(nh) => nh.goal.map_or(0, |id| state.card(id).power_mask()),
        ArchetypeState::UsurpersWake(uw) => uw
            .slots
            .iter()
            .flatten()
            .fold(0u16, |acc, &c| acc | state.card(c).power_mask()),
        ArchetypeState::Ferryman(f) => f.goal.map_or(0, |id| state.card(id).power_mask()),
        ArchetypeState::Ouroboros(ob) => ob.goal.map_or(0, |id| state.card(id).power_mask()),
    }
}

/// Objective coordinates anchoring placement / Stealth candidate truncation (fixes M4!).
pub fn objective_anchors(state: &SoloState) -> Vec<HexCoord> {
    let mut anchors = Vec::with_capacity(6);
    anchors.push(state.explorer.pos.coord);
    match &state.mode {
        ArchetypeState::OtherYou(oy) => anchors.push(oy.partner.pos.coord),
        ArchetypeState::ShadowHunt(sh) => {
            for h in &sh.hunters {
                anchors.push(h.pos.pos.coord);
            }
        }
        ArchetypeState::NoHonor(_) => anchors.push(HexCoord::ORIGIN),
        ArchetypeState::Ferryman(f) => {
            anchors.push(if f.carrying {
                f.dest_coord
            } else {
                f.passenger_coord
            });
            anchors.push(f.dest_coord);
        }
        ArchetypeState::Ouroboros(ob) => anchors.extend_from_slice(&ob.gate_coords),
        ArchetypeState::DevilsArithmetic(_) | ArchetypeState::UsurpersWake(_) => {}
    }
    anchors
}

/// Returns whether `actor` currently holds a live replaceable Goal (for Void optional swap).
pub fn has_swappable_goal(state: &SoloState, actor: SoloActor) -> bool {
    match &state.mode {
        ArchetypeState::DevilsArithmetic(_) => false,
        ArchetypeState::OtherYou(oy) => match actor {
            SoloActor::Primary => oy.goal_a.is_some(),
            SoloActor::Partner => oy.goal_b.is_some(),
            SoloActor::Hunter(_) => false,
        },
        ArchetypeState::ShadowHunt(sh) => sh.goal.is_some(),
        ArchetypeState::NoHonor(nh) => nh.goal.is_some(),
        ArchetypeState::Ferryman(f) => f.goal.is_some(),
        ArchetypeState::Ouroboros(ob) => ob.goal.is_some(),
        ArchetypeState::UsurpersWake(uw) => uw
            .slots
            .get(uw.rival_slot as usize)
            .is_some_and(Option::is_some),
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
            SoloActor::Primary | SoloActor::Partner | SoloActor::Hunter(_) => {
                state.discard_pile.push(new_card_id);
            }
        },
        ArchetypeState::ShadowHunt(sh) => {
            if let Some(old) = sh.goal.replace(new_card_id) {
                state.discard_pile.push(old);
            }
            sh.goal_hits = 0;
        }
        ArchetypeState::NoHonor(nh) => {
            if let Some(old) = nh.goal.replace(new_card_id) {
                state.discard_pile.push(old);
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
            let s = uw.rival_slot as usize;
            if uw.slots.get(s).is_some_and(Option::is_some) {
                if let Some(old) = uw.slots[s].replace(new_card_id) {
                    state.discard_pile.push(old);
                }
                uw.pending_refill[s] = false;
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
        | ArchetypeState::Ouroboros(_) => SoloActor::Primary,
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
        | ArchetypeState::Ouroboros(_) => SoloActor::Primary,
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
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            // Check twin collision first!
            let (my_coord, other_coord) = match actor {
                SoloActor::Primary => (coord, oy.partner.pos.coord),
                SoloActor::Partner => (coord, state.explorer.pos.coord),
                SoloActor::Hunter(_) => return false,
            };
            if my_coord == other_coord && !sanc_active {
                state.telemetry.partner_collisions += 1;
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
            let (is_a, goal_opt, hits, pending, banked_len) = match actor {
                SoloActor::Primary => (
                    true,
                    oy.goal_a,
                    &mut oy.hits_a,
                    &mut oy.pending_bank_a,
                    oy.banked_a.len(),
                ),
                SoloActor::Partner => (
                    false,
                    oy.goal_b,
                    &mut oy.hits_b,
                    &mut oy.pending_bank_b,
                    oy.banked_b.len(),
                ),
                SoloActor::Hunter(_) => return false,
            };
            if banked_len >= *goal_quota_each as usize || *pending {
                return false;
            }
            if let Some(gid) = goal_opt
                && (card_mask & state.cards[(gid as usize) - 1].power_mask()) != 0
                && !state.turn_scored_coords.contains(&(actor, coord))
            {
                state.turn_scored_coords.push((actor, coord));
                *hits = hits.saturating_add(1).min(*goal_entries_to_bank);
                if *hits >= *goal_entries_to_bank {
                    *pending = true;
                }
                state.turn_score_gained += 1;
                let _ = is_a;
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
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            if let SoloActor::Hunter(hi) = actor {
                if coord == state.explorer.pos.coord {
                    apply_hunter_strike(state, hi as usize, *strike_severity, None);
                }
                return false;
            }
            // Explorer stepping onto Hunter triggers Strike; if Explorer survives (or Sanctuary
            // repels Hunter), fall through to Goal scoring + WakeCollapse (Audit Loop 2 H2!).
            if let Some(hi) = sh.hunters.iter().position(|h| h.pos.pos.coord == coord) {
                apply_hunter_strike(state, hi, *strike_severity, None);
                if matches!(state.phase, SoloPhase::GameOver { .. }) {
                    return false;
                }
            }
            if let ArchetypeState::ShadowHunt(sh) = &mut state.mode
                && let Some(gid) = sh.goal
                && (card_mask & state.cards[(gid as usize) - 1].power_mask()) != 0
                && !state.turn_scored_coords.contains(&(actor, coord))
            {
                state.turn_scored_coords.push((actor, coord));
                sh.points += 1;
                sh.goal_hits += 1;
                state.turn_score_gained += 1;
                let reached_target = sh.points >= *target_points;
                let should_bank = sh.goal_hits >= *goal_entries_to_bank;
                record_scored_telemetry(&mut state.telemetry, coord);
                if should_bank {
                    if let Some(old_g) = sh.goal.take() {
                        sh.banked_goals.push(old_g);
                    }
                    sh.goal_hits = 0;
                    if !reached_target {
                        let next_g = if state.crossroads_cards.is_empty() {
                            draw_top(state)
                        } else {
                            Some(state.crossroads_cards.remove(0))
                        };
                        if let ArchetypeState::ShadowHunt(sh2) = &mut state.mode {
                            sh2.goal = next_g;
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
                    let mut matched_any = false;
                    let mut overpaid = false;
                    let mut popped = Vec::new();
                    for i in 0..3 {
                        let c_mask = state.cards[(da.contracts[i] as usize) - 1].power_mask();
                        if (card_mask & c_mask) == 0 {
                            continue;
                        }
                        matched_any = true;
                        if da.tribute_counts[i] > 0 {
                            da.tribute_counts[i] -= 1;
                            if let Some(card) = da.tribute_piles[i].pop() {
                                popped.push(card);
                            }
                        } else if !sanc {
                            overpaid = true;
                        }
                    }
                    if matched_any {
                        let scored_positive = !popped.is_empty();
                        if scored_positive {
                            state.turn_scored_coords.push((actor, coord));
                        }
                        state.discard_pile.extend(popped);
                        if overpaid {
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
                            }
                        }
                        if scored_positive {
                            state.turn_score_gained += 1;
                            record_scored_telemetry(&mut state.telemetry, coord);
                        }
                        if da.tribute_counts == [0, 0, 0] {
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
                            OverpayPenalty::OneLife => {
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
            if *extraction_zone == ExtractionZone::OriginReturn
                && coord == HexCoord::ORIGIN
                && !nh.escaped_this_turn
            {
                let can_cash = match sub_mode {
                    HeistSubMode::HaulExtraction => !nh.haul.is_empty(),
                    HeistSubMode::AbyssalWager => nh.delve >= 4,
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
                }
                state.turn_score_gained += 1;
                record_scored_coord(state, coord);
                return cfg.common.erosion == crate::config::ErosionRule::WakeCollapse;
            }
            false
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                claim_cap_per_turn, ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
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
                    uw.player_claimed.push(claimed);
                }
                uw.protected_this_turn[idx] = true;
                // Refill AFTER Rival's end-of-turn check (fixes H3.4!).
                uw.pending_refill[idx] = true;
                uw.claims_this_turn += 1;
                if idx == rs {
                    uw.rival_denials += 1;
                }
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

fn apply_hunter_strike(
    state: &mut SoloState,
    hunter_idx: usize,
    severity: StrikeSeverity,
    prev_hunter_pos: Option<ExplorerState>,
) {
    if state.is_sanctuary_active() {
        // Sanctuary absorbs strike — Hunter harmlessly bounces back without co-locating on Explorer!
        let exp_coord = state.explorer.pos.coord;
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
            return;
        }
        let others = occupied_or_pinned_coords(state);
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
        return;
    }
    state.telemetry.hunter_strikes += 1;
    let mut burn_cards = 0usize;
    let mut defeated = false;
    if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
        match severity {
            StrikeSeverity::InstantLoss => defeated = true,
            StrikeSeverity::OneTorchMinus1 => {
                sh.torches = sh.torches.saturating_sub(1);
                sh.points = (sh.points - 1).max(0);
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
        return;
    }
    // Relocate Hunter farthest from Explorer.
    let others = occupied_or_pinned_coords(state);
    let new_pos = find_hunter_relocation(state, state.explorer.pos.coord, 0, others.as_slice(), true);
    if let (Some(np), ArchetypeState::ShadowHunt(sh)) = (new_pos, &mut state.mode)
        && let Some(h) = sh.hunters.get_mut(hunter_idx)
    {
        h.pos = np;
    }
}

/// Applies hazard penalty (Dead End or Void). Returns `true` if movement/turn terminates immediately
/// (`GameOver` or Void Escape).
pub fn on_hazard_hit(state: &mut SoloState, actor: SoloActor, is_void: bool) -> bool {
    // Commanded Hunter hitting a wall/void never penalizes the Explorer (Audit Loop 2 H2!).
    if matches!(actor, SoloActor::Hunter(_)) {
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
        && extraction_zone == ExtractionZone::VoidLeap
    {
        let can_cash = match sub_mode {
            HeistSubMode::HaulExtraction => !nh.haul.is_empty(),
            HeistSubMode::AbyssalWager => nh.delve >= 4,
        };
        if can_cash {
            perform_heist_cashout(state, sub_mode, bank_target);
            return true;
        }
    }

    if state.is_sanctuary_active() {
        return false;
    }

    let _ = actor;
    match &mut state.mode {
        ArchetypeState::OtherYou(oy) => {
            oy.lives = oy.lives.saturating_sub(1);
            if oy.lives == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                };
                return true;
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
            nh.cased_this_turn = false;
        }
        ArchetypeState::UsurpersWake(uw) => {
            uw.hazard_debt += 1;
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
    match &mut state.mode {
        ArchetypeState::OtherYou(oy) => {
            oy.lives = oy.lives.saturating_sub(1);
            if oy.lives == 0 {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                };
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
            nh.cased_this_turn = false;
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
                goal_quota_each,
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
                if !state.is_sanctuary_active()
                    && let ArchetypeState::OtherYou(oy) = &mut state.mode
                {
                    oy.lives = oy.lives.saturating_sub(1);
                    if oy.lives == 0 {
                        state.phase = SoloPhase::GameOver {
                            outcome: SoloOutcome::Defeat(SoloDefeatReason::OutOfLives),
                        };
                        return true;
                    }
                }
            }
            // 2. Resolve pending banks respecting `max_sync_gap` (fixes H3.1!).
            let quota = *goal_quota_each as usize;
            let mut want_draw_a = false;
            let mut want_draw_b = false;
            if let ArchetypeState::OtherYou(oy) = &mut state.mode {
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
                                    oy.banked_a.push(ga);
                                }
                                if let Some(gb) = oy.goal_b.take() {
                                    oy.banked_b.push(gb);
                                }
                                oy.hits_a = 0;
                                oy.hits_b = 0;
                                oy.pending_bank_a = false;
                                oy.pending_bank_b = false;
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
                                    oy.banked_a.push(ga);
                                }
                                oy.hits_a = 0;
                                oy.pending_bank_a = false;
                                want_draw_a = oy.banked_a.len() < quota;
                                progress = true;
                            } else if oy.pending_bank_a && a_len < quota {
                                state.telemetry.sync_blocks += 1;
                            }
                            if oy.pending_bank_b && b_len < quota && (b_len + 1) <= oy.banked_a.len() + g {
                                if let Some(gb) = oy.goal_b.take() {
                                    oy.banked_b.push(gb);
                                }
                                oy.hits_b = 0;
                                oy.pending_bank_b = false;
                                want_draw_b = oy.banked_b.len() < quota;
                                progress = true;
                            } else if oy.pending_bank_b && b_len < quota {
                                state.telemetry.sync_blocks += 1;
                            }
                        }
                        None => {
                            if oy.pending_bank_a && a_len < quota {
                                if let Some(ga) = oy.goal_a.take() {
                                    oy.banked_a.push(ga);
                                }
                                oy.hits_a = 0;
                                oy.pending_bank_a = false;
                                want_draw_a = oy.banked_a.len() < quota;
                            }
                            if oy.pending_bank_b && b_len < quota {
                                if let Some(gb) = oy.goal_b.take() {
                                    oy.banked_b.push(gb);
                                }
                                oy.hits_b = 0;
                                oy.pending_bank_b = false;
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
                oy.lead_is_a = !oy.lead_is_a;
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
            false
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                hunter_motion,
                hunger_ambush,
                strike_severity,
                ..
            },
            ArchetypeState::ShadowHunt(_),
        ) => {
            run_hunter_phase(state, *hunter_motion, *hunger_ambush, *strike_severity)
        }
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode,
                casing_bonus,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => {
            if nh.escaped_this_turn {
                if let ArchetypeState::NoHonor(nh2) = &mut state.mode {
                    nh2.escaped_this_turn = false;
                    nh2.cased_this_turn = false;
                    nh2.concealed_power = None;
                }
                return false;
            }
            match sub_mode {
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
                ..
            },
            ArchetypeState::UsurpersWake(_),
        ) => {
            let mut need_refill_slots = Vec::new();
            let mut deck_out = false;
            if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                let w = uw.slots.len();
                let rs = uw.rival_slot as usize;
                let mut stole = false;
                if !uw.rival_frozen_this_turn
                    && !uw.rival_embargoed_this_turn
                    && !uw.protected_this_turn[rs]
                    && let Some(stolen) = uw.slots[rs].take()
                {
                    uw.rival_claimed.push(stolen);
                    uw.pending_refill[rs] = true;
                    uw.rival_steals += 1;
                    stole = true;
                }
                // Advance Rival unless frozen.
                if !uw.rival_frozen_this_turn && w > 1 {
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
            }
            for idx in need_refill_slots {
                if let Some(c) = draw_top(state) {
                    if let ArchetypeState::UsurpersWake(uw) = &mut state.mode
                        && let Some(prev) = uw.slots[idx].replace(c)
                    {
                        state.discard_pile.push(prev);
                    }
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
) -> bool {
    let playmat = state.config.common.board.playmat_spec();
    let loud = state.turn_loud || state.turn_score_gained >= 2;
    let sanc = state.is_sanctuary_active();
    let mut skip_hunter = [false; 4];
    let hunter_count = if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
        for (i, h) in sh.hunters.iter_mut().enumerate().take(4) {
            skip_hunter[i] = h.command_moved_this_turn;
            h.command_moved_this_turn = false;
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
                    apply_hunter_strike(state, hi, severity, Some(prev_pos));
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
        HunterMotion::WallPhaseHalfPerTurn | HunterMotion::LoudTriggeredOneHex => {
            let should_move = match motion {
                HunterMotion::WallPhaseHalfPerTurn => {
                    if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                        sh.wall_phase_parity = !sh.wall_phase_parity;
                        sh.wall_phase_parity
                    } else {
                        false
                    }
                }
                HunterMotion::LoudTriggeredOneHex => state.turn_loud || state.turn_score_gained >= 1,
                HunterMotion::PathFollow { .. } => false,
            };
            if should_move {
                for hi in 0..hunter_count {
                    if hi < 4 && skip_hunter[hi] {
                        continue;
                    }
                    let (h_pos, mislead) = if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                        (sh.hunters[hi].pos, sh.hunters[hi].mislead_edge.take())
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
                    // Honor Charm mislead direction first if occupied & free of other hunters!
                    let forced_adj = mislead.and_then(|edge| {
                        let nc = neighbor_coord(h_coord, edge);
                        (state.board.contains_key(&nc) && !other_hunters.contains(&nc)).then_some(nc)
                    });
                    // Step ONLY onto occupied board hexes (fixes H3.2!).
                    let best_adj = forced_adj.or_else(|| {
                        ALL_EDGES
                            .iter()
                            .map(|&e| neighbor_coord(h_coord, e))
                            .filter(|c| state.board.contains_key(c) && !other_hunters.contains(c))
                            .min_by_key(|c| (hex_distance(*c, state.explorer.pos.coord), c.q, c.r))
                    });
                    if let Some(nc) = best_adj
                        && let Some(np) = first_valid_explorer_on(&state.board, &state.cards, nc)
                    {
                        if nc == state.explorer.pos.coord {
                            if !sanc
                                && let ArchetypeState::ShadowHunt(sh) = &mut state.mode
                            {
                                sh.hunters[hi].pos = np;
                            }
                            apply_hunter_strike(state, hi, severity, Some(h_pos));
                            if matches!(state.phase, SoloPhase::GameOver { .. }) {
                                return true;
                            }
                        } else if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                            sh.hunters[hi].pos = np;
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
                if let (SoloArchetypeConfig::UsurpersWake { net_target, .. }, ArchetypeState::UsurpersWake(uw)) =
                    (&state.config.archetype, &state.mode)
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
        | (SoloArchetypeConfig::ShadowHunt { .. }, ArchetypeState::ShadowHunt(_)) => {
            push_verbatim_pawn_charm(state, out);
        }
        (
            SoloArchetypeConfig::DevilsArithmetic { sub_mode, .. },
            ArchetypeState::DevilsArithmetic(da),
        ) => match sub_mode {
            ArithmeticSubMode::ExactTribute => {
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
                SoloActor::Hunter(_) => Facing::In,
            };
            // Drop 50% no-op option: Charm strictly flips partner facing!
            out.push(SoloAction::PowerCharmPawn {
                target,
                facing: cur_facing.flip(),
            });
        }
        (SoloArchetypeConfig::ShadowHunt { hunter_motion, .. }, ArchetypeState::ShadowHunt(sh)) => {
            match hunter_motion {
                HunterMotion::PathFollow { .. } => {
                    for (i, h) in sh.hunters.iter().enumerate() {
                        out.push(SoloAction::PowerCharmPawn {
                            target: SoloActor::Hunter(i as u8),
                            facing: h.pos.facing.flip(),
                        });
                    }
                }
                HunterMotion::WallPhaseHalfPerTurn | HunterMotion::LoudTriggeredOneHex => {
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
                ArchetypeState::DevilsArithmetic(_)
                | ArchetypeState::NoHonor(_)
                | ArchetypeState::UsurpersWake(_)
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
        (
            SoloArchetypeConfig::DevilsArithmetic { sub_mode, .. },
            ArchetypeState::DevilsArithmetic(_),
        ) => match sub_mode {
            ArithmeticSubMode::ExactTribute => out.push(SoloAction::PowerCommandSplitMove),
            ArithmeticSubMode::ContradictionRotate => {
                out.push(SoloAction::PowerCommandSwapGateTaboo);
            }
        },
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
            if uw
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
