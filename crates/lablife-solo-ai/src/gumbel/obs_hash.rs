use lablife_core::{FNV1A_64_OFFSET, fnv1a_64_mix};
use lablife_rules::types::{ExplorerState, HexCoord};
use lablife_solo::types::{AfterSoloMove, ArchetypeState, MoveKind, SoloActor, SoloPhase, SoloState};

#[inline]
fn mix_coord(h: u64, c: HexCoord) -> u64 {
    fnv1a_64_mix(h, (u64::from(c.q as u16) << 16) | u64::from(c.r as u16))
}

/// Framed optional coordinate hash (`solo-v7` Bug #4 fix): prevents `(Some(C), None)` from
/// aliasing with `(None, Some(C))` on consecutive optional fields!
#[inline]
fn mix_opt_coord(h: u64, opt: Option<HexCoord>) -> u64 {
    match opt {
        Some(c) => mix_coord(fnv1a_64_mix(h, 1), c),
        None => fnv1a_64_mix(h, 0),
    }
}

#[inline]
fn mix_explorer(mut h: u64, e: ExplorerState) -> u64 {
    h = mix_coord(h, e.pos.coord);
    fnv1a_64_mix(
        h,
        u64::from(e.pos.world_edge)
            | ((e.pos.portal as u64) << 4)
            | ((e.facing as u64) << 8),
    )
}

#[inline]
const fn actor_tag(a: SoloActor) -> u64 {
    match a {
        SoloActor::Primary => 1,
        SoloActor::Partner => 2,
        SoloActor::Hunter(i) => 3 + i as u64,
        SoloActor::Rival => 11,
        SoloActor::Patron => 12,
    }
}

#[inline]
const fn after_tag(after: AfterSoloMove) -> u64 {
    match after {
        AfterSoloMove::PlayCard => 1,
        AfterSoloMove::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
        } => {
            2 | ((played_card_id as u64) << 8)
                | ((is_greed_bonus as u64) << 24)
                | ((greed_depth as u64) << 28)
        }
        AfterSoloMove::FinishPower {
            is_greed_bonus,
            greed_depth,
        } => 3 | ((is_greed_bonus as u64) << 8) | ((greed_depth as u64) << 12),
        AfterSoloMove::SecondExplorerMove {
            actor,
            steps,
            then_play_card,
        } => {
            4 | (actor_tag(actor) << 8)
                | ((steps as u64) << 12)
                | ((then_play_card as u64) << 16)
        }
        AfterSoloMove::EndTurn => 5,
    }
}

#[inline]
const fn kind_tag(kind: MoveKind) -> u64 {
    match kind {
        MoveKind::Normal => 1,
        MoveKind::Gusto => 2,
        MoveKind::Command { ignore_hazards } => 3 | ((ignore_hazards as u64) << 4),
        MoveKind::CursedMarch => 4,
    }
}

/// Fast `u64` observation hash keying child nodes under stochastic hidden draws.
/// Captures ALL observable game state (explorer/partner/hunter positions, board size,
/// `last_placed_coord`, `crossroads_cards`, `hand`, peeked deck prefix, `greed_depth`,
/// and all mode scalars/markers) while deliberately EXCLUDING `discard_pile` and unseen deck
/// permutations so deterministic transitions stay merged and `[Safe, Bust]` never aliases!
pub fn active_obs_hash(state: &SoloState) -> u64 {
    let mut h = FNV1A_64_OFFSET;
    let phase_tag: u64 = match state.phase {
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
            h = fnv1a_64_mix(h, after_tag(after));
            6 | (u64::from(steps_remaining) << 8)
                | (actor_tag(actor) << 16)
                | (kind_tag(kind) << 24)
                | (u64::from(hit_hazard_this_move) << 32)
                | (u64::from(entered_other_hex_this_move) << 33)
        }
        SoloPhase::ChooseSwapGoal { actor, after } => {
            h = fnv1a_64_mix(h, after_tag(after));
            7 | (actor_tag(actor) << 8)
        }
        SoloPhase::ChooseLuckDiscard {
            discard_remaining,
            is_greed_bonus,
            greed_depth,
        } => {
            8 | (u64::from(discard_remaining) << 8)
                | (u64::from(is_greed_bonus) << 16)
                | (u64::from(greed_depth) << 20)
        }
        SoloPhase::GameOver { .. } => 12,
    };
    h = fnv1a_64_mix(h, phase_tag);
    h = fnv1a_64_mix(h, u64::from(state.turn));
    h = fnv1a_64_mix(h, state.remaining_clock() as u64);
    h = fnv1a_64_mix(h, state.draw_pile.len() as u64);
    h = fnv1a_64_mix(h, state.board.len() as u64);
    // Order-independent commutative board fingerprint (zero aliasing on divergent erosion/rotation!).
    let mut board_fp = 0u64;
    for placed in state.board.values() {
        let mut entry = mix_coord(0x9E37_79B9_7F4A_7C15, placed.coord);
        entry = fnv1a_64_mix(
            entry,
            u64::from(placed.card_id) | (u64::from(placed.rotation) << 16),
        );
        board_fp = board_fp.wrapping_add(entry);
    }
    h = fnv1a_64_mix(h, board_fp);
    h = fnv1a_64_mix(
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
    h = fnv1a_64_mix(
        h,
        (u64::from(state.telemetry.stall_rotary_move_phases) << 32)
            | u64::from(state.telemetry.total_move_phases),
    );
    h = mix_explorer(h, state.explorer);
    h = mix_opt_coord(h, state.last_placed_coord);
    h = mix_opt_coord(h, state.primary_triggered_hex);
    h = fnv1a_64_mix(h, state.pending_collapse_coords.len() as u64);
    for &c in &state.pending_collapse_coords {
        h = mix_coord(h, c);
    }
    h = mix_opt_coord(h, state.primary_last_idle_coord);
    h = mix_opt_coord(h, state.partner_last_idle_coord);
    h = fnv1a_64_mix(h, state.turn_scored_coords.len() as u64);
    for &(a, c) in &state.turn_scored_coords {
        h = fnv1a_64_mix(h, actor_tag(a));
        h = mix_coord(h, c);
    }
    h = fnv1a_64_mix(h, state.hand.len() as u64);
    for &c in &state.hand {
        h = fnv1a_64_mix(h, u64::from(c));
    }
    h = fnv1a_64_mix(h, state.crossroads_cards.len() as u64);
    for &c in &state.crossroads_cards {
        h = fnv1a_64_mix(h, u64::from(c));
    }
    let kt = state.known_top_deck_count.min(state.draw_pile.len());
    h = fnv1a_64_mix(h, kt as u64);
    for &c in &state.draw_pile[..kt] {
        h = fnv1a_64_mix(h, u64::from(c));
    }
    let kb = state
        .known_bottom_deck_count
        .min(state.draw_pile.len().saturating_sub(kt));
    h = fnv1a_64_mix(h, kb as u64);
    for &c in &state.draw_pile[state.draw_pile.len() - kb..] {
        h = fnv1a_64_mix(h, u64::from(c));
    }
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            h = mix_explorer(h, oy.partner);
            h = mix_opt_coord(h, oy.partner_triggered_hex);
            h = fnv1a_64_mix(h, u64::from(oy.goal_a.unwrap_or(0)));
            h = fnv1a_64_mix(h, u64::from(oy.goal_b.unwrap_or(0)));
            h = fnv1a_64_mix(h, u64::from(oy.mentor_persona.unwrap_or(0)));
            h = fnv1a_64_mix(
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
                    | (u64::from(oy.mentor_triggered_this_turn) << 29)
                    | (u64::from(oy.eye_contact_triggered_this_turn) << 30),
            );
        }
        ArchetypeState::ShadowHunt(sh) => {
            for (i, g) in sh.goals.iter().enumerate() {
                let hits = sh.goal_hits.get(i).copied().unwrap_or(0);
                h = fnv1a_64_mix(h, u64::from(g.unwrap_or(0)) | (u64::from(hits) << 16));
            }
            h = fnv1a_64_mix(h, u64::from(sh.stalker_persona.unwrap_or(0)));
            h = fnv1a_64_mix(
                h,
                u64::from(sh.points as u16)
                    | (u64::from(sh.torches) << 16)
                    | (u64::from(sh.wall_phase_parity) << 32)
                    | (u64::from(sh.dared_this_turn) << 33)
                    | (u64::from(sh.dared_bounty_this_turn) << 34)
                    | (u64::from(sh.banked_this_turn) << 35),
            );
            h = fnv1a_64_mix(h, sh.pending_dares.len() as u64);
            for pd in &sh.pending_dares {
                h = fnv1a_64_mix(
                    h,
                    u64::from(pd.slot_idx)
                        | (u64::from(pd.goal_id) << 8)
                        | (u64::from(pd.already_banked) << 24)
                        | (u64::from(pd.bounty_eligible) << 25),
                );
            }
            h = fnv1a_64_mix(h, sh.dare_bounty_paid_goals.len() as u64);
            for &gid in &sh.dare_bounty_paid_goals {
                h = fnv1a_64_mix(h, u64::from(gid));
            }
            for hunter in &sh.hunters {
                h = mix_explorer(h, hunter.pos);
                h = fnv1a_64_mix(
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
        ArchetypeState::UsurpersWake(uw) => {
            for (i, s) in uw.slots.iter().enumerate() {
                h = fnv1a_64_mix(
                    h,
                    u64::from(s.unwrap_or(0))
                        | (u64::from(uw.protected_this_turn[i]) << 16)
                        | (u64::from(uw.pending_refill[i]) << 17),
                );
            }
            h = fnv1a_64_mix(h, u64::from(uw.usurper_persona.unwrap_or(0)));
            h = fnv1a_64_mix(h, u64::from(uw.rival_claimed.last().copied().unwrap_or(0)));
            h = fnv1a_64_mix(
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
                h = fnv1a_64_mix(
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
                h = fnv1a_64_mix(h, u64::from(c.unwrap_or(0)));
            }
            h = fnv1a_64_mix(h, u64::from(pt.taste_persona.unwrap_or(0)));
            h = fnv1a_64_mix(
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
    }
    h
}

/// Fast pre-encode 128-bit leaf cache key combining `obs_key` with observable `discard_pile`
/// power histogram and `legal.len()`, skipping `encode_solo_state_and_actions_into` on cache hits!
#[inline]
pub(super) fn fast_leaf_cache_key_128(state: &SoloState, obs_key: u64, legal_len: usize) -> u128 {
    let mut power_cnts = [0u8; 16];
    for &cid in &state.discard_pile {
        for p in state.card(cid).powers {
            power_cnts[p.index()] = power_cnts[p.index()].saturating_add(1);
        }
    }
    let mut h2 = 0x9e37_79b9_7f4a_7c15u64;
    h2 = fnv1a_64_mix(h2, state.discard_pile.len() as u64);
    h2 = fnv1a_64_mix(h2, legal_len as u64);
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
    h2 = fnv1a_64_mix(h2, lo);
    h2 = fnv1a_64_mix(h2, hi);
    (u128::from(obs_key) << 64) | u128::from(h2)
}
