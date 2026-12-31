use lablife_rules::graph::resolve_outer_neighbor;
use lablife_rules::hex::hex_distance;
use lablife_solo::board::{explorer_sightline_edge, is_on_sightline, sightline_ray};
use lablife_solo::config::{
    HunterMotion, OtherYouSynergy, PatronScoring, RivalBoardMode, ShadowPredatorMode,
    SoloArchetypeConfig, UsurperCoupRule,
};
use lablife_solo::types::{ArchetypeState, SoloOutcome, SoloPhase, SoloState};

/// Normalized objective progress in `[0.0, 1.0]` used for both heuristic guidance and
/// the smooth loss gradient inside `[-1.00, -0.75]`.
pub fn is_progress_value(state: &SoloState) -> f32 {
    if matches!(
        state.phase,
        SoloPhase::GameOver {
            outcome: SoloOutcome::Victory
        }
    ) {
        return 1.0;
    }
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::TheOtherYou {
                goal_quota_each,
                goal_entries_to_bank,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            let denom = f32::from(*goal_quota_each) * 2.0;
            let done = (oy.banked_a.len() + oy.banked_b.len()) as f32;
            let cap = *goal_entries_to_bank;
            let partial =
                f32::from(oy.hits_a.min(cap) + oy.hits_b.min(cap)) / f32::from(cap.max(1));
            ((done + partial * 0.8) / denom.max(1.0)).clamp(0.0, 0.96)
        }
        (SoloArchetypeConfig::ShadowHunt { target_points, .. }, ArchetypeState::ShadowHunt(sh)) => {
            (f32::from(sh.points) / f32::from((*target_points).max(1))).clamp(0.0, 1.0)
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                net_target,
                win_race_target,
                rival_race_target,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if let Some(wt) = win_race_target {
                let p_prog = (f32::from(uw.score_points) / f32::from((*wt).max(1))).clamp(0.0, 1.0);
                let rt = rival_race_target.unwrap_or(*wt).max(1);
                let r_safe = (1.0 - uw.rival_claimed.len() as f32 / f32::from(rt)).clamp(0.0, 1.0);
                (0.72 * p_prog + 0.28 * r_safe).clamp(0.0, 0.96)
            } else {
                // Dual-condition progress: BOTH `net >= net_target` AND `net > rival_claimed`!
                // Prevents losing games (e.g., player=12, rival=15) from falsely saturating at 1.0!
                let net = uw.player_claimed.len() as f32 - f32::from(uw.hazard_debt);
                let rival = uw.rival_claimed.len() as f32;
                let target_prog = (net.max(0.0) / f32::from((*net_target).max(1))).clamp(0.0, 1.0);
                let lead_prog = ((net - rival + 6.0) / 7.0).clamp(0.0, 1.0);
                (0.55 * target_prog + 0.45 * lead_prog).clamp(0.0, 0.92)
            }
        }
        (SoloArchetypeConfig::PatronTour { target_points, .. }, ArchetypeState::PatronTour(pt)) => {
            (f32::from(pt.points) / f32::from((*target_points).max(1))).clamp(0.0, 1.0)
        }
        _ => 0.0,
    }
}

/// Lexicographic discontinuous value target `z in [-1.0, +1.0]`.
pub fn evaluate_state_lexicographic(state: &SoloState) -> f32 {
    if let SoloPhase::GameOver { outcome } = state.phase {
        return match outcome {
            SoloOutcome::Victory => {
                let clock_margin = state.remaining_clock() as f32 / 20.0;
                0.75 + 0.25 * clock_margin.tanh()
            }
            SoloOutcome::Defeat(_) => {
                let prog = is_progress_value(state);
                -1.0 + 0.25 * prog
            }
        };
    }

    let prog = is_progress_value(state);
    let mut score = (prog - 0.35) * 1.1;

    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::TheOtherYou {
                tether_radius,
                synergy,
                zero_death_burn_cards,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            if *zero_death_burn_cards == 0 {
                score += (f32::from(oy.lives) - 1.5) * 0.08;
            } else {
                // Carbon High `[HIGH-A3]`: un-clamped burn & idle-1 penalties prevent Turn 1..14
                // clock-clamp saturation from making early DeadEnd/Void/Restless burns look free!
                score += ((state.remaining_clock() as f32 - 14.0) / 24.0).clamp(-0.14, 0.08);
                let burns = state.telemetry.stall_rotary_move_phases
                    * u32::from(*zero_death_burn_cards)
                    + state.telemetry.dead_ends
                    + state.telemetry.voids;
                score -= (burns as f32) * 0.045;
                if state.config.common.restless_labyrinth {
                    if state.primary_idle_turns >= 1 {
                        score -= 0.03 * f32::from(*zero_death_burn_cards);
                    }
                    if state.partner_idle_turns >= 1 {
                        score -= 0.03 * f32::from(*zero_death_burn_cards);
                    }
                }
            }
            let d = hex_distance(state.explorer.pos.coord, oy.partner.pos.coord);
            if let Some(tr) = tether_radius
                && d > i16::from(*tr)
            {
                score -= 0.14;
            }
            let playmat = state.config.common.board.playmat_spec();
            if *synergy == OtherYouSynergy::TwinSightline {
                let a_sees_b = is_on_sightline(
                    &state.board,
                    state.explorer.pos.coord,
                    explorer_sightline_edge(state.explorer),
                    oy.partner.pos.coord,
                    playmat,
                )
                .is_some();
                let b_sees_a = is_on_sightline(
                    &state.board,
                    oy.partner.pos.coord,
                    explorer_sightline_edge(oy.partner),
                    state.explorer.pos.coord,
                    playmat,
                )
                .is_some();
                if a_sees_b && b_sees_a {
                    score += 0.05;
                } else if a_sees_b || b_sees_a {
                    score += 0.025;
                }
            }
            if oy.pending_bank_a {
                score += 0.06;
            }
            if oy.pending_bank_b {
                score += 0.06;
            }
            if oy.spent_a || oy.spent_b {
                score -= 0.05;
                score += ((4 - d).max(0) as f32 / 3.0) * 0.03;
            }
            if oy.mentor_triggered_this_turn {
                score += 0.04;
            }
            if oy.eye_contact_triggered_this_turn {
                score += 0.04;
            }
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                hunter_motion,
                predator_mode,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            score += (f32::from(sh.torches) - 1.5) * 0.09;
            let exp_c = state.explorer.pos.coord;
            let sanc = state.is_sanctuary_active();
            if let Some(min_d) = sh
                .hunters
                .iter()
                .map(|h| hex_distance(h.pos.pos.coord, exp_c))
                .min()
                && min_d <= 1
                && !sanc
            {
                score -= 0.10;
            }
            // Audit Loop 3 H4: Wave-2 Gaze LOS, Stun, and Loud-noise awareness for CPU screening!
            let playmat = state.config.common.board.playmat_spec();
            for h in &sh.hunters {
                if h.stunned {
                    score += 0.05;
                } else if *predator_mode == ShadowPredatorMode::TheGaze
                    && !h.command_moved_this_turn
                    && !sanc
                    && is_on_sightline(&state.board, h.pos.pos.coord, h.gaze_edge, exp_c, playmat)
                        .is_some()
                {
                    score -= 0.14;
                }
            }
            if *hunter_motion == HunterMotion::LoudTriggeredOneHex
                && state.turn_loud
                && state.turn_score_gained == 0
                && !sanc
            {
                score -= 0.03;
            }
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                coup,
                rival_board_mode,
                auditor_spotlight,
                win_race_target,
                restless_burn_cards,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            let p_score = if win_race_target.is_some() {
                f32::from(uw.score_points)
            } else {
                uw.player_claimed.len() as f32
            };
            score += (p_score - uw.rival_claimed.len() as f32) * 0.05;
            // Carbon High `[HIGH-A3]`: apply un-clamped Restless `hazard_debt` & `idle-1` penalty
            // on On-Maze Rival too (fixes Turn 1..7 clock-clamp saturation & 4.6% Moat-Pause stall!).
            score -= f32::from(uw.hazard_debt) * 0.055;
            if win_race_target.is_some()
                && state.config.common.restless_labyrinth
                && state.primary_idle_turns >= 1
            {
                score -= 0.035 * f32::from(*restless_burn_cards);
            }
            if uw.rival_stunned || uw.rival_stunned_pending {
                score += 0.06;
            }
            if uw.denied_rival_this_turn {
                score += 0.02;
            }
            if matches!(coup, UsurperCoupRule::ConfirmedMargin { .. }) {
                score += f32::from(uw.lead_streak) * 0.03;
            }
            if let Some(wt) = win_race_target {
                let pts_needed = (i16::from(*wt) - uw.score_points).max(0) as f32;
                score +=
                    ((state.remaining_clock() as f32 - pts_needed * 1.6) / 20.0).clamp(-0.15, 0.08);
            }
            if *rival_board_mode != RivalBoardMode::OffBoardMarket
                && let Some(rp) = uw.rival_pawn
            {
                let open_mask = uw
                    .slots
                    .iter()
                    .flatten()
                    .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
                let exp_c = state.explorer.pos.coord;
                let playmat = state.config.common.board.playmat_spec();
                if *auditor_spotlight {
                    // Audit Loop 5 [HIGH-1]: reward Auditor's Sightline illuminating open Contracts
                    // near Explorer (gives CHARM/COMMAND clear pre-move signal!), while strictly
                    // penalizing ending turn inside the beam!
                    let (ray, _) =
                        sightline_ray(&state.board, rp.pos.coord, uw.rival_edge, playmat);
                    let mut spot_matches = 0u8;
                    let mut min_d = 6i16;
                    for &c in ray.as_slice() {
                        if let Some(p) = state.board.get(&c)
                            && (state.card(p.card_id).power_mask() & open_mask) != 0
                        {
                            spot_matches += 1;
                            min_d = min_d.min(hex_distance(exp_c, c));
                        }
                    }
                    if spot_matches > 0 && !state.turn_moved {
                        score += 0.03 + ((4 - min_d).max(0) as f32 / 4.0) * 0.035;
                    }
                    if state.turn_moved
                        && !state.is_sanctuary_active()
                        && !uw.rival_frozen_this_turn
                        && !uw.rival_embargoed_this_turn
                        && is_on_sightline(
                            &state.board,
                            rp.pos.coord,
                            uw.rival_edge,
                            exp_c,
                            playmat,
                        )
                        .is_some()
                    {
                        score -= 0.16;
                    }
                    // Wave-3.5 [HIGH-1]: also penalize handing fast On-Maze Auditor an unclaimed
                    // Contract right on its forward neighbor once Explorer has finished moving!
                    let rival_will_act = !uw.rival_command_moved_this_turn
                        && !uw.denied_rival_this_turn
                        && !uw.rival_frozen_this_turn
                        && !state.is_sanctuary_active();
                    if state.turn_moved && rival_will_act {
                        let (fwd, _) = resolve_outer_neighbor(rp.pos.coord, uw.rival_edge, playmat);
                        if fwd != exp_c
                            && let Some(fp) = state.board.get(&fwd)
                            && (state.card(fp.card_id).power_mask() & open_mask) != 0
                        {
                            score -= 0.05;
                        }
                    }
                } else {
                    // Audit Loop 5 [HIGH-1]: steer Rival AWAY from open-Contract tiles via CHARM & COMMAND!
                    let rival_will_act = !uw.rival_command_moved_this_turn
                        && !uw.denied_rival_this_turn
                        && !uw.rival_frozen_this_turn
                        && !state.is_sanctuary_active();
                    if rival_will_act {
                        let (fwd, _) = resolve_outer_neighbor(rp.pos.coord, uw.rival_edge, playmat);
                        if fwd != exp_c
                            && let Some(fp) = state.board.get(&fwd)
                            && (state.card(fp.card_id).power_mask() & open_mask) != 0
                        {
                            score -= 0.06;
                        }
                    }
                    if open_mask != 0 {
                        let min_cd = state
                            .board
                            .values()
                            .filter(|p| {
                                p.coord != rp.pos.coord
                                    && (state.card(p.card_id).power_mask() & open_mask) != 0
                            })
                            .map(|p| hex_distance(rp.pos.coord, p.coord))
                            .min()
                            .unwrap_or(4);
                        score += (min_cd.min(4) as f32) * 0.015;
                    }
                }
            }
        }
        (
            SoloArchetypeConfig::PatronTour {
                target_points,
                scoring,
                taste_bonus_pts,
                restless_burn_cards,
                diva_selfie,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) => {
            // Smooth clock-pace term + direct unmasked Restless burn & idle-1 penalties
            // (Carbon High Wave-3.5 [CRITICAL-2]: prevents Turn 1..10 clock-clamp saturation!).
            let pts_needed = (*target_points - pt.points).max(0) as f32;
            score +=
                ((state.remaining_clock() as f32 - pts_needed * 1.6) / 20.0).clamp(-0.18, 0.10);
            score -= (pt.restless_burns as f32) * 0.055;
            score -= (pt.diva_selfies as f32) * 0.045;
            if state.config.common.restless_labyrinth && state.primary_idle_turns >= 1 {
                score -= 0.035 * f32::from(*restless_burn_cards);
            }
            let comm_mask = pt
                .commissions
                .iter()
                .flatten()
                .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
            let tp_mask = pt
                .taste_persona
                .map_or(0u16, |tp| state.card(tp).power_mask());
            let mut taste_comm_mask = 0u16;
            let mut taste_slots = 0u8;
            if tp_mask != 0 {
                for &cid in pt.commissions.iter().flatten() {
                    let cm = state.card(cid).power_mask();
                    if (cm & tp_mask) != 0 {
                        taste_comm_mask |= cm;
                        taste_slots += 1;
                    }
                }
                if taste_slots > 0 {
                    score += 0.01 * f32::from(*taste_bonus_pts) * f32::from(taste_slots.min(3));
                }
            }
            let playmat = state.config.common.board.playmat_spec();
            if *diva_selfie
                && !pt.patron_locked_this_turn
                && !pt.patron_command_moved_this_turn
                && !state.is_sanctuary_active()
            {
                let (fwd, _) = resolve_outer_neighbor(pt.patron.pos.coord, pt.patron_edge, playmat);
                if fwd != state.explorer.pos.coord
                    && let Some(fp) = state.board.get(&fwd)
                {
                    let fm = state.card(fp.card_id).power_mask();
                    if taste_comm_mask != 0 && (fm & taste_comm_mask) != 0 {
                        score -= 0.045;
                    } else if (fm & comm_mask) != 0 {
                        score -= 0.02;
                    }
                }
            }
            let (ray, _) =
                sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge, playmat);
            let mut ray_matches = 0u8;
            let mut ray_taste_match = false;
            let mut min_d = 6i16;
            let mut dual_ready = false;
            let patron_mask = state
                .board
                .get(&pt.patron.pos.coord)
                .map_or(0u16, |p| state.card(p.card_id).power_mask());
            for (ri, &c) in ray.as_slice().iter().enumerate() {
                if let Some(p) = state.board.get(&c) {
                    let cm = state.card(p.card_id).power_mask();
                    if (cm & comm_mask) != 0 {
                        ray_matches += 1;
                        min_d = min_d.min(hex_distance(state.explorer.pos.coord, c));
                        if matches!(scoring, PatronScoring::DistanceScaled { cap } if *cap >= 3)
                            && ri >= 2
                        {
                            score += 0.02;
                        }
                        if taste_comm_mask != 0 && (cm & taste_comm_mask) != 0 {
                            ray_taste_match = true;
                        }
                        if *scoring == PatronScoring::DualLens
                            && pt.commissions.iter().flatten().any(|&cid| {
                                let m = state.card(cid).power_mask();
                                (cm & m) != 0
                                    && (patron_mask & m) != 0
                                    && ((cm | patron_mask) & m) == m
                            })
                        {
                            dual_ready = true;
                        }
                    }
                }
            }
            if ray_matches > 0 {
                score += 0.03 + ((4 - min_d).max(0) as f32 / 4.0) * 0.04;
            }
            if ray_taste_match {
                score += 0.025 * f32::from(*taste_bonus_pts);
            }
            if *scoring == PatronScoring::DualLens {
                if (patron_mask & comm_mask) != 0 {
                    score += 0.03;
                }
                if dual_ready {
                    score += 0.03;
                }
            }
        }
        _ => {}
    }

    score.clamp(-0.65, 0.65)
}
