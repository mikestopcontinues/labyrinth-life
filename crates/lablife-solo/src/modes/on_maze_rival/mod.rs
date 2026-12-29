mod end_turn;
mod pathing;

pub use end_turn::end_of_turn_on_maze_rival;

use crate::board::{best_connected_explorer_on, is_on_sightline};
use crate::cards::shares_any_power;
use crate::config::{ErosionRule, SoloArchetypeConfig, UsurperObsession};
use crate::error::SoloError;
use crate::modes::record_scored_coord;
use crate::types::{
    ArchetypeState, SoloAction, SoloActor, SoloOutcome, SoloPhase, SoloState, UsurpersWakeState,
};
use lablife_rules::graph::resolve_outer_neighbor;
use lablife_rules::hex::{ALL_EDGES, hex_distance, neighbor_coord};
use lablife_rules::types::{BoardMap, CardDef, CardId, ExplorerState, HexCoord, PlaymatSpec};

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
) -> Result<(ExplorerState, UsurpersWakeState), SoloError> {
    let w = market_width as usize;
    let mut slots = Vec::with_capacity(w);
    for _ in 0..w {
        if pool.is_empty() {
            return Err(SoloError::SetupPoolExhausted {
                context: "OnMazeRival setup",
            });
        }
        slots.push(Some(pool.remove(0)));
    }
    let exp_coord = neighbor_coord(HexCoord::ORIGIN, 0);
    let rival_coord = neighbor_coord(HexCoord::ORIGIN, 3);
    let explorer =
        best_connected_explorer_on(board, cards, exp_coord, playmat).unwrap_or(default_explorer);
    let rival_pawn =
        best_connected_explorer_on(board, cards, rival_coord, playmat).unwrap_or(default_explorer);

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
            let playmat = state.config.common.board.playmat_spec();
            let in_spot = auditor_spotlight
                && uw.rival_pawn.is_some_and(|rp| {
                    is_on_sightline(&state.board, rp.pos.coord, uw.rival_edge, coord, playmat)
                        .is_some()
                });
            // Audit Loop 5 [HIGH-3]: spatially gate Obsessed Deny so Rival is stunned ONLY when
            // actively contested (inside Spotlight for Auditor, or within dist <= 2 / Rival's
            // forward neighbor matching the claimed Contract for Usurper's Court)!
            let contested = uw.rival_pawn.is_some_and(|rp| {
                let (fwd, _) = resolve_outer_neighbor(rp.pos.coord, uw.rival_edge, playmat);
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
