use crate::board::{best_connected_explorer_on, is_on_sightline, sightline_ray};
use crate::cards::{draw_top, shares_any_power};
use crate::config::{ErosionRule, RivalBoardMode, SoloArchetypeConfig, UsurperObsession};
use crate::modes::record_scored_coord;
use crate::types::{
    ArchetypeState, SoloAction, SoloActor, SoloDefeatReason, SoloOutcome, SoloPhase, SoloState,
    UsurpersWakeState,
};
use labyrinth_rules::hex::{hex_distance, neighbor_coord, ALL_EDGES};
use labyrinth_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, HexCoord, PlaymatSpec,
};

/// Sets up Wave-3 On-Maze Rival (`Usurper's Court` & `Auditor's Spotlight`):
/// Explorer begins at `(1,0)` (`edge 0`), Rival pawn begins opposite at `(-1,0)` (`edge 3`)
/// facing straight inward along `edge 0` across `(0,0)`.
pub fn setup_on_maze_rival(
    board: &BoardMap,
    cards: &[CardDef],
    playmat: Option<PlaymatSpec>,
    pool: &mut Vec<CardId>,
    market_width: u8,
    default_explorer: ExplorerState,
) -> Result<(ExplorerState, UsurpersWakeState), String> {
    let w = market_width as usize;
    let mut slots = Vec::with_capacity(w);
    for _ in 0..w {
        if pool.is_empty() {
            return Err("shuffled playable pool exhausted during OnMazeRival setup".into());
        }
        slots.push(Some(pool.remove(0)));
    }
    let exp_coord = neighbor_coord(HexCoord::ORIGIN, 0);
    let rival_coord = neighbor_coord(HexCoord::ORIGIN, 3);
    let explorer = best_connected_explorer_on(board, cards, exp_coord, playmat)
        .unwrap_or(default_explorer);
    let rival_pawn = best_connected_explorer_on(board, cards, rival_coord, playmat)
        .unwrap_or(default_explorer);

    Ok((
        explorer,
        UsurpersWakeState {
            slots,
            protected_this_turn: vec![false; w],
            pending_refill: vec![false; w],
            rival_slot: 0,
            rival_dir_right: true,
            player_claimed: Vec::new(),
            rival_claimed: Vec::new(),
            hazard_debt: 0,
            claims_this_turn: 0,
            rival_frozen_this_turn: false,
            rival_embargoed_this_turn: false,
            rival_steals: 0,
            rival_denials: 0,
            usurper_persona: None,
            rival_stunned: false,
            rival_stunned_pending: false,
            denied_rival_this_turn: false,
            lead_streak: 0,
            obsession_triggers: 0,
            ended_by_coup: false,
            rival_pawn: Some(rival_pawn),
            rival_edge: 0, // Points from (-1,0) across (0,0) toward (1,0)
            rival_edge_locked_this_turn: false,
            rival_command_moved_this_turn: false,
            score_points: 0,
            spotlight_heists: 0,
            spotlight_catches: 0,
        },
    ))
}

/// Evaluates hex entry for On-Maze Rival `UsurpersWake`.
/// Strictly ignores `SoloActor::Rival` so `COMMAND`-pushing Rival never claims for the player!
pub fn on_hex_entered_on_maze_rival(
    state: &mut SoloState,
    actor: SoloActor,
    coord: HexCoord,
    card_mask: u16,
) -> bool {
    if actor != SoloActor::Primary {
        return false;
    }
    let SoloArchetypeConfig::UsurpersWake {
        claim_cap_per_turn,
        obsession,
        auditor_spotlight,
        win_race_target,
        ..
    } = state.config.archetype
    else {
        return false;
    };
    if state.turn_scored_coords.contains(&(actor, coord)) {
        return false;
    }

    let (chosen_idx, claimed_cid, is_obsessed, in_spotlight, rival_contested) =
        if let ArchetypeState::UsurpersWake(uw) = &state.mode {
            if claim_cap_per_turn.is_some_and(|cap| uw.claims_this_turn >= cap) {
                return false;
            }
            let mut best: Option<((u8, i32), usize, CardId, bool)> = None;
            for (i, slot) in uw.slots.iter().enumerate() {
                if uw.protected_this_turn[i] {
                    continue;
                }
                let Some(cid) = *slot else {
                    continue;
                };
                if (card_mask & state.cards[(cid as usize) - 1].power_mask()) == 0 {
                    continue;
                }
                let obs = uw
                    .usurper_persona
                    .is_some_and(|p| shares_any_power(&state.cards, cid, p));
                let key = (u8::from(obs), -(i as i32));
                if best.is_none_or(|(bk, _, _, _)| key > bk) {
                    best = Some((key, i, cid, obs));
                }
            }
            let Some((_, idx, cid, obs)) = best else {
                return false;
            };
            let in_spot = auditor_spotlight
                && uw.rival_pawn.is_some_and(|rp| {
                    is_on_sightline(&state.board, rp.pos.coord, uw.rival_edge, coord).is_some()
                });
            // Audit Loop 5 [HIGH-3]: spatially gate Obsessed Deny so Rival is stunned ONLY when
            // actively contested (inside Spotlight for Auditor, or within dist <= 2 / Rival's
            // forward neighbor matching the claimed Contract for Usurper's Court)!
            let contested = uw.rival_pawn.is_some_and(|rp| {
                let fwd = neighbor_coord(rp.pos.coord, uw.rival_edge);
                let fwd_matches = state.board.get(&fwd).is_some_and(|p| {
                    (state.cards[(p.card_id as usize) - 1].power_mask()
                        & state.cards[(cid as usize) - 1].power_mask())
                        != 0
                });
                hex_distance(rp.pos.coord, coord) <= 2 || fwd_matches
            });
            (idx, cid, obs, in_spot, contested)
        } else {
            return false;
        };
    let _ = claimed_cid;

    let pts: i16 = if auditor_spotlight {
        if in_spotlight {
            (2 + i16::from(is_obsessed)).min(3)
        } else {
            1
        }
    } else {
        1
    };

    let won_race = if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
        if let Some(claimed) = uw.slots[chosen_idx].take() {
            uw.player_claimed.push(claimed);
        }
        uw.protected_this_turn[chosen_idx] = true;
        uw.pending_refill[chosen_idx] = true;
        uw.claims_this_turn += 1;
        uw.score_points += pts;
        if in_spotlight {
            uw.spotlight_heists += 1;
        }
        // Spatial, same-turn Obsessed Deny (zero cross-turn memory & NEVER shuts off Spotlight catch!):
        let deny_triggers = obsession == UsurperObsession::FixedRedirectDenyStun
            && is_obsessed
            && if auditor_spotlight {
                in_spotlight
            } else {
                rival_contested
            };
        if deny_triggers {
            uw.rival_denials += 1;
            uw.denied_rival_this_turn = true;
            uw.obsession_triggers += 1;
        }
        win_race_target.is_some_and(|wt| uw.score_points >= i16::from(wt))
    } else {
        false
    };

    state.turn_scored_coords.push((actor, coord));
    state.turn_score_gained += pts;
    record_scored_coord(state, coord);
    if won_race {
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        };
        return false;
    }
    state.config.common.erosion == ErosionRule::WakeCollapse
}

/// Zero-BFS CW corridor re-aim (Carbon High Wave-3.5 [CRITICAL-1]):
/// prefers the first *strictly rotated* CW edge (`1..=5`, never returning `cur_e`)
/// illuminating `>= 2` occupied tiles (interior corridor!), falling back to the first
/// CW occupied neighbor, then `(cur_e + 1) % 6`.
fn pick_vista_cw(board: &BoardMap, from: HexCoord, cur_e: EdgeIdx) -> EdgeIdx {
    (1..=5u8)
        .map(|d| (cur_e + d) % 6)
        .find(|&e| sightline_ray(board, from, e).0.len() >= 2)
        .or_else(|| {
            (1..=5u8)
                .map(|d| (cur_e + d) % 6)
                .find(|&e| board.contains_key(&neighbor_coord(from, e)))
        })
        .unwrap_or((cur_e + 1) % 6)
}

/// Computes shortest 60° rotation step from `curr` toward `desired` (ties -> CW).
#[inline]
fn step_edge_toward(curr: EdgeIdx, desired: EdgeIdx) -> EdgeIdx {
    let cw_dist = (desired + 6 - curr) % 6;
    if cw_dist == 0 {
        curr
    } else if cw_dist <= 3 {
        (curr + 1) % 6
    } else {
        (curr + 5) % 6
    }
}

/// Zero-alloc stack BFS computing Explorer's connected occupied-hex component on `board`.
fn connected_occupied_component(board: &BoardMap, start: HexCoord) -> ([HexCoord; 128], usize) {
    let mut comp = [HexCoord::ORIGIN; 128];
    if !board.contains_key(&start) {
        return (comp, 0);
    }
    comp[0] = start;
    let mut len = 1usize;
    let mut head = 0usize;
    while head < len {
        let cur = comp[head];
        head += 1;
        for e in ALL_EDGES {
            let nc = neighbor_coord(cur, e);
            if board.contains_key(&nc) && !comp[..len].contains(&nc) && len < comp.len() {
                comp[len] = nc;
                len += 1;
            }
        }
    }
    (comp, len)
}

/// Zero-alloc stack BFS over occupied board tiles from `origin` (blocking `exp_coord` on step 1)
/// returning `(first_step_edge_mask_achieving_min_dist, best_first_edge)` to the nearest tile
/// matching `target_mask` (Audit Loop 5 [CRITICAL-1]: eliminates infinite spin-in-place paralysis
/// around `WakeCollapse` holes and concave bays!).
fn bfs_best_seek_edges(
    board: &BoardMap,
    cards: &[CardDef],
    origin: HexCoord,
    exp_coord: HexCoord,
    target_mask: u16,
    prefer_edge: EdgeIdx,
) -> Option<(u8, EdgeIdx)> {
    if target_mask == 0 {
        return None;
    }
    let mut visited = [HexCoord::ORIGIN; 128];
    let mut first_edge_mask = [0u8; 128];
    let mut dists = [0u8; 128];
    visited[0] = origin;
    let mut len = 1usize;

    // Seed depth-1 occupied neighbors (excluding Explorer's hex).
    for e in ALL_EDGES {
        let nc = neighbor_coord(origin, e);
        if board.contains_key(&nc) && nc != exp_coord && len < visited.len() {
            visited[len] = nc;
            first_edge_mask[len] = 1u8 << e;
            dists[len] = 1;
            len += 1;
        }
    }
    let mut head = 1usize;

    let mut found_dist: Option<u8> = None;
    let mut optimal_edges = 0u8;

    while head < len {
        let cur = visited[head];
        let d = dists[head];
        let em = first_edge_mask[head];
        head += 1;

        if found_dist.is_some_and(|fd| d > fd) {
            break;
        }
        if let Some(placed) = board.get(&cur)
            && (cards[(placed.card_id as usize) - 1].power_mask() & target_mask) != 0
        {
            found_dist = Some(d);
            optimal_edges |= em;
            continue;
        }
        if found_dist.is_some() {
            continue;
        }
        for e in ALL_EDGES {
            let nc = neighbor_coord(cur, e);
            if !board.contains_key(&nc) || nc == origin {
                continue;
            }
            if let Some(pos) = visited[..len].iter().position(|&x| x == nc) {
                if dists[pos] == d + 1 {
                    first_edge_mask[pos] |= em;
                }
            } else if len < visited.len() {
                visited[len] = nc;
                first_edge_mask[len] = em;
                dists[len] = d + 1;
                len += 1;
            }
        }
    }

    if optimal_edges == 0 {
        return None;
    }
    // Pick optimal edge requiring fewest 60° turns from `prefer_edge` (ties -> CW).
    let best_edge = ALL_EDGES
        .iter()
        .copied()
        .filter(|&e| (optimal_edges & (1u8 << e)) != 0)
        .min_by_key(|&e| {
            let cw = (e + 6 - prefer_edge) % 6;
            let turns = cw.min(6 - cw);
            (turns, cw)
        })
        .unwrap_or(prefer_edge);
    Some((optimal_edges, best_edge))
}

/// Picks the open Contract slot matching `hex_card_mask` (or any open slot if `None`),
/// preferring Obsessed contracts first, ties leftmost.
fn pick_rival_steal_slot(
    state: &SoloState,
    uw: &UsurpersWakeState,
    hex_card_mask: Option<u16>,
) -> Option<usize> {
    let mut best: Option<((u8, i32), usize)> = None;
    for (i, slot) in uw.slots.iter().enumerate() {
        let Some(cid) = *slot else {
            continue;
        };
        if let Some(hm) = hex_card_mask
            && (hm & state.cards[(cid as usize) - 1].power_mask()) == 0
        {
            continue;
        }
        let obs = uw
            .usurper_persona
            .is_some_and(|p| shares_any_power(&state.cards, cid, p));
        let key = (u8::from(obs), -(i as i32));
        if best.is_none_or(|(bk, _)| key > bk) {
            best = Some((key, i));
        }
    }
    best.map(|(_, idx)| idx)
}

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
    // Whenever `WakeCollapse` maroons Rival on ANY component disconnected from Explorer,
    // relocate Rival to the closest hex (`dist >= 2`, fallback farthest) inside Explorer's component!
    let (exp_comp, exp_comp_len) = connected_occupied_component(&state.board, exp_coord);
    let comp_slice = &exp_comp[..exp_comp_len];
    let needs_moat_rescue = if let ArchetypeState::UsurpersWake(uw) = &state.mode
        && let Some(rp) = uw.rival_pawn
    {
        !comp_slice.contains(&rp.pos.coord)
    } else {
        false
    };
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
            && let ArchetypeState::UsurpersWake(uw) = &mut state.mode
        {
            uw.rival_pawn = Some(np);
        }
    }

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
        && is_on_sightline(&state.board, r_coord, r_edge, exp_coord).is_some()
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
                RivalBoardMode::ClockworkAdvance | RivalBoardMode::HexArrowSeekFast => {
                    pick_vista_cw(&state.board, r_coord, uw.rival_edge)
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
            let fwd = neighbor_coord(r_coord, r_edge);
            let step_choice = if state.board.contains_key(&fwd) && fwd != exp_coord {
                Some((r_edge, fwd))
            } else if !edge_locked {
                (1..=6u8).map(|d| (r_edge + d) % 6).find_map(|e| {
                    let c = neighbor_coord(r_coord, e);
                    (state.board.contains_key(&c) && c != exp_coord).then_some((e, c))
                })
            } else {
                None
            };
            if let Some((step_e, dest)) = step_choice
                && let Some(np) =
                    best_connected_explorer_on(&state.board, &state.cards, dest, playmat)
            {
                let next_e = if state.board.contains_key(&neighbor_coord(dest, step_e)) {
                    step_e
                } else {
                    pick_vista_cw(&state.board, dest, step_e)
                };
                if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                    uw.rival_pawn = Some(np);
                    uw.rival_edge = next_e;
                }
                Some(dest)
            } else {
                if !edge_locked
                    && let ArchetypeState::UsurpersWake(uw) = &mut state.mode
                {
                    uw.rival_edge = pick_vista_cw(&state.board, r_coord, r_edge);
                }
                None
            }
        };

        match rival_board_mode {
            RivalBoardMode::OffBoardMarket => {}
            RivalBoardMode::ClockworkAdvance => {
                rival_moved_to = do_clockwork_advance(state);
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
                    let nc = neighbor_coord(r_coord, r_edge);
                    if state.board.contains_key(&nc)
                        && nc != exp_coord
                        && let Some(np) =
                            best_connected_explorer_on(&state.board, &state.cards, nc, playmat)
                    {
                        let next_e = if state.board.contains_key(&neighbor_coord(nc, r_edge)) {
                            r_edge
                        } else {
                            pick_vista_cw(&state.board, nc, r_edge)
                        };
                        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                            uw.rival_pawn = Some(np);
                            uw.rival_edge = next_e;
                        }
                        rival_moved_to = Some(nc);
                    }
                } else if let Some((_, desired_edge)) = bfs_best_seek_edges(
                    &state.board,
                    &state.cards,
                    r_coord,
                    exp_coord,
                    obs_mask,
                    r_edge,
                )
                .or_else(|| {
                    bfs_best_seek_edges(
                        &state.board,
                        &state.cards,
                        r_coord,
                        exp_coord,
                        all_mask,
                        r_edge,
                    )
                }) {
                    let dest = neighbor_coord(r_coord, desired_edge);
                    if state.board.contains_key(&dest)
                        && dest != exp_coord
                        && let Some(np) =
                            best_connected_explorer_on(&state.board, &state.cards, dest, playmat)
                    {
                        let next_e = if state.board.contains_key(&neighbor_coord(dest, desired_edge))
                        {
                            desired_edge
                        } else {
                            pick_vista_cw(&state.board, dest, desired_edge)
                        };
                        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                            uw.rival_pawn = Some(np);
                            uw.rival_edge = next_e;
                        }
                        rival_moved_to = Some(dest);
                    }
                } else {
                    rival_moved_to = do_clockwork_advance(state);
                }
            }
            RivalBoardMode::ClockworkStep => {
                let nc = neighbor_coord(r_coord, r_edge);
                if state.board.contains_key(&nc)
                    && nc != exp_coord
                    && let Some(np) =
                        best_connected_explorer_on(&state.board, &state.cards, nc, playmat)
                {
                    if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                        uw.rival_pawn = Some(np);
                    }
                    rival_moved_to = Some(nc);
                } else if !edge_locked {
                    let next_e = (1..=6u8)
                        .map(|d| (r_edge + d) % 6)
                        .find(|&e| {
                            let c = neighbor_coord(r_coord, e);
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
                    let nc = neighbor_coord(r_coord, r_edge);
                    if state.board.contains_key(&nc)
                        && nc != exp_coord
                        && let Some(np) =
                            best_connected_explorer_on(&state.board, &state.cards, nc, playmat)
                    {
                        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                            uw.rival_pawn = Some(np);
                        }
                        rival_moved_to = Some(nc);
                    }
                } else if let Some((opt_mask, desired_edge)) = bfs_best_seek_edges(
                    &state.board,
                    &state.cards,
                    r_coord,
                    exp_coord,
                    obs_mask,
                    r_edge,
                )
                .or_else(|| {
                    bfs_best_seek_edges(
                        &state.board,
                        &state.cards,
                        r_coord,
                        exp_coord,
                        all_mask,
                        r_edge,
                    )
                }) {
                    if (opt_mask & (1u8 << r_edge)) != 0 {
                        let fwd = neighbor_coord(r_coord, r_edge);
                        if let Some(np) =
                            best_connected_explorer_on(&state.board, &state.cards, fwd, playmat)
                        {
                            if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                                uw.rival_pawn = Some(np);
                            }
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
                    let nc = neighbor_coord(r_coord, r_edge);
                    if state.board.contains_key(&nc)
                        && nc != exp_coord
                        && let Some(np) =
                            best_connected_explorer_on(&state.board, &state.cards, nc, playmat)
                    {
                        if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                            uw.rival_pawn = Some(np);
                        }
                        rival_moved_to = Some(nc);
                    } else {
                        let next_e = (1..=6u8)
                            .map(|d| (r_edge + d) % 6)
                            .find(|&e| {
                                let c = neighbor_coord(r_coord, e);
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

/// Verbatim `CHARM` on On-Maze Rival: rotate Rival's physical arrow to any other edge & lock turn.
pub fn push_charm_on_maze_rival(state: &SoloState, out: &mut Vec<SoloAction>) {
    if let ArchetypeState::UsurpersWake(uw) = &state.mode
        && uw.rival_pawn.is_some()
    {
        for edge in ALL_EDGES {
            if edge != uw.rival_edge {
                out.push(SoloAction::PowerCharmHunterDir {
                    hunter_idx: 0,
                    edge,
                });
            }
        }
    }
}

/// Verbatim `COMMAND` on On-Maze Rival: push Rival up to 5 maze steps along printed paths.
pub fn push_command_on_maze_rival(out: &mut Vec<SoloAction>) {
    out.push(SoloAction::PowerCommandPawn {
        target: SoloActor::Rival,
    });
}

/// `PHILOSOPHY` on On-Maze Rival: swap any hand card with any open Contract slot.
pub fn push_philosophy_on_maze_rival(state: &SoloState, out: &mut Vec<SoloAction>) {
    if let ArchetypeState::UsurpersWake(uw) = &state.mode {
        for (s, slot) in uw.slots.iter().enumerate() {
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
