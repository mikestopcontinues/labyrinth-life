use super::pathing::{
    bfs_best_seek_edges, pick_rival_steal_slot, relocate_marooned_rival, step_edge_toward,
};
use crate::board::{
    best_connected_explorer_on, flush_pending_wake_collapses, is_on_sightline, pick_vista_cw,
    step_sightline_hex,
};
use crate::cards::{draw_top, shares_any_power};
use crate::config::{RivalBoardMode, SoloArchetypeConfig};
use crate::types::{ArchetypeState, SoloDefeatReason, SoloOutcome, SoloPhase, SoloState};
use lablife_rules::graph::resolve_outer_neighbor;
use lablife_rules::types::HexCoord;

/// End-of-turn hook for On-Maze Rival (`Usurper's Court` & `Auditor's Spotlight`).
pub fn end_of_turn_on_maze_rival(state: &mut SoloState) -> bool {
    let SoloArchetypeConfig::UsurpersWake {
        rival_board_mode,
        auditor_spotlight,
        win_race_target,
        rival_race_target,
        net_target,
        ..
    } = state.config.archetype
    else {
        return false;
    };

    let exp_coord = state.explorer.pos.coord;
    let playmat = state.config.common.board.playmat_spec();
    let sanc = state.is_sanctuary_active();

    // Step 1: Full multi-hex disconnected island moat rescue (Audit Loop 5 [CRITICAL-1]).
    relocate_marooned_rival(state, exp_coord, playmat);

    let (frozen, embargoed, denied, edge_locked, cmd_moved, r_coord, r_edge, persona) =
        if let ArchetypeState::UsurpersWake(uw) = &state.mode
            && let Some(rp) = uw.rival_pawn
        {
            (
                uw.rival_frozen_this_turn,
                uw.rival_embargoed_this_turn,
                uw.denied_rival_this_turn,
                uw.rival_edge_locked_this_turn,
                uw.rival_command_moved_this_turn,
                rp.pos.coord,
                uw.rival_edge,
                uw.usurper_persona,
            )
        } else {
            return false;
        };

    // Step 2: Auditor Red-Handed Sightline Catch (`COMMAND` & `Obsessed Deny` skip Step 3/4 motion,
    // NEVER Step 2's Red-Handed Sightline Catch — only Sanctuary/Freeze/Embargo shields in-beam!).
    let mut caught_this_turn = false;
    if auditor_spotlight
        && !sanc
        && !frozen
        && !embargoed
        && is_on_sightline(&state.board, r_coord, r_edge, exp_coord, playmat).is_some()
    {
        let steal_slot = if let ArchetypeState::UsurpersWake(uw) = &state.mode {
            pick_rival_steal_slot(state, uw, None)
        } else {
            None
        };
        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
            if let Some(s) = steal_slot
                && let Some(stolen) = uw.slots[s].take()
            {
                uw.rival_claimed.push(stolen);
                uw.pending_refill[s] = true;
                uw.rival_steals += 1;
            }
            uw.spotlight_catches += 1;
            uw.rival_edge = match rival_board_mode {
                RivalBoardMode::ClockworkAdvance
                | RivalBoardMode::ClockworkAdvanceGapPause
                | RivalBoardMode::HexArrowSeekFast => {
                    pick_vista_cw(&state.board, r_coord, uw.rival_edge, playmat)
                }
                RivalBoardMode::OffBoardMarket
                | RivalBoardMode::HexArrowSeek
                | RivalBoardMode::ClockworkStep => (uw.rival_edge + 1) % 6,
            };
        }
        caught_this_turn = true;
    }

    // Step 3: Rival On-Maze Motion (skipped if frozen, spatially denied, commanded, or already caught).
    let mut rival_moved_to: Option<HexCoord> = None;
    if !caught_this_turn && !frozen && !denied && !cmd_moved {
        let do_clockwork_advance = |state: &mut SoloState| -> Option<HexCoord> {
            let (fwd, fwd_cont_e) = step_sightline_hex(r_coord, r_edge, playmat);
            let step_choice = if state.board.contains_key(&fwd) && fwd != exp_coord {
                Some((fwd_cont_e, fwd))
            } else if !edge_locked {
                (1..=6u8).map(|d| (r_edge + d) % 6).find_map(|e| {
                    let (c, cont_e) = step_sightline_hex(r_coord, e, playmat);
                    (state.board.contains_key(&c) && c != exp_coord).then_some((cont_e, c))
                })
            } else {
                None
            };
            if let Some((step_e, dest)) = step_choice
                && let Some(np) =
                    best_connected_explorer_on(&state.board, &state.cards, dest, playmat)
            {
                let (ahead, _) = resolve_outer_neighbor(dest, step_e, playmat);
                let next_e = if state.board.contains_key(&ahead) {
                    step_e
                } else {
                    pick_vista_cw(&state.board, dest, step_e, playmat)
                };
                if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                    uw.rival_pawn = Some(np);
                    uw.rival_edge = next_e;
                }
                flush_pending_wake_collapses(state);
                Some(dest)
            } else {
                if !edge_locked
                    && let ArchetypeState::UsurpersWake(uw) = &mut state.mode
                {
                    uw.rival_edge = pick_vista_cw(&state.board, r_coord, r_edge, playmat);
                }
                None
            }
        };

        match rival_board_mode {
            RivalBoardMode::OffBoardMarket => {}
            RivalBoardMode::ClockworkAdvance => {
                rival_moved_to = do_clockwork_advance(state);
            }
            RivalBoardMode::ClockworkAdvanceGapPause => {
                // Wave-4 R3 (`Wake` GapPause): facing an empty collapsed gap or rim spends this
                // turn rotating CW (`pick_vista_cw`) WITHOUT stepping; blocked by Explorer still steps CW!
                let (fwd, _) = resolve_outer_neighbor(r_coord, r_edge, playmat);
                if state.board.contains_key(&fwd) {
                    rival_moved_to = do_clockwork_advance(state);
                } else if !edge_locked
                    && let ArchetypeState::UsurpersWake(uw) = &mut state.mode
                {
                    uw.rival_edge = pick_vista_cw(&state.board, r_coord, r_edge, playmat);
                }
            }
            RivalBoardMode::HexArrowSeekFast => {
                let (obs_mask, all_mask) = if let ArchetypeState::UsurpersWake(uw) = &state.mode {
                    let mut om = 0u16;
                    let mut am = 0u16;
                    for cid in uw.slots.iter().flatten() {
                        let m = state.cards[(*cid as usize) - 1].power_mask();
                        am |= m;
                        if persona.is_some_and(|p| shares_any_power(&state.cards, *cid, p)) {
                            om |= m;
                        }
                    }
                    (om, am)
                } else {
                    (0, 0)
                };
                if edge_locked {
                    let (nc, cont_e) = step_sightline_hex(r_coord, r_edge, playmat);
                    if state.board.contains_key(&nc)
                        && nc != exp_coord
                        && let Some(np) =
                            best_connected_explorer_on(&state.board, &state.cards, nc, playmat)
                    {
                        let (ahead, _) = resolve_outer_neighbor(nc, cont_e, playmat);
                        let next_e = if state.board.contains_key(&ahead) {
                            cont_e
                        } else {
                            pick_vista_cw(&state.board, nc, cont_e, playmat)
                        };
                        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                            uw.rival_pawn = Some(np);
                            uw.rival_edge = next_e;
                        }
                        flush_pending_wake_collapses(state);
                        rival_moved_to = Some(nc);
                    }
                } else if let Some((_, desired_edge)) = bfs_best_seek_edges(
                    &state.board,
                    &state.cards,
                    r_coord,
                    exp_coord,
                    obs_mask,
                    r_edge,
                    playmat,
                )
                .or_else(|| {
                    bfs_best_seek_edges(
                        &state.board,
                        &state.cards,
                        r_coord,
                        exp_coord,
                        all_mask,
                        r_edge,
                        playmat,
                    )
                }) {
                    let (dest, cont_e) = step_sightline_hex(r_coord, desired_edge, playmat);
                    if state.board.contains_key(&dest)
                        && dest != exp_coord
                        && let Some(np) =
                            best_connected_explorer_on(&state.board, &state.cards, dest, playmat)
                    {
                        let (ahead, _) = resolve_outer_neighbor(dest, cont_e, playmat);
                        let next_e = if state.board.contains_key(&ahead) {
                            cont_e
                        } else {
                            pick_vista_cw(&state.board, dest, cont_e, playmat)
                        };
                        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                            uw.rival_pawn = Some(np);
                            uw.rival_edge = next_e;
                        }
                        flush_pending_wake_collapses(state);
                        rival_moved_to = Some(dest);
                    }
                } else {
                    rival_moved_to = do_clockwork_advance(state);
                }
            }
            RivalBoardMode::ClockworkStep => {
                let (nc, cont_e) = step_sightline_hex(r_coord, r_edge, playmat);
                if state.board.contains_key(&nc)
                    && nc != exp_coord
                    && let Some(np) =
                        best_connected_explorer_on(&state.board, &state.cards, nc, playmat)
                {
                    if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                        uw.rival_pawn = Some(np);
                        uw.rival_edge = cont_e;
                    }
                    flush_pending_wake_collapses(state);
                    rival_moved_to = Some(nc);
                } else if !edge_locked {
                    let next_e = (1..=6u8)
                        .map(|d| (r_edge + d) % 6)
                        .find(|&e| {
                            let (c, _) = resolve_outer_neighbor(r_coord, e, playmat);
                            state.board.contains_key(&c) && c != exp_coord
                        })
                        .unwrap_or((r_edge + 1) % 6);
                    if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                        uw.rival_edge = next_e;
                    }
                }
            }
            RivalBoardMode::HexArrowSeek => {
                // BFS shortest occupied-hex path to nearest Obsessed Contract tile (fallback any open Contract).
                let (obs_mask, all_mask) = if let ArchetypeState::UsurpersWake(uw) = &state.mode {
                    let mut om = 0u16;
                    let mut am = 0u16;
                    for cid in uw.slots.iter().flatten() {
                        let m = state.cards[(*cid as usize) - 1].power_mask();
                        am |= m;
                        if persona.is_some_and(|p| shares_any_power(&state.cards, *cid, p)) {
                            om |= m;
                        }
                    }
                    (om, am)
                } else {
                    (0, 0)
                };

                if edge_locked {
                    // CHARM locked Rival's arrow: must attempt to step straight along r_edge!
                    let (nc, cont_e) = step_sightline_hex(r_coord, r_edge, playmat);
                    if state.board.contains_key(&nc)
                        && nc != exp_coord
                        && let Some(np) =
                            best_connected_explorer_on(&state.board, &state.cards, nc, playmat)
                    {
                        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                            uw.rival_pawn = Some(np);
                            uw.rival_edge = cont_e;
                        }
                        flush_pending_wake_collapses(state);
                        rival_moved_to = Some(nc);
                    }
                } else if let Some((opt_mask, desired_edge)) = bfs_best_seek_edges(
                    &state.board,
                    &state.cards,
                    r_coord,
                    exp_coord,
                    obs_mask,
                    r_edge,
                    playmat,
                )
                .or_else(|| {
                    bfs_best_seek_edges(
                        &state.board,
                        &state.cards,
                        r_coord,
                        exp_coord,
                        all_mask,
                        r_edge,
                        playmat,
                    )
                }) {
                    if (opt_mask & (1u8 << r_edge)) != 0 {
                        let (fwd, cont_e) = step_sightline_hex(r_coord, r_edge, playmat);
                        if let Some(np) =
                            best_connected_explorer_on(&state.board, &state.cards, fwd, playmat)
                        {
                            if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                                uw.rival_pawn = Some(np);
                                uw.rival_edge = cont_e;
                            }
                            flush_pending_wake_collapses(state);
                            rival_moved_to = Some(fwd);
                        }
                    } else {
                        // Rotate 60° toward shortest occupied-hex detour; turning consumes full turn!
                        let next_e = step_edge_toward(r_edge, desired_edge);
                        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                            uw.rival_edge = next_e;
                        }
                    }
                } else {
                    // No reachable matching tile right now: fall back cleanly to ClockworkStep!
                    let (nc, cont_e) = step_sightline_hex(r_coord, r_edge, playmat);
                    if state.board.contains_key(&nc)
                        && nc != exp_coord
                        && let Some(np) =
                            best_connected_explorer_on(&state.board, &state.cards, nc, playmat)
                    {
                        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                            uw.rival_pawn = Some(np);
                            uw.rival_edge = cont_e;
                        }
                        flush_pending_wake_collapses(state);
                        rival_moved_to = Some(nc);
                    } else {
                        let next_e = (1..=6u8)
                            .map(|d| (r_edge + d) % 6)
                            .find(|&e| {
                                let (c, _) = resolve_outer_neighbor(r_coord, e, playmat);
                                state.board.contains_key(&c) && c != exp_coord
                            })
                            .unwrap_or((r_edge + 1) % 6);
                        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                            uw.rival_edge = next_e;
                        }
                    }
                }
            }
        }
    }

    // Step 4: On-Arrival Contract Steal (when Rival stepped onto a hex matching an open Contract).
    if let Some(landed_coord) = rival_moved_to
        && !caught_this_turn
        && !sanc
        && !frozen
        && !embargoed
        && !denied
        && let Some(placed) = state.board.get(&landed_coord)
    {
        let h_mask = state.cards[(placed.card_id as usize) - 1].power_mask();
        let steal_slot = if let ArchetypeState::UsurpersWake(uw) = &state.mode {
            pick_rival_steal_slot(state, uw, Some(h_mask))
        } else {
            None
        };
        if let Some(s) = steal_slot
            && let ArchetypeState::UsurpersWake(uw) = &mut state.mode
            && let Some(stolen) = uw.slots[s].take()
        {
            uw.rival_claimed.push(stolen);
            uw.pending_refill[s] = true;
            uw.rival_steals += 1;
        }
    }

    // Step 5: Collect refill list, reset turn flags, and check Rival race defeat!
    let riv_target = rival_race_target.or(win_race_target);
    let mut need_refill_slots = Vec::new();
    let rival_won = if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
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
        uw.rival_edge_locked_this_turn = false;
        uw.rival_command_moved_this_turn = false;
        uw.rival_stunned = false;
        uw.rival_stunned_pending = false;
        uw.denied_rival_this_turn = false;
        riv_target.is_some_and(|rt| uw.rival_claimed.len() >= rt as usize)
    } else {
        false
    };

    if rival_won {
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Defeat(SoloDefeatReason::RivalBeatTarget),
        };
        return true;
    }

    // Step 6: Refill open Contract slots from draw_pile.
    let mut deck_out = false;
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
        let outcome = if win_race_target.is_some() {
            SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted)
        } else if let ArchetypeState::UsurpersWake(uw) = &state.mode {
            let net = uw.player_claimed.len() as i16 - uw.hazard_debt;
            if net > uw.rival_claimed.len() as i16 && net >= net_target {
                SoloOutcome::Victory
            } else {
                SoloOutcome::Defeat(SoloDefeatReason::RivalBeatTarget)
            }
        } else {
            SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted)
        };
        state.phase = SoloPhase::GameOver { outcome };
        return true;
    }
    false
}
