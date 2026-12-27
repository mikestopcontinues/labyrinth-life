use crate::encoder::{
    causal_persona_target_mask, exact_entry_points_at, quick_overlay_action_score_with_ctx,
    quick_play_card_score_with_ctx, quick_step_branch_score, SoloActionEncodeCtx,
    MAX_CANDIDATE_ACTIONS,
};
use labyrinth_rules::graph::{card_outer_portal_mask, rotate_portal_mask, BoardOverlay2};
use labyrinth_rules::hex::{hex_distance, neighbor_coord};
use labyrinth_solo::board::{explorer_sightline_edge, is_on_sightline, sightline_ray};
use labyrinth_solo::cards::determinize_hidden_cards;
use labyrinth_solo::config::{
    HeistSubMode, HunterMotion, OtherYouSynergy, OverpayPenalty, PatronScoring, RivalBoardMode,
    ShadowPredatorMode, SoloArchetypeConfig, UsurperCoupRule,
};
use labyrinth_solo::engine::{apply_action, apply_action_mut, get_all_legal_actions, get_legal_actions};
use labyrinth_solo::types::{
    ArchetypeState, SoloAction, SoloOutcome, SoloPhase, SoloState, SplitMix64,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoloAgentTier {
    Random,
    Greedy,
    Ismcts32,
    Ismcts128,
    /// Matched-budget 128-sim perfect-information Oracle (zero 3× compute confound vs `Exp128`!).
    Oracle128,
    NeuralPolicy,
    AlphaZero,
    /// Matched-budget perfect-information `AlphaZero` Oracle (same `az_sims` as `AlphaZero`!).
    AlphaZeroOracle,
}

impl SoloAgentTier {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Random => "rnd",
            Self::Greedy => "grd",
            Self::Ismcts32 => "clb32",
            Self::Ismcts128 => "exp128",
            Self::Oracle128 => "orc128",
            Self::NeuralPolicy => "pol",
            Self::AlphaZero => "az",
            Self::AlphaZeroOracle => "az_orc",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SoloAgentConfig {
    pub tier: SoloAgentTier,
    pub c_puct: f32,
    /// Optional per-sim CRN base seed so paired counterfactual JSD sims draw identical hidden decks.
    pub crn_base_seed: Option<u64>,
}

impl SoloAgentConfig {
    pub const fn for_tier(tier: SoloAgentTier) -> Self {
        Self {
            tier,
            c_puct: 1.2,
            crn_base_seed: None,
        }
    }

    #[must_use]
    pub const fn with_crn_seed(mut self, seed: u64) -> Self {
        self.crn_base_seed = Some(seed);
        self
    }
}

/// Structured result from a CPU agent decision (`Random`, `Greedy`, `Ismcts32`, `Ismcts128`, `Oracle128`).
#[derive(Debug, Clone)]
pub struct SoloActionDecision {
    pub action: SoloAction,
    pub policy: Vec<(SoloAction, f32)>,
    pub q_gap: f32,
    pub q_consequence: f32,
    pub est_p_win: f32,
    pub is_forced: bool,
}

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
            let partial = f32::from(oy.hits_a.min(cap) + oy.hits_b.min(cap))
                / f32::from(cap.max(1));
            ((done + partial * 0.8) / denom.max(1.0)).clamp(0.0, 0.96)
        }
        (
            SoloArchetypeConfig::ShadowHunt { target_points, .. },
            ArchetypeState::ShadowHunt(sh),
        ) => (f32::from(sh.points) / f32::from((*target_points).max(1))).clamp(0.0, 1.0),
        (
            SoloArchetypeConfig::DevilsArithmetic {
                sub_mode,
                tribute_split,
                contradiction_target,
                ..
            },
            ArchetypeState::DevilsArithmetic(da),
        ) => match sub_mode {
            labyrinth_solo::config::ArithmeticSubMode::ExactTribute => {
                let total: u8 = tribute_split.iter().sum();
                let rem: u8 = da.tribute_counts.iter().sum();
                ((f32::from(total.saturating_sub(rem))) / f32::from(total.max(1))).clamp(0.0, 1.0)
            }
            labyrinth_solo::config::ArithmeticSubMode::ContradictionRotate => {
                let total = f32::from(*contradiction_target) * 3.0;
                let done: u8 = da.contradiction_scores.iter().sum();
                (f32::from(done) / total.max(1.0)).clamp(0.0, 1.0)
            }
        },
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode,
                bank_target,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => match sub_mode {
            HeistSubMode::HaulExtraction => {
                let banked = nh.bank.len() as f32;
                let haul = nh.haul.len() as f32 * 0.55;
                ((banked + haul) / f32::from((*bank_target).max(1))).clamp(0.0, 0.96)
            }
            HeistSubMode::AbyssalWager => {
                let banked = f32::from(nh.bank_points);
                let delve = f32::from(nh.delve) * 0.55;
                ((banked + delve) / f32::from((*bank_target).max(1))).clamp(0.0, 0.96)
            }
            HeistSubMode::WatchmanSpotlight => {
                let banked = f32::from(nh.bank_points);
                let pending = f32::from(labyrinth_solo::modes::heist_watchman::satchel_cashout_points(
                    nh.haul.len(),
                )) * 0.60;
                ((banked + pending) / f32::from((*bank_target).max(1))).clamp(0.0, 0.96)
            }
        },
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
        (
            SoloArchetypeConfig::PatronTour { target_points, .. },
            ArchetypeState::PatronTour(pt),
        ) => (f32::from(pt.points) / f32::from((*target_points).max(1))).clamp(0.0, 1.0),
        (
            SoloArchetypeConfig::TheFerryman { delivery_quota, .. },
            ArchetypeState::Ferryman(f),
        ) => {
            let base = f.delivered_fares.len() as f32;
            let bonus = f32::from(f.carrying) * 0.25 + (f.validation_mask.count_ones() as f32) * 0.2;
            ((base + bonus) / f32::from((*delivery_quota).max(1))).clamp(0.0, 0.96)
        }
        (SoloArchetypeConfig::OuroborosHex { .. }, ArchetypeState::Ouroboros(ob)) => {
            if ob.circuit_complete {
                1.0
            } else {
                let playmat = state.config.common.board.playmat_spec();
                let bfs_dist = |src: labyrinth_rules::types::HexCoord,
                                dst: labyrinth_rules::types::HexCoord,
                                forbid: labyrinth_rules::types::HexCoord|
                 -> Option<u8> {
                    let sp = state.board.get(&src)?;
                    let mut visited = [labyrinth_rules::types::HexCoord::ORIGIN; 48];
                    let mut vlen = 1usize;
                    visited[0] = src;
                    let mut queue = [(labyrinth_rules::types::HexCoord::ORIGIN, 0u8, 0u8); 48];
                    let mut init_mask = 0u8;
                    for e in labyrinth_rules::hex::ALL_EDGES {
                        init_mask |= labyrinth_solo::card_exit_mask(sp, &state.cards, e);
                    }
                    queue[0] = (src, init_mask, 0u8);
                    let mut head = 0usize;
                    let mut tail = 1usize;
                    while head < tail {
                        let (curr, exit_mask, d) = queue[head];
                        head += 1;
                        if d >= 10 {
                            continue;
                        }
                        for we in labyrinth_rules::hex::ALL_EDGES {
                            if (exit_mask & (1u8 << we)) == 0 {
                                continue;
                            }
                            let (nc, ee) =
                                labyrinth_rules::graph::resolve_outer_neighbor(curr, we, playmat);
                            if nc == forbid {
                                continue;
                            }
                            let Some(np) = state.board.get(&nc) else {
                                continue;
                            };
                            if nc == dst {
                                return Some(d + 1);
                            }
                            let nm = labyrinth_solo::card_exit_mask(np, &state.cards, ee);
                            if nm != 0
                                && !visited[..vlen].contains(&nc)
                                && vlen < visited.len()
                                && tail < queue.len()
                            {
                                visited[vlen] = nc;
                                vlen += 1;
                                queue[tail] = (nc, nm, d + 1);
                                tail += 1;
                            }
                        }
                    }
                    None
                };
                let pairs = [(0usize, 1usize, 2usize), (1, 2, 0), (2, 0, 1)];
                let mut arc_score = 0.0f32;
                for (a, b, c) in pairs {
                    if let Some(d) = bfs_dist(ob.gate_coords[a], ob.gate_coords[b], ob.gate_coords[c]) {
                        arc_score += (1.0 - (f32::from(d.saturating_sub(2)) / 10.0)).clamp(0.25, 1.0);
                    }
                }
                let min_gate_d = ob
                    .gate_coords
                    .iter()
                    .map(|&g| hex_distance(state.explorer.pos.coord, g))
                    .min()
                    .unwrap_or(3);
                let exp_term = (1.0 - f32::from(min_gate_d) / 5.0).clamp(0.0, 1.0) * 0.14;
                ((arc_score / 3.0) * 0.58 + exp_term).clamp(0.0, 0.72)
            }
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
            if *synergy == OtherYouSynergy::TwinSightline {
                let a_sees_b = is_on_sightline(
                    &state.board,
                    state.explorer.pos.coord,
                    explorer_sightline_edge(state.explorer),
                    oy.partner.pos.coord,
                )
                .is_some();
                let b_sees_a = is_on_sightline(
                    &state.board,
                    oy.partner.pos.coord,
                    explorer_sightline_edge(oy.partner),
                    state.explorer.pos.coord,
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
            for h in &sh.hunters {
                if h.stunned {
                    score += 0.05;
                } else if *predator_mode == ShadowPredatorMode::TheGaze
                    && !h.command_moved_this_turn
                    && !sanc
                    && is_on_sightline(&state.board, h.pos.pos.coord, h.gaze_edge, exp_c).is_some()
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
            SoloArchetypeConfig::DevilsArithmetic {
                overpay_penalty, ..
            },
            ArchetypeState::DevilsArithmetic(da),
        ) => {
            score += (f32::from(da.lives) - 1.5) * 0.08;
            if *overpay_penalty != OverpayPenalty::SoftReopen {
                score -= da.overpay_events as f32 * 0.08;
            }
        }
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode,
                bank_target,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => {
            if *sub_mode == HeistSubMode::WatchmanSpotlight {
                let pts_needed = bank_target.saturating_sub(nh.bank_points) as f32;
                score += ((state.remaining_clock() as f32 - pts_needed * 1.5) / 20.0)
                    .clamp(-0.16, 0.08);
                score -= nh.busts as f32 * 0.10;
                score -= nh.watchman_confiscations as f32 * 0.12;
                let exp_c = state.explorer.pos.coord;
                if nh.haul.len() >= 2
                    || (!nh.haul.is_empty() && state.remaining_clock() <= 4)
                {
                    let d_orig = hex_distance(exp_c, labyrinth_rules::types::HexCoord::ORIGIN);
                    score += ((4 - d_orig).max(0) as f32 / 4.0) * 0.06;
                }
                if !nh.haul.is_empty()
                    && state.turn_moved
                    && !state.is_sanctuary_active()
                    && let Some(w) = nh.watchman
                    && is_on_sightline(&state.board, w.pos.coord, nh.watchman_edge, exp_c).is_some()
                {
                    score -= 0.18;
                }
            } else {
                score += (f32::from(nh.lives) - 1.0) * 0.10;
                score += f32::from(nh.cased_this_turn) * 0.05;
                score -= nh.busts as f32 * 0.10;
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
                score += ((state.remaining_clock() as f32 - pts_needed * 1.6) / 20.0)
                    .clamp(-0.15, 0.08);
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
                if *auditor_spotlight {
                    // Audit Loop 5 [HIGH-1]: reward Auditor's Sightline illuminating open Contracts
                    // near Explorer (gives CHARM/COMMAND clear pre-move signal!), while strictly
                    // penalizing ending turn inside the beam!
                    let (ray, _) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge);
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
                        && is_on_sightline(&state.board, rp.pos.coord, uw.rival_edge, exp_c)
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
                        let fwd = neighbor_coord(rp.pos.coord, uw.rival_edge);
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
                        let fwd = neighbor_coord(rp.pos.coord, uw.rival_edge);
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
            score += ((state.remaining_clock() as f32 - pts_needed * 1.6) / 20.0)
                .clamp(-0.18, 0.10);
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
            if *scoring == PatronScoring::ReverseLantern {
                let lantern_e = explorer_sightline_edge(state.explorer);
                let sleep_c = pt.patron.pos.coord;
                let fwd = neighbor_coord(sleep_c, pt.patron_edge);
                let target_c = if state.board.contains_key(&fwd) && fwd != state.explorer.pos.coord {
                    fwd
                } else {
                    sleep_c
                };
                if let Some(d) = is_on_sightline(&state.board, state.explorer.pos.coord, lantern_e, target_c) {
                    score += if d >= 2 { 0.06 } else { 0.035 };
                    if state
                        .board
                        .get(&target_c)
                        .is_some_and(|p| (state.card(p.card_id).power_mask() & comm_mask) != 0)
                    {
                        score += 0.07;
                    }
                }
            } else {
                let tp_mask = pt.taste_persona.map_or(0u16, |tp| state.card(tp).power_mask());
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
                if *diva_selfie
                    && !pt.patron_locked_this_turn
                    && !pt.patron_command_moved_this_turn
                    && !state.is_sanctuary_active()
                {
                    let fwd = neighbor_coord(pt.patron.pos.coord, pt.patron_edge);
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
                let (ray, _) = sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge);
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
                            if matches!(scoring, PatronScoring::DistanceScaled { .. }) && ri >= 2 {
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
        }
        (SoloArchetypeConfig::TheFerryman { .. }, ArchetypeState::Ferryman(f)) => {
            score += (f32::from(f.travel_allowance) - 3.0) * 0.05;
            let target = if f.carrying && f.validation_mask == 0b11 {
                f.dest_coord
            } else if !f.carrying {
                f.passenger_coord
            } else {
                state.explorer.pos.coord
            };
            score -= hex_distance(state.explorer.pos.coord, target) as f32 * 0.02;
        }
        (SoloArchetypeConfig::OuroborosHex { .. }, ArchetypeState::Ouroboros(ob)) => {
            score += (f32::from(ob.lives) - 1.0) * 0.08;
        }
        _ => {}
    }

    score.clamp(-0.65, 0.65)
}

/// Immediate 1-action observable score used by `GreedyAgent` (for non-`PlayCard` phases) and fast rollouts.
fn greedy_action_score(state: &SoloState, action: SoloAction) -> f32 {
    // `[HIGH-5]` Zero-clone fork-aware branch evaluator (eliminates 100%-tied `s0 == s1` on Forks!).
    if let SoloAction::StepMove { branch } = action
        && matches!(state.phase, SoloPhase::Move { .. })
    {
        return quick_step_branch_score(state, branch);
    }
    let Ok(next) = apply_action(state, action) else {
        return -2.0;
    };
    let mut s = evaluate_state_lexicographic(&next);
    if let SoloAction::ChooseLead { primary } = action
        && let (
            SoloArchetypeConfig::TheOtherYou {
                goal_entries_to_bank,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) = (&state.config.archetype, &state.mode)
    {
        // Audit Loop 3 H4: break `ChooseLead` ties toward the lagging Twin (never hard-starve Twin B!).
        let pa = oy.banked_a.len() * (*goal_entries_to_bank as usize) + usize::from(oy.hits_a);
        let pb = oy.banked_b.len() * (*goal_entries_to_bank as usize) + usize::from(oy.hits_b);
        let lag_a = oy.goal_a.is_some() && (pa < pb || oy.goal_b.is_none());
        let lag_b = oy.goal_b.is_some() && (pb < pa || oy.goal_a.is_none());
        if (primary && lag_a) || (!primary && lag_b) {
            s += 0.025;
        } else if pa == pb && ((state.turn % 2 == 1) == primary) {
            s += 0.01;
        }
    }
    if let SoloAction::PlayCard { card_id, coord, .. } = action {
        let gm = if let ArchetypeState::DevilsArithmetic(da) = &state.mode {
            (0..3)
                .filter(|&i| da.tribute_counts[i] > 0)
                .fold(0u16, |acc, i| acc | state.card(da.contracts[i]).power_mask())
        } else {
            labyrinth_solo::modes::active_goal_power_mask(state)
        };
        if (state.card(card_id).power_mask() & gm) != 0 {
            s += 0.03;
        }
        // Wave-5 S5 / O5 bank-time Persona priority in `greedy_action_score`!
        if matches!(
            state.config.archetype,
            SoloArchetypeConfig::ShadowHunt {
                stalker_stun_on_match: true,
                ..
            } | SoloArchetypeConfig::TheOtherYou {
                muse_on_bank: true,
                ..
            }
        ) {
            let cpm = causal_persona_target_mask(state);
            if cpm != 0 && (state.card(card_id).power_mask() & cpm) != 0 {
                s += 0.05;
            }
        }
        if let (
            SoloArchetypeConfig::PatronTour {
                taste_bonus_pts, ..
            },
            ArchetypeState::PatronTour(pt),
        ) = (&state.config.archetype, &state.mode)
            && let Some(tp) = pt.taste_persona
        {
            let tp_mask = state.card(tp).power_mask();
            let taste_comm_mask = pt
                .commissions
                .iter()
                .flatten()
                .map(|&cid| state.card(cid).power_mask())
                .filter(|&m| (m & tp_mask) != 0)
                .fold(0u16, |acc, m| acc | m);
            if (state.card(card_id).power_mask() & taste_comm_mask) != 0 {
                s += 0.02 * f32::from(*taste_bonus_pts);
            }
        }
        if hex_distance(coord, state.explorer.pos.coord) == 1 {
            s += 0.02;
        }
    }
    if let SoloAction::PowerPhilosophy { hand_card_id, .. } = action {
        match (&state.config.archetype, &state.mode) {
            (
                SoloArchetypeConfig::ShadowHunt {
                    stalker_stun_on_match: true,
                    ..
                },
                ArchetypeState::ShadowHunt(sh),
            ) => {
                if let Some(sp) = sh.stalker_persona
                    && (state.card(hand_card_id).power_mask() & state.card(sp).power_mask()) != 0
                {
                    s += 0.05;
                }
            }
            (
                SoloArchetypeConfig::TheOtherYou {
                    muse_on_bank: true, ..
                },
                ArchetypeState::OtherYou(oy),
            ) => {
                if let Some(mp) = oy.mentor_persona
                    && (state.card(hand_card_id).power_mask() & state.card(mp).power_mask()) != 0
                {
                    s += 0.05;
                }
            }
            _ => {}
        }
    }
    if let SoloAction::PowerCharmHunterDir { edge, .. } = action {
        match (&state.config.archetype, &state.mode) {
            (
                SoloArchetypeConfig::PatronTour {
                    scoring,
                    taste_bonus_pts,
                    ..
                },
                ArchetypeState::PatronTour(pt),
            ) => {
                let comm_mask = pt
                    .commissions
                    .iter()
                    .flatten()
                    .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
                if *scoring == PatronScoring::ReverseLantern {
                    let exp_c = state.explorer.pos.coord;
                    let fwd = neighbor_coord(pt.patron.pos.coord, edge);
                    if state.board.contains_key(&fwd) && fwd != exp_c {
                        let lantern_e = explorer_sightline_edge(state.explorer);
                        if let Some(d) = is_on_sightline(&state.board, exp_c, lantern_e, fwd) {
                            s += if d >= 2 { 0.06 } else { 0.035 };
                            if state
                                .board
                                .get(&fwd)
                                .is_some_and(|p| (state.card(p.card_id).power_mask() & comm_mask) != 0)
                            {
                                s += if d >= 2 { 0.14 } else { 0.09 };
                            }
                        } else if state
                            .board
                            .get(&fwd)
                            .is_some_and(|p| (state.card(p.card_id).power_mask() & comm_mask) != 0)
                        {
                            s += 0.03;
                        }
                    } else {
                        s -= 0.03;
                    }
                } else {
                    // Carbon High `[solo-v7b]` Point #2: Panorama-scaled (`dist.min(cap)` + Taste)
                    // & proximity-aware `PowerCharmHunterDir` scoring in `greedy_action_score`!
                    let pc = pt.patron.pos.coord;
                    let exp_c = state.explorer.pos.coord;
                    let patron_mask = state
                        .board
                        .get(&pc)
                        .map_or(0u16, |p| state.card(p.card_id).power_mask());
                    let taste_mask = pt.taste_persona.map_or(0u16, |tp| state.card(tp).power_mask());
                    let (ray, _) = sightline_ray(&state.board, pc, edge);
                    let mut best_near = 0u8;
                    let mut best_any = 0u8;
                    for (ri, &c) in ray.as_slice().iter().enumerate() {
                        let dist = (ri + 1) as u8;
                        let Some(p) = state.board.get(&c) else {
                            continue;
                        };
                        let cm = state.card(p.card_id).power_mask();
                        if (cm & comm_mask) == 0 {
                            continue;
                        }
                        let mut c_best = 0u8;
                        for &cid in pt.commissions.iter().flatten() {
                            let c_m = state.card(cid).power_mask();
                            if (cm & c_m) == 0 {
                                continue;
                            }
                            let is_dual = *scoring == PatronScoring::DualLens
                                && (patron_mask & c_m) != 0
                                && ((cm | patron_mask) & c_m) == c_m;
                            let base = match scoring {
                                PatronScoring::StrictSightline
                                | PatronScoring::ReverseLantern => {
                                    if dist >= 2 { 2u8 } else { 1u8 }
                                }
                                PatronScoring::DualLens => {
                                    if is_dual {
                                        3u8
                                    } else if dist >= 2 {
                                        2u8
                                    } else {
                                        1u8
                                    }
                                }
                                PatronScoring::DistanceScaled { cap } => dist.min(*cap).max(1),
                            };
                            let is_taste = taste_mask != 0 && (c_m & taste_mask) != 0;
                            c_best = c_best.max(base + if is_taste { *taste_bonus_pts } else { 0 });
                        }
                        best_any = best_any.max(c_best);
                        if hex_distance(exp_c, c) <= 2 {
                            best_near = best_near.max(c_best);
                        }
                    }
                    s += f32::from(best_near) * 0.045 + f32::from(best_any) * 0.015;
                }
            }
            (
                SoloArchetypeConfig::UsurpersWake {
                    auditor_spotlight,
                    rival_race_target,
                    ..
                },
                ArchetypeState::UsurpersWake(uw),
            ) if uw.rival_pawn.is_some() => {
                // Audit Loop 5 [HIGH-1] + Wave-3.5 [HIGH-1]: break CHARM edge ties intelligently
                // for both Spotlight Heist offense AND fast-Rival steal defense!
                let rp = uw.rival_pawn.unwrap_or(state.explorer);
                let open_mask = uw
                    .slots
                    .iter()
                    .flatten()
                    .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
                let exp_c = state.explorer.pos.coord;
                let fwd = neighbor_coord(rp.pos.coord, edge);
                if *auditor_spotlight {
                    let (ray, _) = sightline_ray(&state.board, rp.pos.coord, edge);
                    let hits = ray
                        .as_slice()
                        .iter()
                        .filter(|&&c| {
                            state
                                .board
                                .get(&c)
                                .is_some_and(|p| (state.card(p.card_id).power_mask() & open_mask) != 0)
                        })
                        .count();
                    if !state.turn_moved {
                        s += (hits.min(3) as f32) * 0.03;
                    }
                    if state.turn_moved
                        && !state.is_sanctuary_active()
                        && is_on_sightline(&state.board, rp.pos.coord, edge, exp_c).is_some()
                    {
                        s -= 0.14;
                    }
                    let rt = rival_race_target.map_or(8usize, usize::from);
                    let urgent_def = state.turn_moved || uw.rival_claimed.len() + 2 >= rt;
                    if urgent_def {
                        if !state.board.contains_key(&fwd)
                            || (fwd == exp_c && state.is_sanctuary_active())
                        {
                            s += 0.045;
                        } else if let Some(fp) = state.board.get(&fwd)
                            && (state.card(fp.card_id).power_mask() & open_mask) != 0
                        {
                            s -= 0.055;
                        }
                    }
                } else if !state.board.contains_key(&fwd) || fwd == exp_c {
                    s += 0.04; // Aim Rival into empty void / blocked hex to stall it!
                } else if let Some(fp) = state.board.get(&fwd)
                    && (state.card(fp.card_id).power_mask() & open_mask) != 0
                {
                    s -= 0.06; // Never aim Rival straight onto an open Contract!
                }
            }
            (
                SoloArchetypeConfig::NoHonorAmongThieves {
                    sub_mode: HeistSubMode::WatchmanSpotlight,
                    ..
                },
                ArchetypeState::NoHonor(nh),
            ) if nh.watchman.is_some() => {
                let w = nh.watchman.unwrap_or(state.explorer);
                let exp_c = state.explorer.pos.coord;
                if !nh.haul.is_empty()
                    && is_on_sightline(&state.board, w.pos.coord, edge, exp_c).is_some()
                {
                    s -= 0.16;
                } else {
                    let fwd = neighbor_coord(w.pos.coord, edge);
                    if !state.board.contains_key(&fwd) || fwd == exp_c {
                        s += 0.04;
                    }
                }
            }
            (
                SoloArchetypeConfig::ShadowHunt { gaze_dare, .. },
                ArchetypeState::ShadowHunt(sh),
            ) => {
                if let Some(h) = sh.hunters.first() {
                    let hc = h.pos.pos.coord;
                    let exp_c = state.explorer.pos.coord;
                    let hits_exp = is_on_sightline(&state.board, hc, edge, exp_c).is_some();
                    if state.turn_moved && hits_exp && !state.is_sanctuary_active() {
                        s -= 0.16;
                    } else if *gaze_dare && !state.turn_moved {
                        let gm = labyrinth_solo::modes::active_goal_power_mask(state);
                        let (ray, _) = sightline_ray(&state.board, hc, edge);
                        let near_goals = ray
                            .as_slice()
                            .iter()
                            .filter(|&&c| {
                                hex_distance(exp_c, c) <= 3
                                    && state
                                        .board
                                        .get(&c)
                                        .is_some_and(|p| (state.card(p.card_id).power_mask() & gm) != 0)
                            })
                            .count();
                        s += (near_goals.min(2) as f32) * 0.03;
                    } else {
                        let fwd = neighbor_coord(hc, edge);
                        let cur_d = hex_distance(hc, exp_c);
                        if !state.board.contains_key(&fwd) || hex_distance(fwd, exp_c) > cur_d {
                            s += 0.025;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if let SoloAction::ChoosePower { power } = action
        && !matches!(
            power,
            labyrinth_rules::types::Power::Curiosity
                | labyrinth_rules::types::Power::Charm
                | labyrinth_rules::types::Power::Command
        )
    {
        s += 0.01;
    } else if let SoloAction::ChoosePower {
        power: labyrinth_rules::types::Power::Charm | labyrinth_rules::types::Power::Command,
    } = action
    {
        // Only reward picking `Charm`/`Command` when its best concrete target beats `DeclinePower`!
        let decline_v = evaluate_state_lexicographic(state);
        let targets = get_legal_actions(&next, 12);
        let best_t = targets
            .iter()
            .map(|&t| greedy_action_score(&next, t))
            .fold(f32::NEG_INFINITY, f32::max);
        if best_t > decline_v + 0.005 {
            s = best_t;
        } else {
            s = decline_v - 0.02;
        }
    }
    s
}

struct IsmctsEdge {
    action: SoloAction,
    prior: f32,
    visits: u32,
    avail_visits: u32,
    value_sum: f32,
    pwin_sum: f32,
    child: Option<usize>,
}

struct IsmctsNode {
    edges: Vec<IsmctsEdge>,
}

impl IsmctsNode {
    fn new() -> Self {
        Self { edges: Vec::new() }
    }
}

/// Selects an action using coord-diversified Top-12 progressively widened `Ismcts`
/// and returns a sharpened multi-visit Q-policy (`T = 0.035`, linear `visits` weighting).
pub fn choose_action_with_q_policy(
    state: &SoloState,
    cfg: SoloAgentConfig,
    rng: &mut SplitMix64,
) -> SoloActionDecision {
    let (sims, rollout_cap, oracle) = match cfg.tier {
        SoloAgentTier::Ismcts128 => (128usize, 22usize, false),
        SoloAgentTier::Oracle128 | SoloAgentTier::AlphaZeroOracle => (128usize, 22usize, true),
        SoloAgentTier::Ismcts32
        | SoloAgentTier::Random
        | SoloAgentTier::Greedy
        | SoloAgentTier::NeuralPolicy
        | SoloAgentTier::AlphaZero => (32usize, 14usize, false),
    };
    run_so_ismcts_inner(
        state,
        sims,
        rollout_cap,
        cfg.c_puct,
        oracle,
        true,
        false,
        cfg.crn_base_seed,
        rng,
    )
}

/// Warm-start teacher: runs heuristic-priored `Ismcts` (`PUCT` + forced-chain skip) on Top-12
/// coord-diversified candidates and emits a smooth **Full-`K` Empirical-Bayes Shrinkage** target
/// across all legal actions (`0..K`), eliminating the 52-action zero-support cliff and rollout noise!
pub fn choose_action_with_q_policy_sims(
    state: &SoloState,
    sims: usize,
    rollout_cap: usize,
    c_puct: f32,
    rng: &mut SplitMix64,
) -> SoloActionDecision {
    run_so_ismcts_inner(state, sims, rollout_cap, c_puct, false, true, true, None, rng)
}

/// Computes fast observable quick-scores for every legal action in one hoisted context pass.
fn score_all_root_actions(state: &SoloState, legal: &[SoloAction]) -> Vec<f32> {
    let ctx = SoloActionEncodeCtx::for_actions(state, legal);
    legal
        .iter()
        .map(|&a| {
            if let SoloAction::PlayCard {
                card_id,
                coord,
                rotation,
            } = a
            {
                quick_play_card_score_with_ctx(state, &ctx, card_id, coord, rotation)
            } else if let Some(ov_sc) = quick_overlay_action_score_with_ctx(state, &ctx, a) {
                ov_sc
            } else {
                greedy_action_score(state, a)
            }
        })
        .collect()
}

/// Coord-diversified Top-12 progressive widening candidate pre-filter:
/// guarantees at most 1 slot per hand card (only if within `max_s - 0.30`), then fills Top-12 by
/// score with `<= 2` rotations per `(card_id, coord)` and zero random garbage slots!
fn select_widened_root_candidates(
    state: &SoloState,
    legal: &[SoloAction],
    quick_scores: &[f32],
) -> Vec<(SoloAction, f32)> {
    const TARGET_K: usize = 12;
    if legal.len() <= TARGET_K {
        return legal
            .iter()
            .copied()
            .zip(quick_scores.iter().copied())
            .collect();
    }
    let is_play = matches!(state.phase, SoloPhase::PlayCard { .. });
    let mut scored: Vec<(usize, SoloAction, f32)> = legal
        .iter()
        .enumerate()
        .map(|(idx, &a)| (idx, a, quick_scores[idx]))
        .collect();
    scored.sort_by(|a, b| b.2.total_cmp(&a.2));
    let max_s = scored[0].2;

    let mut chosen_mask = vec![false; legal.len()];
    let mut out = Vec::with_capacity(TARGET_K);

    if is_play {
        // Pass 1: guarantee at most 1 top placement per competitive hand card (`>= max_s - 0.30`)!
        let mut used_pairs: Vec<(u16, labyrinth_rules::types::HexCoord)> =
            Vec::with_capacity(TARGET_K);
        for &hc in &state.hand {
            for &(idx, act, sc) in &scored {
                if chosen_mask[idx] || sc < max_s - 0.30 {
                    continue;
                }
                if let SoloAction::PlayCard { card_id, coord, .. } = act
                    && card_id == hc
                    && !used_pairs.contains(&(card_id, coord))
                {
                    chosen_mask[idx] = true;
                    used_pairs.push((card_id, coord));
                    out.push((act, sc));
                    break;
                }
            }
            if out.len() >= TARGET_K {
                break;
            }
        }
        // Pass 2: fill remaining slots up to `TARGET_K` by highest score with `<= 2` rots per `(card, coord)`.
        for &(idx, act, sc) in &scored {
            if out.len() >= TARGET_K {
                break;
            }
            if chosen_mask[idx] {
                continue;
            }
            if let SoloAction::PlayCard { card_id, coord, .. } = act {
                let pair_cnt = used_pairs
                    .iter()
                    .filter(|&&(c, p)| c == card_id && p == coord)
                    .count();
                if pair_cnt >= 2 {
                    continue;
                }
                used_pairs.push((card_id, coord));
            }
            chosen_mask[idx] = true;
            out.push((act, sc));
        }
    }

    for &(idx, act, sc) in &scored {
        if out.len() >= TARGET_K {
            break;
        }
        if !chosen_mask[idx] {
            chosen_mask[idx] = true;
            out.push((act, sc));
        }
    }
    out
}

/// Selects an action and returns a structured `SoloActionDecision`.
pub fn choose_action_with_policy(
    state: &SoloState,
    cfg: SoloAgentConfig,
    rng: &mut SplitMix64,
) -> SoloActionDecision {
    match cfg.tier {
        SoloAgentTier::Random => {
            let legal = get_all_legal_actions(state);
            let is_forced = legal.len() <= 1;
            let idx = rng.gen_range_usize(legal.len());
            let act = legal[idx];
            let p = 1.0 / legal.len().max(1) as f32;
            let policy = legal.into_iter().map(|a| (a, p)).collect();
            SoloActionDecision {
                action: act,
                policy,
                q_gap: 0.0,
                q_consequence: 0.0,
                est_p_win: 0.5,
                is_forced,
            }
        }
        SoloAgentTier::Greedy => {
            let legal = get_legal_actions(state, MAX_CANDIDATE_ACTIONS);
            if legal.len() <= 1 {
                let a = legal.first().copied().unwrap_or(SoloAction::DeclinePower);
                let q = greedy_action_score(state, a);
                return SoloActionDecision {
                    action: a,
                    policy: vec![(a, 1.0)],
                    q_gap: 0.0,
                    q_consequence: 0.0,
                    est_p_win: f32::midpoint(q, 1.0).clamp(0.06, 0.94),
                    is_forced: true,
                };
            }
            // Real 1-turn macro lookahead on `PlayCard` via hoisted `quick_play_card_score_with_ctx`!
            let is_play = matches!(state.phase, SoloPhase::PlayCard { .. });
            let play_ctx = is_play.then(|| SoloActionEncodeCtx::new(state));
            let mut scored: Vec<(SoloAction, f32)> = legal
                .into_iter()
                .map(|a| {
                    let s = if let (
                        Some(ctx),
                        SoloAction::PlayCard {
                            card_id,
                            coord,
                            rotation,
                        },
                    ) = (&play_ctx, a)
                    {
                        quick_play_card_score_with_ctx(state, ctx, card_id, coord, rotation)
                    } else {
                        greedy_action_score(state, a)
                    };
                    (a, s)
                })
                .collect();
            scored.sort_by(|a, b| b.1.total_cmp(&a.1));
            let best_a = scored[0].0;
            let q_best = scored[0].1;
            let q_2nd = scored[1].1;
            let q_med = scored[scored.len() / 2].1;
            let q_gap = (q_best - q_2nd).max(0.0);
            let q_consequence = (q_best - q_med).max(0.0);
            let max_s = q_best;
            let mut exps: Vec<(SoloAction, f32)> = scored
                .iter()
                .map(|&(a, s)| (a, ((s - max_s) / 0.12).exp()))
                .collect();
            let sum_e: f32 = exps.iter().map(|x| x.1).sum::<f32>().max(1e-12);
            for (_, p) in &mut exps {
                *p /= sum_e;
            }
            let z = evaluate_state_lexicographic(state);
            SoloActionDecision {
                action: best_a,
                policy: exps,
                q_gap,
                q_consequence,
                est_p_win: ((z + 0.75) / 1.50).clamp(0.06, 0.94),
                is_forced: false,
            }
        }
        SoloAgentTier::Ismcts32
        | SoloAgentTier::Ismcts128
        | SoloAgentTier::Oracle128
        | SoloAgentTier::NeuralPolicy
        | SoloAgentTier::AlphaZero
        | SoloAgentTier::AlphaZeroOracle => {
            let (sims, rollout_cap, oracle) = match cfg.tier {
                SoloAgentTier::Ismcts128 => (128usize, 22usize, false),
                SoloAgentTier::Oracle128 | SoloAgentTier::AlphaZeroOracle => (128usize, 22usize, true),
                SoloAgentTier::Ismcts32
                | SoloAgentTier::Random
                | SoloAgentTier::Greedy
                | SoloAgentTier::NeuralPolicy
                | SoloAgentTier::AlphaZero => (32usize, 14usize, false),
            };
            run_so_ismcts_inner(
                state,
                sims,
                rollout_cap,
                cfg.c_puct,
                oracle,
                false,
                false,
                cfg.crn_base_seed,
                rng,
            )
        }
    }
}

/// True Single-Observer ISMCTS (Cowling et al. 2012) with per-sim deterministic CRN sub-seeds,
/// real rollout win-rate tracking (`pwin_sum`), zero-clone `apply_action_mut` rollouts, and
/// borrowed `&root_legal`!
#[allow(clippy::too_many_arguments)]
fn run_so_ismcts_inner(
    root_state: &SoloState,
    sims: usize,
    rollout_cap: usize,
    c_puct: f32,
    oracle_perfect_info: bool,
    q_sharpened_dist: bool,
    full_k_shrinkage: bool,
    crn_base_seed: Option<u64>,
    rng: &mut SplitMix64,
) -> SoloActionDecision {
    let all_root_legal = get_legal_actions(root_state, MAX_CANDIDATE_ACTIONS);
    if all_root_legal.len() <= 1 {
        let a = all_root_legal
            .first()
            .copied()
            .unwrap_or(SoloAction::DeclinePower);
        let q = evaluate_state_lexicographic(root_state);
        return SoloActionDecision {
            action: a,
            policy: vec![(a, 1.0)],
            q_gap: 0.0,
            q_consequence: 0.0,
            est_p_win: ((q + 0.75) / 1.50).clamp(0.06, 0.94),
            is_forced: true,
        };
    }
    let quick_scores = if full_k_shrinkage || (q_sharpened_dist && all_root_legal.len() > 12) {
        score_all_root_actions(root_state, &all_root_legal)
    } else {
        Vec::new()
    };
    let (root_legal, root_priors): (Vec<SoloAction>, Vec<f32>) =
        if q_sharpened_dist && (all_root_legal.len() > 12 || full_k_shrinkage) {
            let picked = select_widened_root_candidates(root_state, &all_root_legal, &quick_scores);
            // Carbon High `[MEDIUM-B5]`: softened prior temperature (`0.18`) + `15%` uniform floor
            // ensures all 12 widened candidates receive meaningful exploration sims!
            let max_sc = picked
                .iter()
                .map(|x| x.1)
                .fold(f32::NEG_INFINITY, f32::max);
            let mut exps: Vec<f32> = picked
                .iter()
                .map(|&(_, sc)| ((sc - max_sc) / 0.18).exp())
                .collect();
            let sum_e: f32 = exps.iter().sum::<f32>().max(1e-12);
            let u_floor = 0.15 / (exps.len().max(1) as f32);
            for p in &mut exps {
                *p = 0.85 * (*p / sum_e) + u_floor;
            }
            (picked.into_iter().map(|(a, _)| a).collect(), exps)
        } else {
            let n = all_root_legal.len();
            (all_root_legal.clone(), vec![1.0 / n as f32; n])
        };

    let mut arena: Vec<IsmctsNode> = Vec::with_capacity(sims + 1);
    arena.push(IsmctsNode::new());
    for (&a, &prior) in root_legal.iter().zip(&root_priors) {
        arena[0].edges.push(IsmctsEdge {
            action: a,
            prior,
            visits: 0,
            avail_visits: 0,
            value_sum: 0.0,
            pwin_sum: 0.0,
            child: None,
        });
    }

    let mut path: Vec<(usize, usize)> = Vec::with_capacity(24);
    let mut legal_edge_indices: Vec<usize> = Vec::with_capacity(MAX_CANDIDATE_ACTIONS);
    let mut unvisited: Vec<usize> = Vec::with_capacity(MAX_CANDIDATE_ACTIONS);
    let mut child_legal_buf: Vec<SoloAction>;

    for sim_idx in 0..sims {
        let mut local_crn_rng;
        let sim_rng: &mut SplitMix64 = if let Some(base) = crn_base_seed {
            local_crn_rng =
                SplitMix64::new(base ^ ((sim_idx as u64) + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            &mut local_crn_rng
        } else {
            &mut *rng
        };

        let mut det = root_state.clone();
        if !oracle_perfect_info {
            determinize_hidden_cards(&mut det, sim_rng);
        }
        path.clear();
        let mut node_idx = 0usize;
        let mut depth = 0usize;

        let (leaf_value, leaf_pwin) = loop {
            if matches!(det.phase, SoloPhase::GameOver { .. }) || depth >= 16 {
                break rollout_eval_pair(&det);
            }
            let legal_slice: &[SoloAction] = if node_idx == 0 {
                &root_legal
            } else {
                child_legal_buf = get_legal_actions(&det, MAX_CANDIDATE_ACTIONS);
                &child_legal_buf
            };
            if legal_slice.is_empty() {
                break rollout_eval_pair(&det);
            }

            legal_edge_indices.clear();
            for &a in legal_slice {
                let ei = if let Some(pos) = arena[node_idx].edges.iter().position(|e| e.action == a)
                {
                    pos
                } else {
                    let pos = arena[node_idx].edges.len();
                    arena[node_idx].edges.push(IsmctsEdge {
                        action: a,
                        prior: 1.0 / legal_slice.len().max(1) as f32,
                        visits: 0,
                        avail_visits: 0,
                        value_sum: 0.0,
                        pwin_sum: 0.0,
                        child: None,
                    });
                    pos
                };
                arena[node_idx].edges[ei].avail_visits += 1;
                legal_edge_indices.push(ei);
            }

            unvisited.clear();
            for &ei in &legal_edge_indices {
                if arena[node_idx].edges[ei].visits == 0 {
                    unvisited.push(ei);
                }
            }

            if !unvisited.is_empty() {
                let chosen_ei = if full_k_shrinkage && node_idx == 0 {
                    // Visit highest-prior widened candidates first!
                    *unvisited
                        .iter()
                        .max_by(|&&a, &&b| {
                            arena[0].edges[a].prior.total_cmp(&arena[0].edges[b].prior)
                        })
                        .unwrap_or(&unvisited[0])
                } else {
                    unvisited[sim_rng.gen_range_usize(unvisited.len())]
                };
                let act = arena[node_idx].edges[chosen_ei].action;
                let step_res = if full_k_shrinkage {
                    crate::gumbel::advance_forced_solo_child_mut(&mut det, act)
                } else {
                    apply_action_mut(&mut det, act)
                };
                if step_res.is_err() {
                    break rollout_eval_pair(&det);
                }
                let child_idx = arena.len();
                arena.push(IsmctsNode::new());
                arena[node_idx].edges[chosen_ei].child = Some(child_idx);
                path.push((node_idx, chosen_ei));
                break fast_rollout(&mut det, rollout_cap, sim_rng);
            }

            let mut best_ei = legal_edge_indices[0];
            let mut best_ucb = f32::NEG_INFINITY;
            let parent_v_sqrt = if full_k_shrinkage && node_idx == 0 {
                (arena[0].edges.iter().map(|e| e.visits).sum::<u32>().max(1) as f32).sqrt()
            } else {
                1.0
            };
            for &ei in &legal_edge_indices {
                let e = &arena[node_idx].edges[ei];
                let q = e.value_sum / e.visits.max(1) as f32;
                let explore = if full_k_shrinkage && node_idx == 0 {
                    // Heuristic-priored PUCT (`c_puct = 0.60`, Carbon High `[MEDIUM-B5]`):
                    // focuses sims on top contenders while still giving 2-turn setup moves >= 3..6 visits!
                    0.60 * e.prior * parent_v_sqrt / (1.0 + e.visits as f32)
                } else {
                    c_puct * ((e.avail_visits.max(1) as f32).ln() / e.visits.max(1) as f32).sqrt()
                };
                let ucb = q + explore;
                if ucb > best_ucb {
                    best_ucb = ucb;
                    best_ei = ei;
                }
            }

            let act = arena[node_idx].edges[best_ei].action;
            let step_res = if full_k_shrinkage {
                crate::gumbel::advance_forced_solo_child_mut(&mut det, act)
            } else {
                apply_action_mut(&mut det, act)
            };
            if step_res.is_err() {
                break rollout_eval_pair(&det);
            }
            path.push((node_idx, best_ei));
            depth += 1;

            if let Some(ci) = arena[node_idx].edges[best_ei].child {
                node_idx = ci;
            } else {
                let child_idx = arena.len();
                arena.push(IsmctsNode::new());
                arena[node_idx].edges[best_ei].child = Some(child_idx);
                break fast_rollout(&mut det, rollout_cap, sim_rng);
            }
        };

        for &(ni, ei) in &path {
            let e = &mut arena[ni].edges[ei];
            e.visits += 1;
            e.value_sum += leaf_value;
            e.pwin_sum += leaf_pwin;
        }
    }

    let total_visits: f32 = arena[0]
        .edges
        .iter()
        .map(|e| e.visits as f32)
        .sum::<f32>()
        .max(1.0);
    let mut ranked: Vec<(SoloAction, u32, f32, f32)> = arena[0]
        .edges
        .iter()
        .map(|e| {
            if e.visits > 0 {
                (
                    e.action,
                    e.visits,
                    e.value_sum / e.visits as f32,
                    e.pwin_sum / e.visits as f32,
                )
            } else {
                (e.action, 0, -1.0, 0.0)
            }
        })
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.total_cmp(&a.2)));

    let best_act = ranked[0].0;
    let q_best = ranked[0].2;
    let est_p_win = ranked[0].3.clamp(0.0, 1.0);
    let visited_qs: Vec<f32> = ranked
        .iter()
        .filter(|x| x.1 >= 2)
        .map(|x| x.2)
        .collect();
    let q_gap = if visited_qs.len() >= 2 {
        let mut s = visited_qs;
        s.sort_by(|a, b| b.total_cmp(a));
        (s[0] - s[1]).max(0.0)
    } else if ranked.len() >= 2 && ranked[1].1 > 0 {
        (q_best - ranked[1].2).max(0.0)
    } else {
        0.0
    };
    let mut all_visited_qs: Vec<f32> = ranked
        .iter()
        .filter(|x| x.1 > 0)
        .map(|x| x.2)
        .collect();
    let q_consequence = if all_visited_qs.len() >= 2 {
        all_visited_qs.sort_by(f32::total_cmp);
        let med = all_visited_qs[all_visited_qs.len() / 2];
        let top = *all_visited_qs.last().unwrap_or(&q_best);
        (top - med).max(0.0)
    } else {
        0.0
    };

    let policy = if full_k_shrinkage {
        // Carbon High `[solo-v7b]` Point #3: True Convex Empirical-Bayes Shrinkage with
        // variance-normalized MCTS evidence so `PatronTour`'s smaller 22-step rollout Q spread
        // (`~0.04..0.07`) cleanly overrides `Greedy` (`1.6%` win rate) while tied rollouts still
        // break smoothly via deterministic `base` (`KL ~ 0.30–0.40`)!
        let max_s = quick_scores
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        let (q_sum, q_cnt) = arena[0]
            .edges
            .iter()
            .filter(|e| e.visits > 0)
            .fold((0.0f32, 0u32), |(acc, n), e| {
                (acc + e.value_sum / e.visits as f32, n + 1)
            });
        let q_baseline = if q_cnt > 0 {
            q_sum / q_cnt as f32
        } else {
            0.0
        };
        let q_var = if q_cnt >= 2 {
            arena[0]
                .edges
                .iter()
                .filter(|e| e.visits > 0)
                .map(|e| {
                    let dq = (e.value_sum / e.visits as f32) - q_baseline;
                    dq * dq
                })
                .sum::<f32>()
                / q_cnt as f32
        } else {
            0.045 * 0.045
        };
        let q_std = q_var.sqrt().clamp(0.030, 0.060);
        let best_visits = ranked.first().map_or(0, |x| x.1);

        let mut logits = Vec::with_capacity(all_root_legal.len());
        let mut max_l = f32::NEG_INFINITY;
        for (&a, &sc) in all_root_legal.iter().zip(&quick_scores) {
            let base = (sc - max_s) / 0.115;
            let mut l = if let Some(e) = arena[0].edges.iter().find(|e| e.action == a && e.visits > 0) {
                let v = e.visits as f32;
                let q = e.value_sum / v;
                let w = v / (v + 8.0);
                (1.0 - 0.55 * w) * base + w * ((q - q_baseline) / q_std)
            } else {
                base
            };
            if a == best_act && best_visits >= 24 {
                l += 0.35;
            }
            if l > max_l {
                max_l = l;
            }
            logits.push((a, l));
        }
        let mut exps: Vec<(SoloAction, f32)> = logits
            .into_iter()
            .map(|(a, l)| (a, (l - max_l).exp()))
            .collect();
        let sum_e: f32 = exps.iter().map(|x| x.1).sum::<f32>().max(1e-12);
        for (_, p) in &mut exps {
            *p /= sum_e;
        }
        exps
    } else if q_sharpened_dist {
        let has_multi = ranked.iter().any(|x| x.1 >= 2);
        let min_visits = if has_multi { 2 } else { 1 };
        let max_q = ranked
            .iter()
            .filter(|x| x.1 >= min_visits)
            .map(|x| x.2)
            .fold(f32::NEG_INFINITY, f32::max);
        let mut exps: Vec<(SoloAction, f32)> = ranked
            .iter()
            .filter(|x| x.1 >= min_visits && !(x.1 <= 4 && x.2 < max_q - 0.12))
            .map(|&(a, v, q, _)| (a, (v as f32) * ((q - max_q) / 0.035).exp()))
            .collect();
        if exps.is_empty() {
            exps.push((best_act, 1.0));
        }
        let sum_e: f32 = exps.iter().map(|x| x.1).sum::<f32>().max(1e-12);
        for (_, p) in &mut exps {
            *p /= sum_e;
        }
        exps
    } else {
        ranked
            .into_iter()
            .filter(|x| x.1 > 0)
            .map(|(a, v, _, _)| (a, v as f32 / total_visits))
            .collect()
    };

    SoloActionDecision {
        action: best_act,
        policy,
        q_gap,
        q_consequence,
        est_p_win,
        is_forced: false,
    }
}

#[inline]
fn rollout_eval_pair(state: &SoloState) -> (f32, f32) {
    let z = evaluate_state_lexicographic(state);
    let pwin = match state.phase {
        SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        } => 1.0,
        SoloPhase::GameOver {
            outcome: SoloOutcome::Defeat(_),
        } => 0.0,
        SoloPhase::SetupAssignTributes
        | SoloPhase::ChooseLead
        | SoloPhase::ChooseTurnOrder
        | SoloPhase::PlayCard { .. }
        | SoloPhase::ChoosePower { .. }
        | SoloPhase::ResolvePower { .. }
        | SoloPhase::Move { .. }
        | SoloPhase::ChooseSwapGoal { .. }
        | SoloPhase::ChooseLuckDiscard { .. }
        | SoloPhase::ChooseOuroborosRewardRotate
        | SoloPhase::ChooseCasingTheft { .. }
        | SoloPhase::ChoosePeekOrder { .. } => ((z + 0.75) / 1.50).clamp(0.06, 0.94),
    };
    (z, pwin)
}

/// Ultra-fast zero-clone placement heuristic used inside `fast_rollout` (`[HIGH-5]`):
/// eliminates >85% of `SoloState::clone()` heap allocations per ISMCTS move while scoring exact
/// goal/vista/heist points, Explorer proximity, portal richness, and Sightline alignment!
#[inline]
fn fast_rollout_play_score(state: &SoloState, card_id: u16, coord: labyrinth_rules::types::HexCoord, rot: u8) -> f32 {
    let cm = state.card(card_id).power_mask();
    let gm = labyrinth_solo::modes::active_goal_power_mask(state);
    let ov = BoardOverlay2::single_placed(coord, card_id, rot);
    let mut s = 0.0f32;
    let pts = exact_entry_points_at(state, cm, coord, ov, gm, 0);
    s += f32::from(pts) * 0.14;
    let d_exp = hex_distance(coord, state.explorer.pos.coord);
    if d_exp == 1 {
        s += 0.10;
    } else {
        s += 0.05 / f32::from(d_exp.max(1));
    }
    let wmask = rotate_portal_mask(card_outer_portal_mask(&state.cards, card_id), rot);
    s += (wmask.count_ones() as f32) * 0.015;
    if let ArchetypeState::PatronTour(pt) = &state.mode {
        if matches!(
            state.config.archetype,
            SoloArchetypeConfig::PatronTour {
                scoring: PatronScoring::ReverseLantern,
                ..
            }
        ) {
            let (lray, lext) = sightline_ray(
                &state.board,
                state.explorer.pos.coord,
                explorer_sightline_edge(state.explorer),
            );
            let sleep_fwd = neighbor_coord(pt.patron.pos.coord, pt.patron_edge);
            if lext == Some(coord) || lray.contains(&coord) || coord == sleep_fwd {
                s += 0.12;
                if (cm & gm) != 0 {
                    s += 0.10;
                }
            }
        } else {
            let (ray, ext) = sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge);
            if ext == Some(coord) || ray.contains(&coord) {
                s += 0.12;
            }
        }
    } else if let ArchetypeState::UsurpersWake(uw) = &state.mode
        && let Some(rp) = uw.rival_pawn
    {
        let (ray, ext) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge);
        if ext == Some(coord) || ray.contains(&coord) {
            s += 0.08;
        }
        if neighbor_coord(rp.pos.coord, uw.rival_edge) == coord && (cm & gm) != 0 {
            s -= 0.15;
        }
    } else if let ArchetypeState::NoHonor(nh) = &state.mode
        && let Some(w) = nh.watchman
        && !nh.haul.is_empty()
        && state.turn_moved
        && labyrinth_solo::board::is_on_sightline_with_overlay(
            &state.board,
            w.pos.coord,
            nh.watchman_edge,
            state.explorer.pos.coord,
            ov,
        )
        .is_some()
    {
        s -= 0.22;
    }
    s
}

#[inline]
fn fast_rollout_action_score(state: &SoloState, action: SoloAction) -> f32 {
    if let SoloAction::PlayCard {
        card_id,
        coord,
        rotation,
    } = action
    {
        return fast_rollout_play_score(state, card_id, coord, rotation);
    }
    if let SoloAction::StepMove { branch } = action {
        return quick_step_branch_score(state, branch);
    }
    if let SoloAction::ChoosePower { power } = action {
        // Carbon High `[CRITICAL-B2]`: score board-scrambling powers (`Logic`/`Brawn`/`Deviance`/
        // `Creativity`/`KnowHow`) below `DeclinePower` (`0.01`) inside fast blind rollouts so
        // rollouts stop randomly severing the Sightline corridor Explorer just built!
        let mut s = if matches!(
            power,
            labyrinth_rules::types::Power::Greed
                | labyrinth_rules::types::Power::Gusto
                | labyrinth_rules::types::Power::Stealth
                | labyrinth_rules::types::Power::Charm
                | labyrinth_rules::types::Power::Command
        ) {
            0.08
        } else if state.is_sanctuary_power(power) {
            0.04
        } else if matches!(
            power,
            labyrinth_rules::types::Power::Logic
                | labyrinth_rules::types::Power::Brawn
                | labyrinth_rules::types::Power::Deviance
                | labyrinth_rules::types::Power::Creativity
                | labyrinth_rules::types::Power::KnowHow
        ) {
            0.00
        } else {
            0.02
        };
        if let (
            SoloArchetypeConfig::TheOtherYou {
                mentor_persona,
                synergy,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) = (&state.config.archetype, &state.mode)
            && !oy.mentor_triggered_this_turn
            && (2..=3).contains(&hex_distance(state.explorer.pos.coord, oy.partner.pos.coord))
        {
            let trig = if *mentor_persona {
                oy.mentor_persona
            } else if *synergy == OtherYouSynergy::CrossTwinResonance {
                if oy.lead_is_a { oy.goal_b } else { oy.goal_a }
            } else {
                None
            };
            if trig.is_some_and(|tc| (state.card(tc).power_mask() & power.bit()) != 0) {
                s += 0.12;
            }
        }
        return s;
    }
    if matches!(action, SoloAction::DeclinePower) {
        return 0.01;
    }
    greedy_action_score(state, action)
}

fn fast_rollout(state: &mut SoloState, steps: usize, rng: &mut SplitMix64) -> (f32, f32) {
    for _ in 0..steps {
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        // `[CRITICAL-1]` + `[HIGH-5]`: stratified 24-action budget (8/card across lead + Sightlines + frontier!)
        // paired with zero-clone fork-aware rollout scoring (`3x-4x` faster than cloning `SoloState`!).
        let legal = get_legal_actions(state, 24);
        if legal.is_empty() {
            break;
        }
        let picked = if legal.len() <= 2 {
            let a0 = legal[0];
            if legal.len() == 1 {
                a0
            } else if rng.gen_range_usize(6) == 0 {
                legal[rng.gen_range_usize(legal.len())]
            } else {
                let s0 = fast_rollout_action_score(state, legal[0]);
                let s1 = fast_rollout_action_score(state, legal[1]);
                if s0 >= s1 { legal[0] } else { legal[1] }
            }
        } else if rng.gen_range_usize(5) == 0 {
            legal[rng.gen_range_usize(legal.len())]
        } else {
            let mut best_a = legal[0];
            let mut best_s = f32::NEG_INFINITY;
            for _ in 0..4 {
                let cand = legal[rng.gen_range_usize(legal.len())];
                let s = fast_rollout_action_score(state, cand);
                if s > best_s {
                    best_s = s;
                    best_a = cand;
                }
            }
            best_a
        };
        if apply_action_mut(state, picked).is_err() {
            break;
        }
    }
    rollout_eval_pair(state)
}
