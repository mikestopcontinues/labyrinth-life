use crate::cards::{draw_top, shares_any_power};
use crate::config::{OtherYouSynergy, SoloArchetypeConfig};
use crate::modes::dispatch::non_lead_actor;
use crate::types::{
    ArchetypeState, SoloActor, SoloDefeatReason, SoloOutcome, SoloPhase, SoloState,
};
use lablife_rules::hex::hex_distance;

/// End-of-turn resolution for *The Other You* (tether, synergy, pending banks, Muse Wave-2,
/// spent reunion, tandem bonuses, and lead alternation).
pub(in crate::modes) fn end_of_turn_other_you(state: &mut SoloState) -> bool {
    let cfg = state.config.clone();
    let SoloArchetypeConfig::TheOtherYou {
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
    } = &cfg.archetype
    else {
        return false;
    };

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
                    if oy.pending_bank_a && oy.pending_bank_b && a_len < quota && b_len < quota {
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
        oy.eye_contact_triggered_this_turn = false;
        if tandem_start_hit {
            if want_draw_a {
                oy.hits_a = oy
                    .hits_a
                    .max(1u8.min(goal_entries_to_bank.saturating_sub(1)));
            }
            if want_draw_b {
                oy.hits_b = oy
                    .hits_b
                    .max(1u8.min(goal_entries_to_bank.saturating_sub(1)));
            }
        }
    }
    false
}
