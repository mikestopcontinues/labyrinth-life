use crate::cards::draw_top;
use crate::config::{RivalMotion, SoloArchetypeConfig, UsurperCoupRule, UsurperObsession};
use crate::types::{ArchetypeState, SoloDefeatReason, SoloOutcome, SoloPhase, SoloState};

/// End-of-turn resolution for legacy off-board market *Usurper's Wake* (Rival steals, Coup
/// checks, Rival motion/obsession redirects, slot refills, and `LivingObsession` jumps).
pub(in crate::modes) fn end_of_turn_usurpers_offboard(state: &mut SoloState) -> bool {
    let cfg = state.config.clone();
    let SoloArchetypeConfig::UsurpersWake {
        rival_motion,
        net_target,
        obsession,
        coup,
        ..
    } = &cfg.archetype
    else {
        return false;
    };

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
