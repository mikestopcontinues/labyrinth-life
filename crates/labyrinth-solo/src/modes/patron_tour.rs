use crate::board::{best_connected_explorer_on, is_on_sightline, sightline_ray};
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

/// Evaluates hex entry for `PatronTour`.
/// Only `SoloActor::Primary` (the Explorer) can photograph Commissions inside Patron's Sightline.
pub fn on_hex_entered_patron_tour(
    state: &mut SoloState,
    actor: SoloActor,
    coord: HexCoord,
    card_mask: u16,
) -> bool {
    if actor != SoloActor::Primary {
        return false;
    }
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
            let base_pts: i16 = if is_dual {
                3
            } else if dist >= 2 {
                2
            } else {
                1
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
            pt.banked_this_turn = false;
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

    // Refill empty Commissions from draw_pile.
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

    // Sanctuary = "Hold Pose" (skips Patron's end-of-turn rotation/step).
    if state.is_sanctuary_active() || locked || cmd_moved {
        return false;
    }

    match motion {
        PatronMotion::Rotate60Cw => {
            if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                pt.patron_edge = (pt.patron_edge + 1) % 6;
            }
        }
        PatronMotion::TurnAwayOnScore => {
            // Static camera; spins 180° immediately on every photo!
        }
        PatronMotion::WanderingCelebrity => {
            let exp_coord = state.explorer.pos.coord;
            let playmat = state.config.common.board.playmat_spec();
            let pick_vista_cw = |board: &BoardMap, from: HexCoord, cur_e: EdgeIdx| -> EdgeIdx {
                // Audit Loop 5 [HIGH-2] + Audit Loop 6 [MEDIUM-1]: prefer first strictly-rotated
                // CW edge (`1..=5`, never returning `cur_e` when blocked by Explorer!) with >= 2
                // illuminated tiles before falling back to any occupied neighbor (`>= 1`).
                (1..=5u8)
                    .map(|d| (cur_e + d) % 6)
                    .find(|&e| sightline_ray(board, from, e).0.len() >= 2)
                    .or_else(|| {
                        (1..=5u8)
                            .map(|d| (cur_e + d) % 6)
                            .find(|&e| board.contains_key(&neighbor_coord(from, e)))
                    })
                    .unwrap_or((cur_e + 1) % 6)
            };
            let forward = neighbor_coord(patron_coord, patron_edge);
            if state.board.contains_key(&forward)
                && forward != exp_coord
                && let Some(np) =
                    best_connected_explorer_on(&state.board, &state.cards, forward, playmat)
            {
                let next_edge = if state.board.contains_key(&neighbor_coord(forward, patron_edge)) {
                    patron_edge
                } else {
                    pick_vista_cw(&state.board, forward, patron_edge)
                };
                if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                    pt.patron = np;
                    pt.patron_edge = next_edge;
                }
            } else {
                let next_edge = pick_vista_cw(&state.board, patron_coord, patron_edge);
                if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                    pt.patron_edge = next_edge;
                }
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
