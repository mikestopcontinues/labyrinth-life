use crate::board::{
    best_connected_explorer_on, explorer_sightline_edge, is_on_sightline, pick_vista_cw,
};
use crate::cards::{draw_top, shares_any_power};
use crate::config::{ErosionRule, PatronMotion, PatronScoring, SoloArchetypeConfig};
use crate::modes::record_scored_coord;
use crate::types::{
    ArchetypeState, PatronTourState, SoloAction, SoloActor, SoloDefeatReason, SoloOutcome,
    SoloPhase, SoloState,
};
use labyrinth_rules::hex::{neighbor_coord, ALL_EDGES};
use labyrinth_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, HexCoord, PlaymatSpec,
};

/// Sets up *The Grand Tour* (`PatronTour`):
/// Patron begins at `(0,0)` so all 6 flower edges illuminate occupied tiles on Turn 1;
/// Explorer begins on ring-1 `(1,0)` with Patron's camera lens initially aimed at edge `1`
/// (or `3` if `!starting_flower`) so Turn 0 does not start inside the beam.
pub fn setup_patron_tour(
    board: &BoardMap,
    cards: &[CardDef],
    playmat: Option<PlaymatSpec>,
    pool: &mut Vec<CardId>,
    open_commissions: u8,
    starting_flower: bool,
    default_explorer: ExplorerState,
) -> Result<(ExplorerState, PatronTourState), String> {
    let patron = best_connected_explorer_on(board, cards, HexCoord::ORIGIN, playmat)
        .unwrap_or(default_explorer);
    let exp_coord = neighbor_coord(HexCoord::ORIGIN, 0);
    let explorer = best_connected_explorer_on(board, cards, exp_coord, playmat)
        .unwrap_or(default_explorer);

    let mut commissions = Vec::with_capacity(open_commissions as usize);
    for _ in 0..open_commissions {
        if pool.is_empty() {
            return Err("shuffled playable pool exhausted during PatronTour setup".into());
        }
        commissions.push(Some(pool.remove(0)));
    }

    let initial_edge: EdgeIdx = if starting_flower { 1 } else { 3 };
    Ok((
        explorer,
        PatronTourState {
            patron,
            patron_edge: initial_edge,
            patron_locked_this_turn: false,
            patron_command_moved_this_turn: false,
            commissions,
            banked_commissions: Vec::new(),
            banked_this_turn: false,
            points: 0,
            taste_persona: None,
            vistas_scored: 0,
            dual_lens_scored: 0,
            taste_bonuses: 0,
            restless_burns: 0,
            diva_selfies: 0,
        },
    ))
}

struct CommissionPick {
    key: (i16, u8, u8, i32),
    idx: usize,
    total_pts: i16,
    is_dual: bool,
    is_taste: bool,
}

/// Scores a Sleepwalker (`ReverseLantern`) landing on `sleep_coord` if it lies inside
/// Explorer's unbroken straight Sightline (`+1` at `dist == 1`, `+2` at `dist >= 2`).
fn try_score_reverse_lantern_at(state: &mut SoloState, sleep_coord: HexCoord) -> bool {
    let SoloArchetypeConfig::PatronTour {
        target_points,
        scoring: PatronScoring::ReverseLantern,
        ..
    } = state.config.archetype
    else {
        return false;
    };
    let banked_already =
        matches!(&state.mode, ArchetypeState::PatronTour(pt) if pt.banked_this_turn);
    if banked_already {
        return false;
    }
    let lantern_edge = explorer_sightline_edge(state.explorer);
    let Some(dist) = is_on_sightline(
        &state.board,
        state.explorer.pos.coord,
        lantern_edge,
        sleep_coord,
    ) else {
        return false;
    };
    let Some(placed) = state.board.get(&sleep_coord) else {
        return false;
    };
    let card_mask = state.cards[(placed.card_id as usize) - 1].power_mask();
    let best_idx = if let ArchetypeState::PatronTour(pt) = &state.mode {
        pt.commissions.iter().enumerate().find_map(|(i, slot)| {
            slot.and_then(|cid| {
                ((card_mask & state.cards[(cid as usize) - 1].power_mask()) != 0).then_some(i)
            })
        })
    } else {
        None
    };
    let Some(idx) = best_idx else {
        return false;
    };
    let pts: i16 = if dist >= 2 { 2 } else { 1 };
    let reached_target = if let ArchetypeState::PatronTour(pt) = &mut state.mode {
        if let Some(cid) = pt.commissions[idx].take() {
            pt.banked_commissions.push(cid);
        }
        pt.banked_this_turn = true;
        pt.points += pts;
        if dist >= 2 {
            pt.vistas_scored += 1;
        }
        pt.points >= target_points
    } else {
        false
    };
    state.turn_score_gained += pts;
    record_scored_coord(state, sleep_coord);
    if reached_target {
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        };
        return true;
    }
    false
}

/// Evaluates hex entry for `PatronTour`.
/// Under normal modes, only `SoloActor::Primary` scores inside Patron's Sightline.
/// Under Wave-4 Wildcard B (`ReverseLantern`), only `SoloActor::Patron` (Sleepwalker) scores when
/// moved via `COMMAND` onto a hex inside Explorer's Lantern Sightline (and at end-of-turn step!).
pub fn on_hex_entered_patron_tour(
    state: &mut SoloState,
    actor: SoloActor,
    coord: HexCoord,
    card_mask: u16,
) -> bool {
    let SoloArchetypeConfig::PatronTour {
        target_points,
        motion,
        scoring,
        taste_bonus_pts,
        ..
    } = state.config.archetype
    else {
        return false;
    };
    if scoring == PatronScoring::ReverseLantern {
        if actor == SoloActor::Patron {
            let _ = try_score_reverse_lantern_at(state, coord);
        }
        return false;
    }
    if actor != SoloActor::Primary {
        return false;
    }
    if state.turn_scored_coords.contains(&(actor, coord)) {
        return false;
    }
    let (patron_coord, patron_edge, banked_this_turn, taste_persona) =
        if let ArchetypeState::PatronTour(pt) = &state.mode {
            (
                pt.patron.pos.coord,
                pt.patron_edge,
                pt.banked_this_turn,
                pt.taste_persona,
            )
        } else {
            return false;
        };
    if banked_this_turn {
        return false;
    }
    let Some(dist) = is_on_sightline(&state.board, patron_coord, patron_edge, coord) else {
        return false;
    };
    let patron_card_mask = state
        .board
        .get(&patron_coord)
        .map_or(0u16, |p| state.cards[(p.card_id as usize) - 1].power_mask());

    // Pick best matching open Commission maximizing (total_pts, is_dual_lens, is_taste, -slot_idx).
    let mut best: Option<CommissionPick> = None;
    if let ArchetypeState::PatronTour(pt) = &state.mode {
        for (i, slot) in pt.commissions.iter().enumerate() {
            let Some(cid) = *slot else {
                continue;
            };
            let c_mask = state.cards[(cid as usize) - 1].power_mask();
            if (card_mask & c_mask) == 0 {
                continue;
            }
            let is_dual = scoring == PatronScoring::DualLens
                && (patron_card_mask & c_mask) != 0
                && ((card_mask | patron_card_mask) & c_mask) == c_mask;
            let base_pts: i16 = match scoring {
                PatronScoring::StrictSightline | PatronScoring::ReverseLantern => {
                    if dist >= 2 { 2 } else { 1 }
                }
                PatronScoring::DualLens => {
                    if is_dual {
                        3
                    } else if dist >= 2 {
                        2
                    } else {
                        1
                    }
                }
                PatronScoring::DistanceScaled { cap } => i16::from(dist.min(cap).max(1)),
            };
            let is_taste =
                taste_persona.is_some_and(|tp| shares_any_power(&state.cards, cid, tp));
            let total_pts = base_pts + if is_taste { i16::from(taste_bonus_pts) } else { 0 };
            let key = (total_pts, u8::from(is_dual), u8::from(is_taste), -(i as i32));
            if best.as_ref().is_none_or(|b| key > b.key) {
                best = Some(CommissionPick {
                    key,
                    idx: i,
                    total_pts,
                    is_dual,
                    is_taste,
                });
            }
        }
    }

    let Some(CommissionPick {
        idx: best_idx,
        total_pts,
        is_dual,
        is_taste,
        ..
    }) = best
    else {
        return false;
    };

    let sanc_active = state.is_sanctuary_active();
    let reached_target = if let ArchetypeState::PatronTour(pt) = &mut state.mode {
        if let Some(cid) = pt.commissions[best_idx].take() {
            pt.banked_commissions.push(cid);
        }
        pt.banked_this_turn = true;
        pt.points += total_pts;
        if dist >= 2 {
            pt.vistas_scored += 1;
        }
        if is_dual {
            pt.dual_lens_scored += 1;
        }
        if is_taste {
            pt.taste_bonuses += 1;
        }
        // Audit Loop 5 [MEDIUM-1]: Sanctuary = "Hold Pose" also holds camera across 1 shot in TurnAwayOnScore!
        if motion == PatronMotion::TurnAwayOnScore && !sanc_active {
            pt.patron_edge = (pt.patron_edge + 3) % 6;
        }
        pt.points >= target_points
    } else {
        false
    };

    state.turn_scored_coords.push((actor, coord));
    state.turn_score_gained += total_pts;
    record_scored_coord(state, coord);
    if reached_target {
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        };
        return false;
    }
    state.config.common.erosion == ErosionRule::WakeCollapse
}

/// Zero-lives Restless Labyrinth penalty for `PatronTour`: burns `restless_burn_cards` top Solo Draw Deck cards.
pub fn on_restless_patron_tour(state: &mut SoloState) {
    let burn_n = if let SoloArchetypeConfig::PatronTour {
        restless_burn_cards,
        ..
    } = state.config.archetype
    {
        restless_burn_cards
    } else {
        1
    };
    for _ in 0..burn_n {
        if let Some(c) = draw_top(state) {
            state.discard_pile.push(c);
            if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                pt.restless_burns += 1;
            }
        } else {
            state.phase = SoloPhase::GameOver {
                outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
            };
            break;
        }
    }
}

/// End-of-turn hook for `PatronTour`:
/// 1. Check Victory BEFORE refill.
/// 2. Refill empty Commission slots from `draw_pile`.
/// 3. Apply Patron motion unless Sanctuary ("Hold Pose"), CHARM-locked, or COMMAND-moved.
pub fn end_of_turn_patron_tour(state: &mut SoloState) -> bool {
    let SoloArchetypeConfig::PatronTour {
        target_points,
        motion,
        scoring,
        diva_selfie,
        ..
    } = state.config.archetype
    else {
        return false;
    };

    let (won_now, empty_slots, locked, cmd_moved, patron_coord, patron_edge) =
        if let ArchetypeState::PatronTour(pt) = &mut state.mode {
            let won = pt.points >= target_points;
            let mut empty = Vec::with_capacity(pt.commissions.len());
            for (i, s) in pt.commissions.iter().enumerate() {
                if s.is_none() {
                    empty.push(i);
                }
            }
            let locked = pt.patron_locked_this_turn;
            let cmd_moved = pt.patron_command_moved_this_turn;
            pt.patron_locked_this_turn = false;
            pt.patron_command_moved_this_turn = false;
            if scoring != PatronScoring::ReverseLantern {
                pt.banked_this_turn = false;
            }
            (won, empty, locked, cmd_moved, pt.patron.pos.coord, pt.patron_edge)
        } else {
            return false;
        };

    if won_now {
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        };
        return true;
    }

    // Refill empty Commissions from draw_pile (unless ReverseLantern waits until post-step!).
    if scoring != PatronScoring::ReverseLantern {
        for idx in empty_slots {
            if let Some(c) = draw_top(state) {
                if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                    pt.commissions[idx] = Some(c);
                }
            } else {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                };
                return true;
            }
        }
    }

    // Sanctuary = "Hold Pose" (skips Patron's end-of-turn rotation/step).
    // Audit Loop 7 `[CRITICAL-2]`: under `ReverseLantern`, `CHARM` steers Sleepwalker's step along
    // `patron_edge` instead of paralyzing it (only suppressing `pick_vista_cw` fallback if blocked!).
    let mut stepped_to: Option<HexCoord> = None;
    let allow_motion = if scoring == PatronScoring::ReverseLantern {
        !(state.is_sanctuary_active() || cmd_moved)
    } else {
        !(state.is_sanctuary_active() || locked || cmd_moved)
    };
    if allow_motion {
        match motion {
            PatronMotion::Rotate60Cw => {
                if !locked
                    && let ArchetypeState::PatronTour(pt) = &mut state.mode
                {
                    pt.patron_edge = (pt.patron_edge + 1) % 6;
                }
            }
            PatronMotion::TurnAwayOnScore => {
                // Static camera; spins 180° immediately on every photo!
            }
            PatronMotion::WanderingCelebrity => {
                let exp_coord = state.explorer.pos.coord;
                let playmat = state.config.common.board.playmat_spec();
                let forward = neighbor_coord(patron_coord, patron_edge);
                if state.board.contains_key(&forward)
                    && forward != exp_coord
                    && let Some(np) =
                        best_connected_explorer_on(&state.board, &state.cards, forward, playmat)
                {
                    let next_edge =
                        if state.board.contains_key(&neighbor_coord(forward, patron_edge)) {
                            patron_edge
                        } else {
                            pick_vista_cw(&state.board, forward, patron_edge)
                        };
                    if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                        pt.patron = np;
                        pt.patron_edge = next_edge;
                    }
                    stepped_to = Some(forward);
                } else if !locked {
                    let next_edge = pick_vista_cw(&state.board, patron_coord, patron_edge);
                    if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                        pt.patron_edge = next_edge;
                    }
                }
            }
        }
    }

    // Wave-4 Wildcard B (`ReverseLantern`): score Sleepwalker landing inside Explorer's beam, then refill!
    if scoring == PatronScoring::ReverseLantern {
        if let Some(dest) = stepped_to
            && try_score_reverse_lantern_at(state, dest)
        {
            return true;
        }
        let mut to_refill = Vec::new();
        if let ArchetypeState::PatronTour(pt) = &mut state.mode {
            pt.banked_this_turn = false;
            for (i, s) in pt.commissions.iter().enumerate() {
                if s.is_none() {
                    to_refill.push(i);
                }
            }
        }
        for idx in to_refill {
            if let Some(c) = draw_top(state) {
                if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                    pt.commissions[idx] = Some(c);
                }
            } else {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                };
                return true;
            }
        }
        return false;
    }

    // Wave-4 P1/P4 (**Diva Attention Span**): if strolling Patron stepped onto a hex matching an
    // open Commission, the Diva snaps a selfie — discarding & refilling that Commission (Taste first!).
    if diva_selfie
        && let Some(dest) = stepped_to
        && let Some(placed) = state.board.get(&dest)
    {
        let tile_mask = state.cards[(placed.card_id as usize) - 1].power_mask();
        let selfie_idx = if let ArchetypeState::PatronTour(pt) = &state.mode {
            let mut best: Option<((u8, i32), usize)> = None;
            for (i, slot) in pt.commissions.iter().enumerate() {
                let Some(cid) = *slot else {
                    continue;
                };
                if (tile_mask & state.cards[(cid as usize) - 1].power_mask()) == 0 {
                    continue;
                }
                let is_taste = pt
                    .taste_persona
                    .is_some_and(|tp| shares_any_power(&state.cards, cid, tp));
                let key = (u8::from(is_taste), -(i as i32));
                if best.is_none_or(|(bk, _)| key > bk) {
                    best = Some((key, i));
                }
            }
            best.map(|(_, idx)| idx)
        } else {
            None
        };
        if let Some(idx) = selfie_idx {
            let discarded = if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                pt.diva_selfies += 1;
                pt.commissions[idx].take()
            } else {
                None
            };
            if let Some(old_c) = discarded {
                state.discard_pile.push(old_c);
            }
            if let Some(fresh) = draw_top(state) {
                if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                    pt.commissions[idx] = Some(fresh);
                }
            } else {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                };
                return true;
            }
        }
    }
    false
}

/// Verbatim `CHARM` on Patron: rotate Patron's physical camera arrow to any of the other 5 edges.
pub fn push_charm_patron_tour(state: &SoloState, out: &mut Vec<SoloAction>) {
    if let ArchetypeState::PatronTour(pt) = &state.mode {
        for edge in ALL_EDGES {
            if edge != pt.patron_edge {
                out.push(SoloAction::PowerCharmHunterDir {
                    hunter_idx: 0,
                    edge,
                });
            }
        }
    }
}

/// Verbatim `COMMAND` on Patron: move Patron pawn up to 5 maze steps along printed paths.
pub fn push_command_patron_tour(out: &mut Vec<SoloAction>) {
    out.push(SoloAction::PowerCommandPawn {
        target: SoloActor::Patron,
    });
}

/// `PHILOSOPHY` on `PatronTour`: swap any hand card with any open Commission slot (zero deck cost).
pub fn push_philosophy_patron_tour(state: &SoloState, out: &mut Vec<SoloAction>) {
    if let ArchetypeState::PatronTour(pt) = &state.mode {
        for (s, slot) in pt.commissions.iter().enumerate() {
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
