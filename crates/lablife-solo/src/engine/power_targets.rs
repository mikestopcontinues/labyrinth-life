use super::connectivity::{
    brawn_preserves_connectivity, creativity_preserves_connectivity,
    deviance_preserves_connectivity, removal_preserves_connectivity,
    rotation_preserves_connectivity,
};
use super::get_actor_explorer;
use super::legal_actions::is_power_live;
use crate::board::{hex_sector_relative, occupied_or_pinned_coords, prioritized_placement_coords};
use crate::modes::{
    active_goal_power_mask, lead_actor, objective_anchors, push_charm_actions,
    push_command_actions, push_philosophy_actions,
};
use crate::types::{SoloAction, SoloState};
use lablife_rules::graph::{get_stealth_shortcuts, has_any_path_connection_at};
use lablife_rules::hex::{ALL_EDGES, hex_distance};
use lablife_rules::types::{CardId, Facing, HexCoord, PlacedCard, Power};

pub(super) fn collect_power_targets(
    state: &SoloState,
    power: Power,
    _source_card_id: CardId,
    cap: usize,
    out: &mut Vec<SoloAction>,
) {
    if state.is_sanctuary_power(power) {
        if !state.is_sanctuary_on_cooldown() {
            out.push(SoloAction::PowerSanctuary);
        }
        return;
    }
    let protected = occupied_or_pinned_coords(state);
    let anchors = objective_anchors(state);
    let playmat = state.config.common.board.playmat_spec();
    match power {
        Power::Curiosity => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            out.push(SoloAction::PowerCuriosity {
                facing: lead_exp.facing.flip(),
            });
        }
        Power::Charm => push_charm_actions(state, out),
        Power::Command => push_command_actions(state, out),
        Power::Gusto => out.push(SoloAction::PowerGusto),
        Power::Stealth => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            let mut shortcuts =
                get_stealth_shortcuts(&state.board, &state.cards, lead_exp.pos, true);
            shortcuts.sort_by_key(|s| {
                let d = anchors
                    .as_slice()
                    .iter()
                    .map(|&a| hex_distance(s.dest.coord, a))
                    .min()
                    .unwrap_or(0);
                (d, s.dest.coord.q, s.dest.coord.r, s.dest.world_edge)
            });
            for sd in shortcuts {
                for facing in [Facing::In, Facing::Out] {
                    out.push(SoloAction::PowerStealth {
                        dest: sd.dest,
                        facing,
                    });
                    if out.len() >= cap {
                        return;
                    }
                }
            }
        }
        Power::Logic => {
            let mut cands: Vec<&PlacedCard> = state
                .board
                .values()
                .filter(|p| !protected.contains(&p.coord))
                .collect();
            cands.sort_by_key(|p| {
                anchors
                    .as_slice()
                    .iter()
                    .map(|&a| hex_distance(p.coord, a))
                    .min()
                    .unwrap_or(0)
            });
            for p in cands {
                for delta in 1..6u8 {
                    let rot = (p.rotation + delta) % 6;
                    if rotation_preserves_connectivity(state, p.coord, rot, playmat) {
                        out.push(SoloAction::PowerLogic {
                            coord: p.coord,
                            rotation: rot,
                        });
                        if out.len() >= cap {
                            return;
                        }
                    }
                }
            }
        }
        Power::Brawn => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            let lead_coord = lead_exp.pos.coord;
            let ref_edge = lead_exp.pos.world_edge;
            let mut froms: Vec<HexCoord> = state
                .board
                .values()
                .filter(|p| !protected.contains(&p.coord))
                .map(|p| p.coord)
                .collect();
            froms.sort_by_key(|&c| {
                let min_d = anchors
                    .as_slice()
                    .iter()
                    .map(|&a| hex_distance(c, a))
                    .min()
                    .unwrap_or(0);
                let sec = hex_sector_relative(lead_coord, c, ref_edge);
                (min_d, hex_distance(c, lead_coord), sec, c.q, c.r)
            });
            let tos = prioritized_placement_coords(
                &state.board,
                protected.as_slice(),
                state.config.common.board,
                anchors.as_slice(),
            );
            let to_limit = if cap == usize::MAX || cap <= 2 {
                tos.len()
            } else {
                6.min(tos.len())
            };
            let rot_cap_per_pair = if cap == usize::MAX || cap <= 2 {
                6usize
            } else {
                2usize
            };
            let scan_tos = |to_slice: &[HexCoord], out: &mut Vec<SoloAction>| {
                for &from in &froms {
                    let Some(placed) = state.board.get(&from) else {
                        continue;
                    };
                    for &to in to_slice {
                        if to == from || state.board.contains_key(&to) {
                            continue;
                        }
                        let mut pair_added = 0usize;
                        for rot in ALL_EDGES {
                            if has_any_path_connection_at(
                                &state.board,
                                &state.cards,
                                placed.card_id,
                                to,
                                rot,
                                Some(from),
                                None,
                                playmat,
                            ) && brawn_preserves_connectivity(state, from, to, rot, playmat)
                            {
                                out.push(SoloAction::PowerBrawn {
                                    from,
                                    to,
                                    rotation: rot,
                                });
                                pair_added += 1;
                                if out.len() >= cap {
                                    return;
                                }
                                if pair_added >= rot_cap_per_pair {
                                    break;
                                }
                            }
                        }
                    }
                }
            };
            scan_tos(&tos[..to_limit], out);
            if out.is_empty() && to_limit < tos.len() {
                scan_tos(&tos[to_limit..], out);
            }
        }
        Power::Deviance => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            let lead_coord = lead_exp.pos.coord;
            let ref_edge = lead_exp.pos.world_edge;
            let mut uninh: Vec<HexCoord> = state
                .board
                .values()
                .filter(|p| !protected.contains(&p.coord))
                .map(|p| p.coord)
                .collect();
            uninh.sort_by_key(|&c| {
                let min_d = anchors
                    .as_slice()
                    .iter()
                    .map(|&a| hex_distance(c, a))
                    .min()
                    .unwrap_or(0);
                let sec = hex_sector_relative(lead_coord, c, ref_edge);
                (min_d, hex_distance(c, lead_coord), sec, c.q, c.r)
            });
            for i in 0..uninh.len() {
                for j in (i + 1)..uninh.len() {
                    let ca = uninh[i];
                    let cb = uninh[j];
                    let (Some(pa), Some(pb)) = (state.board.get(&ca), state.board.get(&cb)) else {
                        continue;
                    };
                    if deviance_preserves_connectivity(
                        state,
                        ca,
                        cb,
                        pa.rotation,
                        pb.rotation,
                        playmat,
                    ) {
                        out.push(SoloAction::PowerDeviance {
                            coord_a: ca,
                            coord_b: cb,
                            rotation_a: pa.rotation,
                            rotation_b: pb.rotation,
                        });
                        if out.len() >= cap {
                            return;
                        }
                    }
                }
            }
        }
        Power::Creativity => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            let lead_coord = lead_exp.pos.coord;
            let ref_edge = lead_exp.pos.world_edge;
            let mut targets: Vec<HexCoord> = state
                .board
                .values()
                .filter(|p| !protected.contains(&p.coord))
                .map(|p| p.coord)
                .collect();
            targets.sort_by_key(|&c| {
                let min_d = anchors
                    .as_slice()
                    .iter()
                    .map(|&a| hex_distance(c, a))
                    .min()
                    .unwrap_or(0);
                let sec = hex_sector_relative(lead_coord, c, ref_edge);
                (min_d, hex_distance(c, lead_coord), sec, c.q, c.r)
            });
            // Un-quota'd fast path for `cap <= 2` (`advance_forced_solo_child_mut` forced-move probe!).
            if cap <= 2 {
                for &hc in &state.hand {
                    for &t in &targets {
                        for rot in ALL_EDGES {
                            if creativity_preserves_connectivity(state, hc, t, rot, playmat) {
                                out.push(SoloAction::PowerCreativity {
                                    hand_card_id: hc,
                                    target: t,
                                    rotation: rot,
                                });
                                if out.len() >= cap {
                                    return;
                                }
                            }
                        }
                    }
                }
                return;
            }
            let hand_len = state.hand.len();
            // Per-card quota matching PlayCard (fixes M4!).
            for (hi, &hc) in state.hand.iter().enumerate() {
                let rem_cap = cap.saturating_sub(out.len());
                if rem_cap == 0 {
                    break;
                }
                let budget = if cap == usize::MAX {
                    usize::MAX
                } else {
                    rem_cap.div_ceil(hand_len - hi)
                };
                let mut added = 0usize;
                'tgt: for &t in &targets {
                    for rot in ALL_EDGES {
                        if creativity_preserves_connectivity(state, hc, t, rot, playmat) {
                            out.push(SoloAction::PowerCreativity {
                                hand_card_id: hc,
                                target: t,
                                rotation: rot,
                            });
                            added += 1;
                            if added >= budget || out.len() >= cap {
                                break 'tgt;
                            }
                        }
                    }
                }
            }
        }
        Power::KnowHow => {
            let mut targets: Vec<HexCoord> = state
                .board
                .values()
                .filter(|p| !protected.contains(&p.coord))
                .map(|p| p.coord)
                .collect();
            targets.sort_by_key(|&c| {
                anchors
                    .as_slice()
                    .iter()
                    .map(|&a| hex_distance(c, a))
                    .min()
                    .unwrap_or(0)
            });
            for t in targets {
                if removal_preserves_connectivity(state, t, playmat) {
                    out.push(SoloAction::PowerKnowHow { coord: t });
                    if out.len() >= cap {
                        break;
                    }
                }
            }
        }
        Power::Luck => {
            if !state.draw_pile.is_empty() {
                out.push(SoloAction::PowerLuck);
            }
        }
        Power::Philosophy => push_philosophy_actions(state, out),
        Power::Faith => {
            let gm = active_goal_power_mask(state);
            for p in Power::ALL {
                if (gm & p.bit()) != 0 && !matches!(p, Power::Faith) && is_power_live(state, p) {
                    out.push(SoloAction::PowerFaith { power: p });
                }
            }
        }
        Power::Wit => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            if let Some(placed) = state.board.get(&lead_exp.pos.coord) {
                for p in state.card(placed.card_id).powers {
                    if !matches!(p, Power::Wit) && is_power_live(state, p) {
                        out.push(SoloAction::PowerWit { power: p });
                    }
                }
            }
        }
        Power::Greed => {
            if is_power_live(state, Power::Greed) {
                out.push(SoloAction::PowerGreed);
            }
        }
        Power::Lust => {
            for &hc in &state.hand {
                for p in state.card(hc).powers {
                    if !matches!(p, Power::Lust) && is_power_live(state, p) {
                        out.push(SoloAction::PowerLust {
                            hand_card_id: hc,
                            power: p,
                        });
                        if out.len() >= cap {
                            return;
                        }
                    }
                }
            }
        }
    }
}
