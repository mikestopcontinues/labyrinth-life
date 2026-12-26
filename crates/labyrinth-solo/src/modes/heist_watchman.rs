use crate::board::{
    best_connected_explorer_on, connected_occupied_component, discard_hex_with_stack,
    is_on_sightline, occupied_or_pinned_coords, pick_vista_cw,
};
use crate::cards::{draw_top, shares_any_power};
use crate::config::{ErosionRule, SoloArchetypeConfig};
use crate::modes::record_scored_coord;
use crate::types::{
    ArchetypeState, NoHonorState, SoloAction, SoloActor, SoloDefeatReason, SoloOutcome, SoloPhase,
    SoloState,
};
use labyrinth_rules::hex::{hex_distance, neighbor_coord, ALL_EDGES};
use labyrinth_rules::types::{BoardMap, CardDef, CardId, ExplorerState, HexCoord, PlaymatSpec};

/// Triangular push-your-luck Satchel cash-out table (`1 -> +1, 2 -> +3, 3+ -> +6`).
#[inline]
pub const fn satchel_cashout_points(haul_len: usize) -> u8 {
    match haul_len {
        0 => 0,
        1 => 1,
        2 => 3,
        _ => 6,
    }
}

/// Sets up Wave-4 Wildcard A (**Double-Cross Heist** — `HeistSubMode::WatchmanSpotlight`):
/// - Explorer begins at pinned Escape Hatch `(0,0)`.
/// - Watchman pawn begins on opposite ring hex `(0,1)` (`edge 3`) facing `edge 1` (so Turn 0
///   never starts inside the Spotlight beam!).
/// - Deals 3 face-up Vault cards into `vault_slots` (zero Lives, zero Escape tokens, zero Persona).
pub fn setup_heist_watchman(
    board: &BoardMap,
    cards: &[CardDef],
    playmat: Option<PlaymatSpec>,
    pool: &mut Vec<CardId>,
    default_explorer: ExplorerState,
) -> Result<(ExplorerState, NoHonorState), String> {
    let mut vault_slots = Vec::with_capacity(3);
    for _ in 0..3 {
        if pool.is_empty() {
            return Err("shuffled playable pool exhausted during WatchmanSpotlight setup".into());
        }
        vault_slots.push(Some(pool.remove(0)));
    }
    let watchman_coord = neighbor_coord(HexCoord::ORIGIN, 3);
    let watchman = best_connected_explorer_on(board, cards, watchman_coord, playmat)
        .unwrap_or(default_explorer);

    Ok((
        default_explorer,
        NoHonorState {
            goal: None,
            haul: Vec::new(),
            bank: Vec::new(),
            delve: 0,
            bank_points: 0,
            escapes_remaining: 0,
            lives: 0,
            cased_this_turn: false,
            escaped_this_turn: false,
            concealed_power: None,
            busts: 0,
            max_haul_seen: 0,
            cash_out_sizes: Vec::new(),
            vault_slots,
            watchman: Some(watchman),
            watchman_edge: 1,
            watchman_locked_this_turn: false,
            watchman_command_moved_this_turn: false,
            watchman_confiscations: 0,
            stashed_this_turn: false,
        },
    ))
}

/// Cashes out the player's current Satchel (`haul`) into `bank_points` (`1 -> +1, 2 -> +3, 3+ -> +6`),
/// discarding the Satchel cards cleanly to `discard_pile` (exact 120-card conservation!).
/// If `respawn_origin == true` (Void-leap cashout), respawns Explorer at `(0,0)`.
/// Returns `true` iff `bank_points >= bank_target` (`GameOver::Victory`).
pub fn cashout_heist_watchman(state: &mut SoloState, respawn_origin: bool) -> bool {
    let SoloArchetypeConfig::NoHonorAmongThieves { bank_target, .. } = state.config.archetype
    else {
        return false;
    };
    let playmat = state.config.common.board.playmat_spec();
    let (pts, drained, won) = if let ArchetypeState::NoHonor(nh) = &mut state.mode {
        if nh.haul.is_empty() {
            return false;
        }
        let n = nh.haul.len();
        let pts = satchel_cashout_points(n);
        nh.cash_out_sizes.push(n as u8);
        nh.bank_points = nh.bank_points.saturating_add(pts);
        nh.escaped_this_turn = true;
        let drained: Vec<CardId> = std::mem::take(&mut nh.haul);
        (pts, drained, nh.bank_points >= bank_target)
    } else {
        return false;
    };

    state.discard_pile.extend(drained);
    state.turn_score_gained += i16::from(pts);
    state.telemetry.made_progress_this_turn = true;
    if won {
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        };
        return true;
    }
    if respawn_origin
        && let Some(exp) =
            best_connected_explorer_on(&state.board, &state.cards, HexCoord::ORIGIN, playmat)
    {
        if let Some(tc) = state.primary_triggered_hex.take()
            && tc != HexCoord::ORIGIN
            && !occupied_or_pinned_coords(state).contains(&tc)
        {
            discard_hex_with_stack(state, tc);
        }
        state.explorer = exp;
    }
    false
}

/// Evaluates hex entry for Wave-4 Wildcard A (**Double-Cross Heist**):
/// - Ignores `SoloActor::Rival` (Watchman).
/// - Entering `(0,0)` (*Escape Hatch*) with `haul.len() >= 1` cashes out Satchel immediately!
/// - Entering a hex matching an open Vault card stashes it into `haul` (max 1 stash/turn).
///   If the newly stashed card shares ANY Power with a card already in `haul`, **Bust!** —
///   discard the entire Satchel to `discard_pile` (zero Lives lost!).
pub fn on_hex_entered_heist_watchman(
    state: &mut SoloState,
    actor: SoloActor,
    coord: HexCoord,
    card_mask: u16,
) -> bool {
    if actor != SoloActor::Primary {
        return false;
    }
    if coord == HexCoord::ORIGIN {
        let has_haul = matches!(&state.mode, ArchetypeState::NoHonor(nh) if !nh.haul.is_empty());
        if has_haul {
            cashout_heist_watchman(state, false);
            return false;
        }
    }
    if state.turn_scored_coords.contains(&(actor, coord)) {
        return false;
    }

    // Choose best matching open Vault card: prefer disjoint (non-busting) over busting!
    let chosen = if let ArchetypeState::NoHonor(nh) = &state.mode {
        if nh.stashed_this_turn {
            return false;
        }
        let haul_mask = nh
            .haul
            .iter()
            .fold(0u16, |acc, &c| acc | state.cards[(c as usize) - 1].power_mask());
        let mut best: Option<((u8, i32), usize)> = None;
        for (i, slot) in nh.vault_slots.iter().enumerate() {
            let Some(cid) = *slot else {
                continue;
            };
            let cm = state.cards[(cid as usize) - 1].power_mask();
            if (card_mask & cm) == 0 {
                continue;
            }
            let safe = u8::from((cm & haul_mask) == 0);
            let key = (safe, -(i as i32));
            if best.is_none_or(|(bk, _)| key > bk) {
                best = Some((key, i));
            }
        }
        best.map(|(_, idx)| idx)
    } else {
        None
    };

    let Some(slot_idx) = chosen else {
        return false;
    };

    let mut busted_cards: Vec<CardId> = Vec::new();
    if let ArchetypeState::NoHonor(nh) = &mut state.mode
        && let Some(vault_cid) = nh.vault_slots[slot_idx].take()
    {
        let collides = nh
            .haul
            .iter()
            .any(|&h| shares_any_power(&state.cards, h, vault_cid));
        nh.stashed_this_turn = true;
        if collides {
            busted_cards.append(&mut nh.haul);
            busted_cards.push(vault_cid);
            nh.busts += 1;
        } else {
            nh.haul.push(vault_cid);
            nh.max_haul_seen = nh.max_haul_seen.max(nh.haul.len() as u8);
        }
    }

    if !busted_cards.is_empty() {
        state.discard_pile.extend(busted_cards);
    }
    state.turn_scored_coords.push((actor, coord));
    record_scored_coord(state, coord);
    state.config.common.erosion == ErosionRule::WakeCollapse
}

/// End-of-turn hook for **Double-Cross Heist** (`WatchmanSpotlight`):
/// 1. Refill any empty `vault_slots` from `draw_pile` (`DeckExhausted` if empty).
/// 2. **Spotlight Confiscation:** If Explorer ends turn inside Watchman's unbroken straight
///    Sightline while carrying Loot (`!haul.is_empty()`) and `!sanctuary`, discard `haul` to
///    `discard_pile` and turn Watchman CW (`pick_vista_cw`).
/// 3. **Zero-BFS Clockwork Advance:** Otherwise (unless Sanctuary, `CHARM`-locked, or `COMMAND`-moved),
///    Watchman steps 1 occupied hex forward (turning CW to first open occupied hex if blocked and
///    not locked; re-aiming CW via `pick_vista_cw` if now facing empty table).
pub fn end_of_turn_heist_watchman(state: &mut SoloState) -> bool {
    let playmat = state.config.common.board.playmat_spec();
    let exp_coord = state.explorer.pos.coord;
    let sanc = state.is_sanctuary_active();

    // 0. Multi-hex `WakeCollapse` island moat rescue (Audit Loop 7 `[CRITICAL-3]`):
    // whenever `WakeCollapse` maroons Watchman on a component disconnected from Explorer,
    // relocate Watchman to the closest hex (`dist >= 2`, fallback farthest) in Explorer's component!
    let (exp_comp, exp_comp_len) = connected_occupied_component(&state.board, exp_coord);
    let comp_slice = &exp_comp[..exp_comp_len];
    let needs_moat_rescue = matches!(
        &state.mode,
        ArchetypeState::NoHonor(nh) if nh.watchman.is_some_and(|w| !comp_slice.contains(&w.pos.coord))
    );
    if needs_moat_rescue {
        let mut best_ge: Option<((i16, i16, i16), HexCoord)> = None;
        let mut best_far: Option<((i16, i16, i16), HexCoord)> = None;
        for &c in comp_slice {
            if c == exp_coord {
                continue;
            }
            let d = hex_distance(c, exp_coord);
            if d >= 2 {
                let k = (d, c.q, c.r);
                if best_ge.is_none_or(|(bk, _)| k < bk) {
                    best_ge = Some((k, c));
                }
            }
            let fk = (-d, c.q, c.r);
            if best_far.is_none_or(|(bk, _)| fk < bk) {
                best_far = Some((fk, c));
            }
        }
        if let Some((_, tc)) = best_ge.or(best_far)
            && let Some(np) = best_connected_explorer_on(&state.board, &state.cards, tc, playmat)
            && let ArchetypeState::NoHonor(nh) = &mut state.mode
        {
            nh.watchman = Some(np);
            nh.watchman_edge = pick_vista_cw(&state.board, tc, nh.watchman_edge);
        }
    }

    let (empty_slots, locked, cmd_moved, w_coord, w_edge, has_haul) =
        if let ArchetypeState::NoHonor(nh) = &mut state.mode {
            let mut empty = Vec::with_capacity(nh.vault_slots.len());
            for (i, s) in nh.vault_slots.iter().enumerate() {
                if s.is_none() {
                    empty.push(i);
                }
            }
            let locked = nh.watchman_locked_this_turn;
            let cmd_moved = nh.watchman_command_moved_this_turn;
            nh.watchman_locked_this_turn = false;
            nh.watchman_command_moved_this_turn = false;
            nh.stashed_this_turn = false;
            nh.escaped_this_turn = false;
            let wc = nh.watchman.map_or(HexCoord::ORIGIN, |w| w.pos.coord);
            (empty, locked, cmd_moved, wc, nh.watchman_edge, !nh.haul.is_empty())
        } else {
            return false;
        };

    // 1. Refill empty Vault slots from `draw_pile`.
    for idx in empty_slots {
        if let Some(c) = draw_top(state) {
            if let ArchetypeState::NoHonor(nh) = &mut state.mode {
                nh.vault_slots[idx] = Some(c);
            }
        } else {
            state.phase = SoloPhase::GameOver {
                outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
            };
            return true;
        }
    }

    // 2. Spotlight Confiscation (strictly when carrying Loot & not shielded by Sanctuary!).
    let mut confiscated = false;
    if has_haul
        && !sanc
        && is_on_sightline(&state.board, w_coord, w_edge, exp_coord).is_some()
    {
        let mut dropped = Vec::new();
        if let ArchetypeState::NoHonor(nh) = &mut state.mode {
            dropped.append(&mut nh.haul);
            nh.watchman_confiscations += 1;
            nh.watchman_edge = pick_vista_cw(&state.board, w_coord, nh.watchman_edge);
        }
        state.discard_pile.extend(dropped);
        confiscated = true;
    }

    // 3. Zero-BFS Clockwork Advance.
    if !confiscated && !sanc && !cmd_moved {
        let fwd = neighbor_coord(w_coord, w_edge);
        let step_choice = if state.board.contains_key(&fwd) && fwd != exp_coord {
            Some((w_edge, fwd))
        } else if !locked {
            (1..=5u8).map(|d| (w_edge + d) % 6).find_map(|e| {
                let c = neighbor_coord(w_coord, e);
                (state.board.contains_key(&c) && c != exp_coord).then_some((e, c))
            })
        } else {
            None
        };
        if let Some((step_e, dest)) = step_choice
            && let Some(np) = best_connected_explorer_on(&state.board, &state.cards, dest, playmat)
        {
            let next_e = if state.board.contains_key(&neighbor_coord(dest, step_e)) {
                step_e
            } else {
                pick_vista_cw(&state.board, dest, step_e)
            };
            if let ArchetypeState::NoHonor(nh) = &mut state.mode {
                nh.watchman = Some(np);
                nh.watchman_edge = next_e;
            }
        } else if !locked
            && let ArchetypeState::NoHonor(nh) = &mut state.mode
        {
            nh.watchman_edge = pick_vista_cw(&state.board, w_coord, w_edge);
        }
    }
    false
}

/// Verbatim `CHARM` on Watchman: rotate Spotlight arrow to any of the other 5 edges (locks for turn).
pub fn push_charm_heist_watchman(state: &SoloState, out: &mut Vec<SoloAction>) {
    if let ArchetypeState::NoHonor(nh) = &state.mode
        && nh.watchman.is_some()
    {
        for edge in ALL_EDGES {
            if edge != nh.watchman_edge {
                out.push(SoloAction::PowerCharmHunterDir {
                    hunter_idx: 0,
                    edge,
                });
            }
        }
    }
}

/// Verbatim `COMMAND` on Watchman: shove Watchman up to 5 maze steps along printed paths.
pub fn push_command_heist_watchman(out: &mut Vec<SoloAction>) {
    out.push(SoloAction::PowerCommandPawn {
        target: SoloActor::Rival,
    });
}

/// `PHILOSOPHY` on `WatchmanSpotlight`: swap any hand card with any open Vault slot.
pub fn push_philosophy_heist_watchman(state: &SoloState, out: &mut Vec<SoloAction>) {
    if let ArchetypeState::NoHonor(nh) = &state.mode {
        for (s, slot) in nh.vault_slots.iter().enumerate() {
            if slot.is_some() {
                for &hc in &state.hand {
                    out.push(SoloAction::PowerPhilosophy {
                        hand_card_id: hc,
                        slot: s as u8,
                    });
                }
            }
        }
    }
}
