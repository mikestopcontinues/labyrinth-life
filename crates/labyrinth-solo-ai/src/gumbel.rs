use crate::agents::evaluate_state_lexicographic;
use crate::encoder::{
    encode_solo_rule_features, encode_solo_state_and_actions_into, ACTION_DIM, INPUT_DIM,
    MAX_CANDIDATE_ACTIONS,
};
use crate::fast_net::{SoloFastNet, SoloFastWorkspace, SoloNetEval, SoloRuleCache};
use labyrinth_solo::cards::determinize_hidden_cards;
use labyrinth_solo::engine::{apply_action_mut, get_legal_actions};
use labyrinth_solo::types::{
    ArchetypeState, SoloAction, SoloActor, SoloOutcome, SoloPhase, SoloState, SplitMix64,
};
use std::collections::HashMap;

/// Exact blended MCTS leaf & terminal value target in `[-1.0, +1.0]`:
/// `V_mcts = 0.65 * (2 * p_win - 1) + 0.35 * val_z`.
#[inline]
pub fn mcts_value_from_heads(val_z: f32, val_pwin: f32) -> f32 {
    (0.65 * (2.0 * val_pwin - 1.0) + 0.35 * val_z).clamp(-1.0, 1.0)
}

/// Terminal MCTS value on the exact same linear scale as `mcts_value_from_heads`.
#[inline]
pub fn terminal_mcts_value(state: &SoloState) -> (f32, f32, f32) {
    let z = evaluate_state_lexicographic(state);
    let p_win = if matches!(
        state.phase,
        SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        }
    ) {
        1.0
    } else {
        0.0
    };
    (mcts_value_from_heads(z, p_win), z, p_win)
}

/// Configuration for Observation-Keyed Single-Observer Gumbel-16 MCTS.
#[derive(Debug, Clone, Copy)]
pub struct SoloGumbelConfig {
    /// `0` = raw neural policy (`pol`), `16..=128` = Gumbel Sequential Halving + Observation-Keyed PUCT.
    pub sims: usize,
    pub gumbel_top_k: usize,
    pub c_puct: f32,
    /// Scale multiplier on root Gumbel(0, 1) noise (`0.0` for deterministic eval, `0.20..0.45` for self-play).
    pub gumbel_noise_scale: f32,
    pub sample_from_improved_policy: bool,
    pub oracle_perfect_info: bool,
    /// Skip returning 29 KB feature buffers during pure eval/benchmarks (`true` only in self-play).
    pub record_features: bool,
    /// Optional per-sim CRN base seed so paired counterfactual JSD sims draw identical hidden decks.
    pub crn_base_seed: Option<u64>,
}

impl SoloGumbelConfig {
    pub const fn policy_only() -> Self {
        Self {
            sims: 0,
            gumbel_top_k: 16,
            c_puct: 1.25,
            gumbel_noise_scale: 0.0,
            sample_from_improved_policy: false,
            oracle_perfect_info: false,
            record_features: false,
            crn_base_seed: None,
        }
    }

    pub const fn eval_az(sims: usize) -> Self {
        Self {
            sims,
            gumbel_top_k: 16,
            c_puct: 1.25,
            gumbel_noise_scale: 0.0,
            sample_from_improved_policy: false,
            oracle_perfect_info: false,
            record_features: false,
            crn_base_seed: None,
        }
    }

    pub const fn eval_az_oracle(sims: usize) -> Self {
        Self {
            sims,
            gumbel_top_k: 16,
            c_puct: 1.25,
            gumbel_noise_scale: 0.0,
            sample_from_improved_policy: false,
            oracle_perfect_info: true,
            record_features: false,
            crn_base_seed: None,
        }
    }

    pub const fn selfplay(sims: usize, noise_scale: f32) -> Self {
        Self::selfplay_with_k(sims, 20, noise_scale)
    }

    pub const fn selfplay_with_k(sims: usize, gumbel_top_k: usize, noise_scale: f32) -> Self {
        Self {
            sims,
            gumbel_top_k,
            c_puct: 1.25,
            gumbel_noise_scale: noise_scale,
            sample_from_improved_policy: false,
            oracle_perfect_info: false,
            record_features: true,
            crn_base_seed: None,
        }
    }
}

/// Result of a single Gumbel-16 MCTS (or raw policy) root search.
#[derive(Debug, Clone)]
pub struct SoloSearchOutcome {
    pub action: SoloAction,
    pub improved_policy: Vec<(SoloAction, f32)>,
    /// `Q_best - Q_2nd` over visited actions (preferring `visits >= 2`).
    pub q_gap: f32,
    /// `Q_best - Q_median` over all root actions using completed Q values (decision consequence!).
    pub q_consequence: f32,
    /// Search-backed root win probability (`pwin_mix` for `sims > 0`, raw `val_pwin` for `sims == 0`).
    pub est_p_win: f32,
    /// Unsearched raw prior `val_pwin` from the root neural evaluation.
    pub root_prior_pwin: f32,
    pub root_val_z: f32,
    /// `true` when `root_legal.len() == 1` (forced hallway / single-target step; skipped from replay!).
    pub is_forced: bool,
    pub input_feat: Option<[f32; INPUT_DIM]>,
    pub action_feats: Vec<[f32; ACTION_DIM]>,
}

/// In-place zero-clone forced-child advancement (`K == 1` hallway / single-target steps).
pub fn advance_forced_solo_child_mut(state: &mut SoloState, action: SoloAction) -> Result<(), String> {
    apply_action_mut(state, action)?;
    for _ in 0..16 {
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        let legal = get_legal_actions(state, 2);
        if legal.len() != 1 {
            break;
        }
        apply_action_mut(state, legal[0])?;
    }
    Ok(())
}

/// Pure cloning wrapper around `advance_forced_solo_child_mut`.
pub fn advance_forced_solo_child(state: &SoloState, action: SoloAction) -> Result<SoloState, String> {
    let mut cur = state.clone();
    advance_forced_solo_child_mut(&mut cur, action)?;
    Ok(cur)
}

#[inline]
fn fnv_mix(mut h: u64, v: u64) -> u64 {
    h ^= v;
    h = h.wrapping_mul(0x0000_0100_0000_01b3);
    h
}

#[inline]
fn mix_coord(h: u64, c: labyrinth_rules::types::HexCoord) -> u64 {
    fnv_mix(h, ((u64::from(c.q as u16)) << 16) | u64::from(c.r as u16))
}

/// Framed optional coordinate hash (`solo-v7` Bug #4 fix): prevents `(Some(C), None)` from
/// aliasing with `(None, Some(C))` on consecutive optional fields!
#[inline]
fn mix_opt_coord(h: u64, opt: Option<labyrinth_rules::types::HexCoord>) -> u64 {
    match opt {
        Some(c) => mix_coord(fnv_mix(h, 1), c),
        None => fnv_mix(h, 0),
    }
}

#[inline]
fn mix_explorer(mut h: u64, e: labyrinth_rules::types::ExplorerState) -> u64 {
    h = mix_coord(h, e.pos.coord);
    fnv_mix(
        h,
        u64::from(e.pos.world_edge)
            | ((e.pos.portal as u64) << 4)
            | ((e.facing as u64) << 8),
    )
}

/// Fast `u64` observation hash keying child nodes under stochastic hidden draws.
/// Captures ALL observable game state (explorer/partner/hunter positions, board size,
/// `last_placed_coord`, `crossroads_cards`, `hand`, peeked deck prefix, `greed_depth`,
/// and all mode scalars/markers) while deliberately EXCLUDING `discard_pile` and unseen deck
/// permutations so deterministic transitions stay merged and `[Safe, Bust]` never aliases!
pub fn active_obs_hash(state: &SoloState) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let actor_tag = |a: SoloActor| -> u64 {
        match a {
            SoloActor::Primary => 1,
            SoloActor::Partner => 2,
            SoloActor::Hunter(i) => 3 + u64::from(i),
            SoloActor::Rival => 11,
            SoloActor::Patron => 12,
        }
    };
    let after_tag = |after: labyrinth_solo::types::AfterSoloMove| -> u64 {
        match after {
            labyrinth_solo::types::AfterSoloMove::PlayCard => 1,
            labyrinth_solo::types::AfterSoloMove::ChoosePower {
                played_card_id,
                is_greed_bonus,
                greed_depth,
            } => {
                2 | (u64::from(played_card_id) << 8)
                    | (u64::from(is_greed_bonus) << 24)
                    | (u64::from(greed_depth) << 28)
            }
            labyrinth_solo::types::AfterSoloMove::FinishPower {
                is_greed_bonus,
                greed_depth,
            } => 3 | (u64::from(is_greed_bonus) << 8) | (u64::from(greed_depth) << 12),
            labyrinth_solo::types::AfterSoloMove::SecondExplorerMove {
                actor,
                steps,
                then_play_card,
            } => {
                4 | (actor_tag(actor) << 8)
                    | (u64::from(steps) << 12)
                    | (u64::from(then_play_card) << 16)
            }
            labyrinth_solo::types::AfterSoloMove::EndTurn => 5,
        }
    };
    let kind_tag = |kind: labyrinth_solo::types::MoveKind| -> u64 {
        match kind {
            labyrinth_solo::types::MoveKind::Normal => 1,
            labyrinth_solo::types::MoveKind::Gusto => 2,
            labyrinth_solo::types::MoveKind::Command {
                ignore_hazards,
                split_pivot_available,
            } => 3 | (u64::from(ignore_hazards) << 4) | (u64::from(split_pivot_available) << 5),
            labyrinth_solo::types::MoveKind::CursedMarch => 4,
        }
    };
    let phase_tag: u64 = match state.phase {
        SoloPhase::SetupAssignTributes => 1,
        SoloPhase::ChooseLead => 13,
        SoloPhase::ChooseTurnOrder => 2,
        SoloPhase::PlayCard {
            is_greed_bonus,
            greed_depth,
        } => 3 | (u64::from(is_greed_bonus) << 8) | (u64::from(greed_depth) << 12),
        SoloPhase::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
        } => {
            4 | (u64::from(played_card_id) << 8)
                | (u64::from(is_greed_bonus) << 24)
                | (u64::from(greed_depth) << 28)
        }
        SoloPhase::ResolvePower {
            power,
            source_card_id,
            is_greed_bonus,
            greed_depth,
        } => {
            5 | (u64::from(power.index() as u16) << 8)
                | (u64::from(source_card_id) << 16)
                | (u64::from(is_greed_bonus) << 32)
                | (u64::from(greed_depth) << 36)
        }
        SoloPhase::Move {
            actor,
            steps_remaining,
            kind,
            after,
            start_coord,
            hit_hazard_this_move,
            entered_other_hex_this_move,
        } => {
            h = mix_coord(h, start_coord);
            h = fnv_mix(h, after_tag(after));
            6 | (u64::from(steps_remaining) << 8)
                | (actor_tag(actor) << 16)
                | (kind_tag(kind) << 24)
                | (u64::from(hit_hazard_this_move) << 32)
                | (u64::from(entered_other_hex_this_move) << 33)
        }
        SoloPhase::ChooseSwapGoal { actor, after } => {
            h = fnv_mix(h, after_tag(after));
            7 | (actor_tag(actor) << 8)
        }
        SoloPhase::ChooseLuckDiscard {
            discard_remaining,
            is_greed_bonus,
            greed_depth,
            is_ouroboros_reward,
        } => {
            8 | (u64::from(discard_remaining) << 8)
                | (u64::from(is_greed_bonus) << 16)
                | (u64::from(greed_depth) << 20)
                | (u64::from(is_ouroboros_reward) << 28)
        }
        SoloPhase::ChooseOuroborosRewardRotate => 9,
        SoloPhase::ChooseCasingTheft { options } => {
            0x0a | (u64::from(options[0]) << 8) | (u64::from(options[1]) << 24)
        }
        SoloPhase::ChoosePeekOrder { top_two } => {
            0x0b | (u64::from(top_two[0]) << 8) | (u64::from(top_two[1]) << 24)
        }
        SoloPhase::GameOver { .. } => 12,
    };
    h = fnv_mix(h, phase_tag);
    h = fnv_mix(h, u64::from(state.turn));
    h = fnv_mix(h, state.remaining_clock() as u64);
    h = fnv_mix(h, state.draw_pile.len() as u64);
    h = fnv_mix(h, state.board.len() as u64);
    // Order-independent commutative board fingerprint (zero aliasing on divergent erosion/rotation!).
    let mut board_fp = 0u64;
    for placed in state.board.values() {
        let mut entry = mix_coord(0x9E37_79B9_7F4A_7C15, placed.coord);
        entry = fnv_mix(
            entry,
            u64::from(placed.card_id) | (u64::from(placed.rotation) << 16),
        );
        board_fp = board_fp.wrapping_add(entry);
    }
    h = fnv_mix(h, board_fp);
    h = fnv_mix(
        h,
        u64::from(state.turn_played_card)
            | (u64::from(state.turn_moved) << 1)
            | (u64::from(state.turn_loud) << 2)
            | (u64::from(state.is_sanctuary_active()) << 3)
            | (u64::from(state.is_sanctuary_on_cooldown()) << 4)
            | (u64::from(state.turn_chain_powers_mask) << 8)
            | (u64::from(state.turn_score_gained as u16) << 24)
            | (u64::from(state.primary_idle_turns) << 40)
            | (u64::from(state.partner_idle_turns) << 48),
    );
    h = fnv_mix(
        h,
        (u64::from(state.telemetry.stall_rotary_move_phases) << 32)
            | u64::from(state.telemetry.total_move_phases),
    );
    h = mix_explorer(h, state.explorer);
    h = mix_opt_coord(h, state.last_placed_coord);
    h = mix_opt_coord(h, state.primary_triggered_hex);
    h = mix_opt_coord(h, state.primary_last_idle_coord);
    h = mix_opt_coord(h, state.partner_last_idle_coord);
    h = fnv_mix(h, state.turn_scored_coords.len() as u64);
    for &(a, c) in &state.turn_scored_coords {
        h = fnv_mix(h, actor_tag(a));
        h = mix_coord(h, c);
    }
    h = fnv_mix(h, state.hand.len() as u64);
    for &c in &state.hand {
        h = fnv_mix(h, u64::from(c));
    }
    h = fnv_mix(h, state.crossroads_cards.len() as u64);
    for &c in &state.crossroads_cards {
        h = fnv_mix(h, u64::from(c));
    }
    let kt = state.known_top_deck_count.min(state.draw_pile.len());
    h = fnv_mix(h, kt as u64);
    for &c in &state.draw_pile[..kt] {
        h = fnv_mix(h, u64::from(c));
    }
    let kb = state
        .known_bottom_deck_count
        .min(state.draw_pile.len().saturating_sub(kt));
    h = fnv_mix(h, kb as u64);
    for &c in &state.draw_pile[state.draw_pile.len() - kb..] {
        h = fnv_mix(h, u64::from(c));
    }
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            h = mix_explorer(h, oy.partner);
            h = mix_opt_coord(h, oy.partner_triggered_hex);
            h = fnv_mix(h, u64::from(oy.goal_a.unwrap_or(0)));
            h = fnv_mix(h, u64::from(oy.goal_b.unwrap_or(0)));
            h = fnv_mix(h, u64::from(oy.mentor_persona.unwrap_or(0)));
            h = fnv_mix(
                h,
                u64::from(oy.hits_a)
                    | (u64::from(oy.hits_b) << 4)
                    | ((oy.banked_a.len() as u64) << 8)
                    | ((oy.banked_b.len() as u64) << 12)
                    | (u64::from(oy.lives) << 16)
                    | (u64::from(oy.lead_is_a) << 20)
                    | (u64::from(oy.pending_bank_a) << 21)
                    | (u64::from(oy.pending_bank_b) << 22)
                    | (u64::from(oy.hit_a_this_turn) << 23)
                    | (u64::from(oy.hit_b_this_turn) << 24)
                    | (u64::from(oy.used_cc_this_turn) << 25)
                    | (u64::from(oy.swapped_goals_this_turn) << 26)
                    | (u64::from(oy.spent_a) << 27)
                    | (u64::from(oy.spent_b) << 28)
                    | (u64::from(oy.mentor_triggered_this_turn) << 29),
            );
        }
        ArchetypeState::ShadowHunt(sh) => {
            for (i, g) in sh.goals.iter().enumerate() {
                let hits = sh.goal_hits.get(i).copied().unwrap_or(0);
                h = fnv_mix(h, u64::from(g.unwrap_or(0)) | (u64::from(hits) << 16));
            }
            h = fnv_mix(h, u64::from(sh.stalker_persona.unwrap_or(0)));
            h = fnv_mix(
                h,
                u64::from(sh.points as u16)
                    | (u64::from(sh.torches) << 16)
                    | (u64::from(sh.wall_phase_parity) << 32)
                    | (u64::from(sh.dared_this_turn) << 33)
                    | (u64::from(sh.dared_bounty_this_turn) << 34)
                    | (u64::from(sh.banked_this_turn) << 35),
            );
            for hunter in &sh.hunters {
                h = mix_explorer(h, hunter.pos);
                h = fnv_mix(
                    h,
                    u64::from(hunter.idle_turns)
                        | (u64::from(hunter.mislead_edge.unwrap_or(7)) << 8)
                        | (u64::from(hunter.command_moved_this_turn) << 12)
                        | (u64::from(hunter.gaze_edge) << 16)
                        | (u64::from(hunter.gaze_locked_this_turn) << 20)
                        | (u64::from(hunter.stunned) << 21),
                );
            }
        }
        ArchetypeState::DevilsArithmetic(da) => {
            for i in 0..3 {
                h = fnv_mix(
                    h,
                    u64::from(da.contracts[i])
                        | (u64::from(da.tribute_counts[i]) << 16)
                        | (u64::from(da.contradiction_scores[i]) << 24)
                        | (u64::from(da.locked_power[i].map_or(31, |p| p.index() as u8)) << 32)
                        | (u64::from(da.turn_locked_power[i].map_or(31, |p| p.index() as u8)) << 40)
                        | (u64::from(da.dividend_used[i]) << 48),
                );
            }
            h = fnv_mix(
                h,
                u64::from(da.lives)
                    | (u64::from(da.role_offset) << 8)
                    | (u64::from(da.muted_slot.unwrap_or(7)) << 16)
                    | ((da.pending_dividend_cards.len() as u64) << 24)
                    | (u64::from(da.overpay_events) << 32),
            );
            for &dc in &da.pending_dividend_cards {
                h = fnv_mix(h, u64::from(dc));
            }
        }
        ArchetypeState::NoHonor(nh) => {
            h = fnv_mix(h, u64::from(nh.goal.unwrap_or(0)));
            h = fnv_mix(
                h,
                (nh.haul.len() as u64)
                    | ((nh.bank.len() as u64) << 6)
                    | (u64::from(nh.delve) << 12)
                    | (u64::from(nh.bank_points) << 18)
                    | ((u64::from(nh.escapes_remaining) & 0xF) << 24)
                    | ((u64::from(nh.lives) & 0xF) << 28)
                    | (u64::from(nh.cased_this_turn) << 32)
                    | (u64::from(nh.escaped_this_turn) << 33)
                    | (u64::from(nh.stashed_this_turn) << 34)
                    | (u64::from(nh.concealed_power.map_or(31, |p| p.index() as u8)) << 36)
                    | (u64::from(nh.busts) << 44),
            );
            for &c in &nh.haul {
                h = fnv_mix(h, u64::from(c));
            }
            for v in &nh.vault_slots {
                h = fnv_mix(h, u64::from(v.unwrap_or(0)));
            }
            if let Some(w) = nh.watchman {
                h = mix_explorer(h, w);
                h = fnv_mix(
                    h,
                    u64::from(nh.watchman_edge)
                        | (u64::from(nh.watchman_locked_this_turn) << 4)
                        | (u64::from(nh.watchman_command_moved_this_turn) << 5)
                        | ((u64::from(nh.watchman_confiscations) & 0xFF) << 8),
                );
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
            for (i, s) in uw.slots.iter().enumerate() {
                h = fnv_mix(
                    h,
                    u64::from(s.unwrap_or(0))
                        | (u64::from(uw.protected_this_turn[i]) << 16)
                        | (u64::from(uw.pending_refill[i]) << 17),
                );
            }
            h = fnv_mix(h, u64::from(uw.usurper_persona.unwrap_or(0)));
            h = fnv_mix(h, u64::from(uw.rival_claimed.last().copied().unwrap_or(0)));
            h = fnv_mix(
                h,
                u64::from(uw.rival_slot)
                    | (u64::from(uw.rival_dir_right) << 4)
                    | ((uw.player_claimed.len() as u64) << 8)
                    | ((uw.rival_claimed.len() as u64) << 16)
                    | (u64::from(uw.hazard_debt as u16) << 24)
                    | (u64::from(uw.claims_this_turn) << 40)
                    | (u64::from(uw.rival_frozen_this_turn) << 44)
                    | (u64::from(uw.rival_embargoed_this_turn) << 45)
                    | (u64::from(uw.rival_stunned) << 46)
                    | (u64::from(uw.rival_stunned_pending) << 47)
                    | (u64::from(uw.denied_rival_this_turn) << 48)
                    | (u64::from(uw.lead_streak as u8) << 52),
            );
            if let Some(rp) = uw.rival_pawn {
                h = mix_explorer(h, rp);
                h = fnv_mix(
                    h,
                    u64::from(uw.rival_edge)
                        | (u64::from(uw.rival_edge_locked_this_turn) << 4)
                        | (u64::from(uw.rival_command_moved_this_turn) << 5)
                        | (u64::from(uw.score_points as u16) << 8),
                );
            }
        }
        ArchetypeState::PatronTour(pt) => {
            h = mix_explorer(h, pt.patron);
            for c in &pt.commissions {
                h = fnv_mix(h, u64::from(c.unwrap_or(0)));
            }
            h = fnv_mix(h, u64::from(pt.taste_persona.unwrap_or(0)));
            h = fnv_mix(
                h,
                u64::from(pt.patron_edge)
                    | (u64::from(pt.patron_locked_this_turn) << 4)
                    | (u64::from(pt.patron_command_moved_this_turn) << 5)
                    | (u64::from(pt.banked_this_turn) << 6)
                    | (u64::from(pt.points as u16) << 8)
                    | ((pt.banked_commissions.len() as u64) << 24)
                    | ((u64::from(pt.restless_burns) & 0xFF) << 40)
                    | ((u64::from(pt.diva_selfies) & 0xFF) << 48),
            );
        }
        ArchetypeState::Ferryman(f) => {
            h = fnv_mix(h, u64::from(f.goal.unwrap_or(0)));
            h = mix_coord(h, f.passenger_coord);
            h = mix_coord(h, f.dest_coord);
            h = mix_opt_coord(h, f.last_placed_coord);
            h = mix_opt_coord(h, f.prev_turn_placed_coord);
            h = fnv_mix(
                h,
                u64::from(f.carrying)
                    | (u64::from(f.validation_mask) << 2)
                    | ((f.delivered_fares.len() as u64) << 6)
                    | (u64::from(f.travel_allowance) << 12)
                    | (u64::from(f.delivered_this_turn) << 20),
            );
        }
        ArchetypeState::Ouroboros(ob) => {
            h = fnv_mix(h, u64::from(ob.goal.unwrap_or(0)));
            h = fnv_mix(
                h,
                u64::from(ob.lives)
                    | (u64::from(ob.reward_available) << 8)
                    | (u64::from(ob.reward_used_this_turn) << 9),
            );
        }
    }
    h
}

/// Fast pre-encode 128-bit leaf cache key combining `obs_key` with observable `discard_pile`
/// power histogram and `legal.len()`, skipping `encode_solo_state_and_actions_into` on cache hits!
#[inline]
fn fast_leaf_cache_key_128(state: &SoloState, obs_key: u64, legal_len: usize) -> u128 {
    let mut power_cnts = [0u8; 16];
    for &cid in &state.discard_pile {
        for p in state.card(cid).powers {
            power_cnts[p.index()] = power_cnts[p.index()].saturating_add(1);
        }
    }
    let mut h2 = 0x9e37_79b9_7f4a_7c15u64;
    h2 = fnv_mix(h2, state.discard_pile.len() as u64);
    h2 = fnv_mix(h2, legal_len as u64);
    let lo = u64::from_le_bytes([
        power_cnts[0],
        power_cnts[1],
        power_cnts[2],
        power_cnts[3],
        power_cnts[4],
        power_cnts[5],
        power_cnts[6],
        power_cnts[7],
    ]);
    let hi = u64::from_le_bytes([
        power_cnts[8],
        power_cnts[9],
        power_cnts[10],
        power_cnts[11],
        power_cnts[12],
        power_cnts[13],
        power_cnts[14],
        power_cnts[15],
    ]);
    h2 = fnv_mix(h2, lo);
    h2 = fnv_mix(h2, hi);
    (u128::from(obs_key) << 64) | u128::from(h2)
}

#[inline]
fn next_unit_f64(rng: &mut SplitMix64) -> f64 {
    (rng.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
}

#[inline]
fn sample_gumbel(rng: &mut SplitMix64) -> f32 {
    let u = next_unit_f64(rng).clamp(1e-7, 1.0 - 1e-7) as f32;
    -(-u.ln()).ln()
}

/// Calibrated Danihelka et al. (ICLR 2022) Gumbel `AlphaZero` monotone Q-scaling on `[-1, +1]`:
/// `c_visit = 20.0, c_scale = 0.16` (slope `3.36` at `N=1`, `6.40` at `N=20` — matching 2P–6P's
/// `[0, 1]` Jacobian scale so early 1..2-visit leaf noise never obliterates root logits!).
#[inline]
pub fn gumbel_sigma(delta_q: f32, max_visit: u32) -> f32 {
    (20.0 + max_visit as f32) * 0.16 * delta_q
}

struct ObsEdge {
    action: SoloAction,
    prior: f32,
    visits: u32,
    value_sum: f32,
    pwin_sum: f32,
    children: Vec<(u64, usize)>,
}

struct ObsNode {
    v_eval: f32,
    v_sum: f32,
    pwin_eval: f32,
    visits: u32,
    edges: Vec<ObsEdge>,
}

/// Zero-alloc interior leaf evaluator: checks pre-encode cache before touching features, then
/// encodes directly into `ws.leaf_actions` with zero per-leaf heap `Vec` allocation!
fn eval_leaf_cached(
    net: &SoloFastNet,
    rule_cache: &SoloRuleCache,
    ws: &mut SoloFastWorkspace,
    state: &SoloState,
    obs_key: u64,
    legal: &[SoloAction],
    cache: &mut HashMap<u128, SoloNetEval>,
) -> SoloNetEval {
    let key = fast_leaf_cache_key_128(state, obs_key, legal.len());
    if let Some(hit) = cache.get(&key) {
        return hit.clone();
    }
    let (input, k) =
        encode_solo_state_and_actions_into(state, legal, &rule_cache.rule_feat, &mut ws.leaf_actions);
    let ev = net.evaluate_leaf_in_ws(&input, k, rule_cache, ws);
    cache.insert(key, ev.clone());
    ev
}

/// Root evaluator: optionally returns `(input, actions)` ONLY when `record_features == true`!
fn eval_root_cached(
    net: &SoloFastNet,
    rule_cache: &SoloRuleCache,
    ws: &mut SoloFastWorkspace,
    state: &SoloState,
    legal: &[SoloAction],
    record_features: bool,
    cache: &mut HashMap<u128, SoloNetEval>,
) -> (SoloNetEval, Option<[f32; INPUT_DIM]>, Vec<[f32; ACTION_DIM]>) {
    let obs_key = active_obs_hash(state);
    let key = fast_leaf_cache_key_128(state, obs_key, legal.len());
    let (input, k) =
        encode_solo_state_and_actions_into(state, legal, &rule_cache.rule_feat, &mut ws.leaf_actions);
    let actions_out = if record_features {
        ws.leaf_actions[..k].to_vec()
    } else {
        Vec::new()
    };
    let ev = if let Some(hit) = cache.get(&key) {
        hit.clone()
    } else {
        let computed = net.evaluate_leaf_in_ws(&input, k, rule_cache, ws);
        cache.insert(key, computed.clone());
        computed
    };
    (ev, record_features.then_some(input), actions_out)
}

/// Convenience wrapper that builds a local `SoloRuleCache` + `SoloFastWorkspace`.
pub fn run_solo_gumbel_mcts(
    root_state: &SoloState,
    net: &SoloFastNet,
    cfg: SoloGumbelConfig,
    rng: &mut SplitMix64,
) -> SoloSearchOutcome {
    let rule_feat = encode_solo_rule_features(&root_state.config);
    let rule_cache = net.prepare_rule_cache(&rule_feat);
    let mut ws = SoloFastWorkspace::new();
    run_solo_gumbel_mcts_with_cache(root_state, net, &rule_cache, &mut ws, cfg, rng)
}

/// Runs Observation-Keyed Single-Observer Gumbel-16 MCTS (or raw policy when `cfg.sims == 0`),
/// reusing a per-game `SoloRuleCache` and `SoloFastWorkspace`!
pub fn run_solo_gumbel_mcts_with_cache(
    root_state: &SoloState,
    net: &SoloFastNet,
    rule_cache: &SoloRuleCache,
    ws: &mut SoloFastWorkspace,
    cfg: SoloGumbelConfig,
    rng: &mut SplitMix64,
) -> SoloSearchOutcome {
    let root_legal = get_legal_actions(root_state, MAX_CANDIDATE_ACTIONS);
    if root_legal.is_empty() {
        return SoloSearchOutcome {
            action: SoloAction::DeclinePower,
            improved_policy: Vec::new(),
            q_gap: 0.0,
            q_consequence: 0.0,
            est_p_win: 0.0,
            root_prior_pwin: 0.0,
            root_val_z: -1.0,
            is_forced: true,
            input_feat: None,
            action_feats: Vec::new(),
        };
    }
    if root_legal.len() == 1 {
        let a = root_legal[0];
        return SoloSearchOutcome {
            action: a,
            improved_policy: vec![(a, 1.0)],
            q_gap: 0.0,
            q_consequence: 0.0,
            est_p_win: 0.5,
            root_prior_pwin: 0.5,
            root_val_z: 0.0,
            is_forced: true,
            input_feat: None,
            action_feats: Vec::new(),
        };
    }

    let mut cache: HashMap<u128, SoloNetEval> = HashMap::with_capacity(cfg.sims.max(4) * 2);
    let (root_ev, root_input, root_actions) = eval_root_cached(
        net,
        rule_cache,
        ws,
        root_state,
        &root_legal,
        cfg.record_features,
        &mut cache,
    );
    let root_v = mcts_value_from_heads(root_ev.val_z, root_ev.val_pwin);
    let k = root_legal.len();

    // Pure policy tier (`pol`): pick argmax of raw policy priors directly.
    if cfg.sims == 0 {
        let mut best_i = 0usize;
        let mut best_p = f32::NEG_INFINITY;
        let mut second_p = f32::NEG_INFINITY;
        for (i, &p) in root_ev.priors.iter().enumerate() {
            if p > best_p {
                second_p = best_p;
                best_p = p;
                best_i = i;
            } else if p > second_p {
                second_p = p;
            }
        }
        let mut sorted_p = root_ev.priors.clone();
        sorted_p.sort_by(f32::total_cmp);
        let med_p = sorted_p[sorted_p.len() / 2];
        let policy: Vec<(SoloAction, f32)> = root_legal
            .iter()
            .copied()
            .zip(root_ev.priors.iter().copied())
            .collect();
        return SoloSearchOutcome {
            action: root_legal[best_i],
            improved_policy: policy,
            q_gap: (best_p - second_p).max(0.0),
            q_consequence: (best_p - med_p).max(0.0),
            est_p_win: root_ev.val_pwin,
            root_prior_pwin: root_ev.val_pwin,
            root_val_z: root_ev.val_z,
            is_forced: false,
            input_feat: root_input,
            action_feats: root_actions,
        };
    }

    // Build root node in arena.
    let mut arena: Vec<ObsNode> = Vec::with_capacity(cfg.sims + 2);
    let root_edges: Vec<ObsEdge> = root_legal
        .iter()
        .copied()
        .zip(root_ev.priors.iter().copied())
        .map(|(action, prior)| ObsEdge {
            action,
            prior,
            visits: 0,
            value_sum: 0.0,
            pwin_sum: 0.0,
            children: Vec::new(),
        })
        .collect();
    arena.push(ObsNode {
        v_eval: root_v,
        v_sum: root_v,
        pwin_eval: root_ev.val_pwin,
        visits: 1,
        edges: root_edges,
    });

    // Gumbel Top-K Sequential Halving schedule at root!
    let gumbels: Vec<f32> = if cfg.gumbel_noise_scale > 0.0 {
        (0..k)
            .map(|_| sample_gumbel(rng) * cfg.gumbel_noise_scale)
            .collect()
    } else {
        vec![0.0f32; k]
    };

    // Carbon High `[HIGH-3]`: `m_init <= sims / 8` guarantees `>= 2` Phase-0 visits per
    // candidate across `sims = 64` (`m_init=8`), `96` (`m_init=12`), and `128` (`m_init=16`)!
    let m_init = k
        .min(cfg.gumbel_top_k.max(2))
        .min((cfg.sims / 8).max(2));
    let mut active: Vec<usize> = (0..k).collect();
    active.sort_by(|&a, &b| {
        (gumbels[b] + root_ev.logits[b]).total_cmp(&(gumbels[a] + root_ev.logits[a]))
    });
    active.truncate(m_init);

    let mut phases = 0usize;
    {
        let mut rem = active.len();
        while rem > 1 {
            phases += 1;
            rem = rem.div_ceil(2);
        }
    }
    let phases = phases.max(1);
    let mut sims_left = cfg.sims;
    let mut sim_counter = 0u64;
    let mut path: Vec<(usize, usize)> = Vec::with_capacity(24);

    for phase_idx in 0..phases {
        if sims_left == 0 || active.is_empty() {
            break;
        }
        let phases_rem = phases - phase_idx;
        let phase_budget = if phase_idx + 1 == phases {
            sims_left
        } else {
            (sims_left / phases_rem).max(active.len())
        };
        let visits_each = (phase_budget / active.len()).max(1);

        for _ in 0..visits_each {
            for &root_ei in &active {
                if sims_left == 0 {
                    break;
                }
                sims_left -= 1;
                sim_counter += 1;
                let mut local_crn_rng;
                let sim_rng: &mut SplitMix64 = if let Some(base) = cfg.crn_base_seed {
                    local_crn_rng =
                        SplitMix64::new(base ^ sim_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    &mut local_crn_rng
                } else {
                    &mut *rng
                };
                simulate_from_root_edge(
                    root_state,
                    root_ei,
                    net,
                    rule_cache,
                    ws,
                    cfg.c_puct,
                    cfg.oracle_perfect_info,
                    &mut arena,
                    &mut cache,
                    &mut path,
                    sim_rng,
                );
            }
            if sims_left == 0 {
                break;
            }
        }

        if active.len() > 1 && phase_idx + 1 < phases {
            let max_v = arena[0].edges.iter().map(|e| e.visits).max().unwrap_or(1);
            let v_mix = compute_v_mix(root_v, &arena[0].edges);
            active.sort_by(|&a, &b| {
                let qa = edge_completed_q(&arena[0].edges[a], v_mix);
                let qb = edge_completed_q(&arena[0].edges[b], v_mix);
                let sa = gumbels[a] + root_ev.logits[a] + gumbel_sigma(qa - v_mix, max_v);
                let sb = gumbels[b] + root_ev.logits[b] + gumbel_sigma(qb - v_mix, max_v);
                sb.total_cmp(&sa)
            });
            let next_len = active.len().div_ceil(2).max(1);
            active.truncate(next_len);
        }
    }

    while sims_left > 0 && !active.is_empty() {
        let root_ei = active[sims_left % active.len()];
        sims_left -= 1;
        sim_counter += 1;
        let mut local_crn_rng;
        let sim_rng: &mut SplitMix64 = if let Some(base) = cfg.crn_base_seed {
            local_crn_rng = SplitMix64::new(base ^ sim_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            &mut local_crn_rng
        } else {
            &mut *rng
        };
        simulate_from_root_edge(
            root_state,
            root_ei,
            net,
            rule_cache,
            ws,
            cfg.c_puct,
            cfg.oracle_perfect_info,
            &mut arena,
            &mut cache,
            &mut path,
            sim_rng,
        );
    }

    // Danihelka et al. (2022) improved policy + standardized Q stats + search-backed est_p_win!
    let max_v = arena[0].edges.iter().map(|e| e.visits).max().unwrap_or(1);
    let v_mix = compute_v_mix(root_v, &arena[0].edges);
    let pwin_mix = compute_pwin_mix(root_ev.val_pwin, &arena[0].edges);

    let mut imp_logits = Vec::with_capacity(k);
    let mut max_il = f32::NEG_INFINITY;
    let mut best_q_v2 = f32::NEG_INFINITY;
    let mut second_q_v2 = f32::NEG_INFINITY;
    let mut best_q_v1 = f32::NEG_INFINITY;
    let mut second_q_v1 = f32::NEG_INFINITY;
    let mut visited_qs = Vec::with_capacity(k);
    let mut best_action_idx = active.first().copied().unwrap_or(0);
    let mut best_score = f32::NEG_INFINITY;

    for i in 0..k {
        let e = &arena[0].edges[i];
        let q = edge_completed_q(e, v_mix);
        if e.visits >= 2 {
            if q > best_q_v2 {
                second_q_v2 = best_q_v2;
                best_q_v2 = q;
            } else if q > second_q_v2 {
                second_q_v2 = q;
            }
        }
        if e.visits >= 1 {
            visited_qs.push(q);
            if q > best_q_v1 {
                second_q_v1 = best_q_v1;
                best_q_v1 = q;
            } else if q > second_q_v1 {
                second_q_v1 = q;
            }
        }
        let il = root_ev.logits[i] + gumbel_sigma(q - v_mix, max_v);
        if il > max_il {
            max_il = il;
        }
        imp_logits.push(il);

        // Danihelka et al. (2022) Algorithm 2: final action selection MUST stay restricted to
        // Sequential Halving survivors (`active.contains(&i)`) compared at equal visit depth,
        // preventing shallow 1-visit mid-turn optimism from overthrowing deep finalists!
        if active.contains(&i) {
            let sc = gumbels[i] + il;
            if sc > best_score {
                best_score = sc;
                best_action_idx = i;
            }
        }
    }

    let mut imp_probs = Vec::with_capacity(k);
    let mut sum_ip = 0.0f32;
    for &il in &imp_logits {
        let e = (il - max_il).exp();
        imp_probs.push(e);
        sum_ip += e;
    }
    let inv_ip = 1.0 / sum_ip.max(1e-12);
    for p in &mut imp_probs {
        *p *= inv_ip;
    }

    if cfg.sample_from_improved_policy {
        let u = next_unit_f64(rng) as f32;
        let mut cdf = 0.0f32;
        for (i, &p) in imp_probs.iter().enumerate() {
            cdf += p;
            if u <= cdf || i + 1 == k {
                best_action_idx = i;
                break;
            }
        }
    }

    let improved_policy: Vec<(SoloAction, f32)> = root_legal
        .iter()
        .copied()
        .zip(imp_probs)
        .collect();
    let q_gap = if second_q_v2.is_finite() {
        (best_q_v2 - second_q_v2).max(0.0)
    } else if second_q_v1.is_finite() {
        (best_q_v1 - second_q_v1).max(0.0)
    } else {
        0.0
    };
    // Audit Loop 2 H3: compute `q_consequence` strictly over VISITED root edges (matching
    // `agents.rs`), never `v_mix`-padded unvisited actions that collapse DR as policy sharpens!
    let q_consequence = if visited_qs.len() >= 2 {
        visited_qs.sort_by(f32::total_cmp);
        let med_q = visited_qs[visited_qs.len() / 2];
        let top_q = *visited_qs.last().unwrap_or(&v_mix);
        (top_q - med_q).max(0.0)
    } else {
        0.0
    };

    // Search-backed root win probability: prefer best action's backed-up mean p_win blended with pwin_mix!
    let best_edge = &arena[0].edges[best_action_idx];
    let est_p_win = if best_edge.visits >= 2 {
        (0.75 * (best_edge.pwin_sum / best_edge.visits as f32) + 0.25 * pwin_mix).clamp(0.0, 1.0)
    } else {
        pwin_mix.clamp(0.0, 1.0)
    };

    SoloSearchOutcome {
        action: root_legal[best_action_idx],
        improved_policy,
        q_gap,
        q_consequence,
        est_p_win,
        root_prior_pwin: root_ev.val_pwin,
        root_val_z: root_ev.val_z,
        is_forced: false,
        input_feat: root_input,
        action_feats: root_actions,
    }
}

#[inline]
fn edge_completed_q(e: &ObsEdge, v_mix: f32) -> f32 {
    if e.visits > 0 {
        e.value_sum / e.visits as f32
    } else {
        v_mix
    }
}

fn compute_v_mix(root_v: f32, edges: &[ObsEdge]) -> f32 {
    let mut sum_n = 0.0f32;
    let mut sum_p = 0.0f32;
    let mut sum_pq = 0.0f32;
    for e in edges {
        if e.visits > 0 {
            let n = e.visits as f32;
            sum_n += n;
            sum_p += e.prior;
            sum_pq += e.prior * (e.value_sum / n);
        }
    }
    if sum_p > 1e-8 {
        (root_v + sum_n * (sum_pq / sum_p)) / (1.0 + sum_n)
    } else {
        root_v
    }
}

fn compute_pwin_mix(root_pwin: f32, edges: &[ObsEdge]) -> f32 {
    let mut sum_n = 0.0f32;
    let mut sum_p = 0.0f32;
    let mut sum_pw = 0.0f32;
    for e in edges {
        if e.visits > 0 {
            let n = e.visits as f32;
            sum_n += n;
            sum_p += e.prior;
            sum_pw += e.prior * (e.pwin_sum / n);
        }
    }
    if sum_p > 1e-8 {
        (root_pwin + sum_n * (sum_pw / sum_p)) / (1.0 + sum_n)
    } else {
        root_pwin
    }
}

#[allow(clippy::too_many_arguments)]
fn simulate_from_root_edge(
    root_state: &SoloState,
    root_ei: usize,
    net: &SoloFastNet,
    rule_cache: &SoloRuleCache,
    ws: &mut SoloFastWorkspace,
    c_puct: f32,
    oracle_perfect_info: bool,
    arena: &mut Vec<ObsNode>,
    cache: &mut HashMap<u128, SoloNetEval>,
    path: &mut Vec<(usize, usize)>,
    rng: &mut SplitMix64,
) {
    let mut det = root_state.clone();
    if !oracle_perfect_info {
        determinize_hidden_cards(&mut det, rng);
    }
    path.clear();

    let mut node_idx = 0usize;
    let mut chosen_ei = root_ei;
    let mut depth = 0usize;

    let (leaf_v, leaf_pwin) = loop {
        path.push((node_idx, chosen_ei));
        let act = arena[node_idx].edges[chosen_ei].action;
        if advance_forced_solo_child_mut(&mut det, act).is_err() {
            break (-1.0, 0.0);
        }
        depth += 1;

        if matches!(det.phase, SoloPhase::GameOver { .. }) {
            let (tv, _, tp) = terminal_mcts_value(&det);
            break (tv, tp);
        }

        let obs_key = active_obs_hash(&det);
        let existing_child = arena[node_idx].edges[chosen_ei]
            .children
            .iter()
            .find(|&&(k, _)| k == obs_key)
            .map(|&(_, idx)| idx);

        if let Some(child_idx) = existing_child {
            if depth >= 18 || arena[child_idx].edges.is_empty() {
                break (arena[child_idx].v_eval, arena[child_idx].pwin_eval);
            }
            node_idx = child_idx;
            let parent_visits = arena[node_idx].visits.max(1) as f32;
            let parent_sqrt = parent_visits.sqrt();
            let v_mean = arena[node_idx].v_sum / parent_visits;
            // Carbon High `[solo-v7b]` Point #4: cure interior `K = 64` board-scrambler optimism
            // (`Deviance`/`Creativity`/`Brawn`/`Logic` `ResolvePower` scattering 1-visit shallow
            // swaps before `Move`!): use steeper FPU reduction (`0.28`) and tighter `c_puct`
            // (`0.85`) when `k_int > 12` so visits deepen top 3..5 candidates through real `Move`!
            let visited_prior_sum: f32 = arena[node_idx]
                .edges
                .iter()
                .filter(|e| e.visits > 0)
                .map(|e| e.prior)
                .sum();
            let is_wide_int = arena[node_idx].edges.len() > 12;
            let fpu_scale = if is_wide_int { 0.28 } else { 0.14 };
            let int_c_puct = if is_wide_int { c_puct.min(0.85) } else { c_puct };
            let fpu = (v_mean - fpu_scale * visited_prior_sum.sqrt()).clamp(-1.0, 1.0);
            let mut best_ei = 0usize;
            let mut best_ucb = f32::NEG_INFINITY;
            for (ei, e) in arena[node_idx].edges.iter().enumerate() {
                let q = if e.visits > 0 {
                    e.value_sum / e.visits as f32
                } else {
                    fpu
                };
                let u = int_c_puct * e.prior * parent_sqrt / (1.0 + e.visits as f32);
                let sc = q + u;
                if sc > best_ucb {
                    best_ucb = sc;
                    best_ei = ei;
                }
            }
            chosen_ei = best_ei;
        } else {
            let legal = get_legal_actions(&det, MAX_CANDIDATE_ACTIONS);
            if legal.is_empty() {
                let (tv, _, tp) = terminal_mcts_value(&det);
                break (tv, tp);
            }
            let ev = eval_leaf_cached(net, rule_cache, ws, &det, obs_key, &legal, cache);
            let v = mcts_value_from_heads(ev.val_z, ev.val_pwin);
            let pw = ev.val_pwin;
            let edges = legal
                .into_iter()
                .zip(ev.priors)
                .map(|(action, prior)| ObsEdge {
                    action,
                    prior,
                    visits: 0,
                    value_sum: 0.0,
                    pwin_sum: 0.0,
                    children: Vec::new(),
                })
                .collect();
            let child_idx = arena.len();
            arena.push(ObsNode {
                v_eval: v,
                v_sum: v,
                pwin_eval: pw,
                visits: 1,
                edges,
            });
            arena[node_idx].edges[chosen_ei]
                .children
                .push((obs_key, child_idx));
            break (v, pw);
        }
    };

    for &(ni, ei) in path.iter() {
        arena[ni].visits += 1;
        arena[ni].v_sum += leaf_v;
        let e = &mut arena[ni].edges[ei];
        e.visits += 1;
        e.value_sum += leaf_v;
        e.pwin_sum += leaf_pwin;
    }
}
