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

use super::hunter::{apply_hunter_strike, run_hunter_phase};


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
