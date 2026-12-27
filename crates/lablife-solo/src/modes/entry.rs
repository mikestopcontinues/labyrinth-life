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

use super::hunter::apply_hunter_strike;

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

pub(super) fn perform_heist_cashout(state: &mut SoloState, sub_mode: HeistSubMode, bank_target: u8) {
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

