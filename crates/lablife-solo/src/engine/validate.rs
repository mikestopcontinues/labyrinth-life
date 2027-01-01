use super::connectivity::BeforeConnectivity;
use super::get_actor_explorer;
use super::legal_actions::is_power_live;
use super::placement::collect_play_card_actions;
use super::power_targets::{collect_power_targets, deviance_sort_key};
use crate::board::{
    card_outer_portal_mask, deterministic_cursed_branch, occupied_or_pinned_coords,
    rotate_portal_mask, solo_step_explorer,
};
use crate::error::SoloError;
use crate::modes::{
    active_goal_power_mask, has_swappable_goal, lead_actor, objective_anchors, push_charm_actions,
    push_command_actions, push_philosophy_actions,
};
use crate::types::{MoveKind, SoloAction, SoloPhase, SoloState};
use lablife_rules::graph::{StepOutcome, get_stealth_shortcuts, neighbor_outer_portal_mask};
use lablife_rules::hex::{ALL_EDGES, EDGE_DELTAS, hex_distance, neighbor_coord};
use lablife_rules::types::{HexCoord, Power};

fn checked_neighbor_coord(coord: HexCoord, edge: u8) -> Option<HexCoord> {
    let d = EDGE_DELTAS[edge as usize];
    Some(HexCoord::new(
        coord.q.checked_add(d.q)?,
        coord.r.checked_add(d.r)?,
    ))
}

fn checked_origin_distance(coord: HexCoord) -> Option<i16> {
    let q = i32::from(coord.q);
    let r = i32::from(coord.r);
    let dist = (q.abs() + (q + r).abs() + r.abs()) / 2;
    i16::try_from(dist).ok()
}

fn is_sky_placement_mode(state: &SoloState) -> bool {
    if state.board.is_empty() {
        return false;
    }
    let radius_limit = state.config.common.board.board_radius_limit();
    for &coord in state.board.keys() {
        for edge in ALL_EDGES {
            let n = neighbor_coord(coord, edge);
            if radius_limit.is_none_or(|lim| hex_distance(HexCoord::ORIGIN, n) <= lim)
                && !state.board.contains_key(&n)
            {
                return false;
            }
        }
    }
    true
}

/// Fast O(1) structural guard enforcing `expected_power`, Sanctuary mapping, hand membership,
/// occupancy/pinning, and target bounds directly inside `apply_action_mut`'s `ResolvePower` hot
/// path without running full-board BFS connectivity checks on every MCTS rollout step.
pub(super) fn validate_power_action_fast(
    state: &SoloState,
    expected_power: Power,
    action: SoloAction,
) -> Result<(), SoloError> {
    if state.is_sanctuary_power(expected_power) {
        if matches!(action, SoloAction::PowerSanctuary) && !state.is_sanctuary_on_cooldown() {
            return Ok(());
        }
        return Err(SoloError::IllegalAction { action });
    }
    let err = || Err(SoloError::IllegalAction { action });
    match (expected_power, action) {
        (Power::Curiosity, SoloAction::PowerCuriosity { facing }) => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            if facing == lead_exp.facing.flip() {
                Ok(())
            } else {
                err()
            }
        }
        (
            Power::Charm,
            SoloAction::PowerCharmPawn { .. }
            | SoloAction::PowerCharmHunterDir { .. }
            | SoloAction::PowerCharmRivalBounce,
        ) => {
            let mut legal = Vec::with_capacity(6);
            push_charm_actions(state, &mut legal);
            if legal.contains(&action) {
                Ok(())
            } else {
                err()
            }
        }
        (
            Power::Command,
            SoloAction::PowerCommandPawn { .. }
            | SoloAction::PowerCommandSprint
            | SoloAction::PowerCommandRivalPlace { .. },
        ) => {
            let mut legal = Vec::with_capacity(6);
            push_command_actions(state, &mut legal);
            if legal.contains(&action) {
                Ok(())
            } else {
                err()
            }
        }
        (Power::Gusto, SoloAction::PowerGusto) => Ok(()),
        (Power::Stealth, SoloAction::PowerStealth { dest, .. }) => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            let shortcuts = get_stealth_shortcuts(&state.board, &state.cards, lead_exp.pos, true);
            if shortcuts.iter().any(|s| s.dest == dest) {
                Ok(())
            } else {
                err()
            }
        }
        (Power::Logic, SoloAction::PowerLogic { coord, rotation }) => {
            let protected = occupied_or_pinned_coords(state);
            let Some(placed) = state.board.get(&coord) else {
                return err();
            };
            if rotation < 6 && !protected.contains(&coord) && rotation != placed.rotation {
                Ok(())
            } else {
                err()
            }
        }
        (Power::Brawn, SoloAction::PowerBrawn { from, to, rotation }) => {
            let protected = occupied_or_pinned_coords(state);
            let radius_limit = state.config.common.board.board_radius_limit();
            let playmat = state.config.common.board.playmat_spec();
            let Some(placed) = state.board.get(&from) else {
                return err();
            };
            if rotation >= 6
                || from == to
                || state.board.len() <= 1
                || protected.contains(&from)
                || state.board.contains_key(&to)
                || radius_limit
                    .is_some_and(|lim| checked_origin_distance(to).is_none_or(|d| d > lim))
            {
                return err();
            }
            // Match `power_targets::collect_power_targets` frontier predicate: `to` must lie on
            // the original board frontier (adjacent to any currently placed card, including `from`
            // on a playmat rim), while `neighbor_outer_portal_mask(..., Some(from), playmat)`
            // excludes `from` from portal connectivity yet still permits playmat rim connections.
            let on_frontier = ALL_EDGES.iter().any(|&e| {
                checked_neighbor_coord(to, e).is_some_and(|n| state.board.contains_key(&n))
            });
            if !on_frontier {
                return err();
            }
            let base_pmask = card_outer_portal_mask(&state.cards, placed.card_id);
            let to_nbr_mask =
                neighbor_outer_portal_mask(&state.board, &state.cards, to, Some(from), playmat);
            if to_nbr_mask != 0 && (rotate_portal_mask(base_pmask, rotation) & to_nbr_mask) != 0 {
                Ok(())
            } else {
                err()
            }
        }
        (
            Power::Deviance,
            SoloAction::PowerDeviance {
                coord_a,
                coord_b,
                rotation_a,
                rotation_b,
            },
        ) => {
            let protected = occupied_or_pinned_coords(state);
            let (Some(pa), Some(pb)) = (state.board.get(&coord_a), state.board.get(&coord_b))
            else {
                return err();
            };
            if coord_a != coord_b
                && !protected.contains(&coord_a)
                && !protected.contains(&coord_b)
                && rotation_a == pa.rotation
                && rotation_b == pb.rotation
            {
                Ok(())
            } else {
                err()
            }
        }
        (
            Power::Creativity,
            SoloAction::PowerCreativity {
                hand_card_id,
                target,
                rotation,
            },
        ) => {
            let protected = occupied_or_pinned_coords(state);
            if rotation < 6
                && state.hand.contains(&hand_card_id)
                && state.board.contains_key(&target)
                && !protected.contains(&target)
            {
                Ok(())
            } else {
                err()
            }
        }
        (Power::KnowHow, SoloAction::PowerKnowHow { coord }) => {
            let protected = occupied_or_pinned_coords(state);
            if state.board.contains_key(&coord) && !protected.contains(&coord) {
                Ok(())
            } else {
                err()
            }
        }
        (Power::Luck, SoloAction::PowerLuck) => {
            if state.draw_pile.is_empty() {
                err()
            } else {
                Ok(())
            }
        }
        (Power::Philosophy, SoloAction::PowerPhilosophy { .. }) => {
            let mut legal = Vec::with_capacity(8);
            push_philosophy_actions(state, &mut legal);
            if legal.contains(&action) {
                Ok(())
            } else {
                err()
            }
        }
        (Power::Faith, SoloAction::PowerFaith { power }) => {
            let gm = active_goal_power_mask(state);
            if power != Power::Faith && (gm & power.bit()) != 0 && is_power_live(state, power) {
                Ok(())
            } else {
                err()
            }
        }
        (Power::Wit, SoloAction::PowerWit { power }) => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            let Some(placed) = state.board.get(&lead_exp.pos.coord) else {
                return err();
            };
            if power != Power::Wit
                && state.card(placed.card_id).powers.contains(&power)
                && is_power_live(state, power)
            {
                Ok(())
            } else {
                err()
            }
        }
        (Power::Greed, SoloAction::PowerGreed) => {
            if is_power_live(state, Power::Greed) {
                Ok(())
            } else {
                err()
            }
        }
        (
            Power::Lust,
            SoloAction::PowerLust {
                hand_card_id,
                power,
            },
        ) => {
            if power != Power::Lust
                && state.hand.contains(&hand_card_id)
                && state.card(hand_card_id).powers.contains(&power)
                && is_power_live(state, power)
            {
                Ok(())
            } else {
                err()
            }
        }
        (
            Power::Curiosity
            | Power::Charm
            | Power::Command
            | Power::Gusto
            | Power::Stealth
            | Power::Logic
            | Power::Brawn
            | Power::Deviance
            | Power::Creativity
            | Power::KnowHow
            | Power::Luck
            | Power::Philosophy
            | Power::Faith
            | Power::Wit
            | Power::Greed
            | Power::Lust,
            _,
        ) => err(),
    }
}

/// Full single-action legality validator (including board connectivity preservation) used by
/// `apply_action` and `SoloSession::apply` without enumerating the full legal-action space.
#[allow(clippy::too_many_lines)]
pub(crate) fn validate_single_action(
    state: &SoloState,
    action: SoloAction,
) -> Result<(), SoloError> {
    if matches!(state.phase, SoloPhase::GameOver { .. }) {
        return Err(SoloError::GameOver);
    }
    let err = || Err(SoloError::IllegalAction { action });
    let playmat = state.config.common.board.playmat_spec();
    match (&state.phase, action) {
        (SoloPhase::ChooseLead, SoloAction::ChooseLead { .. })
        | (SoloPhase::ChooseTurnOrder, SoloAction::ChooseTurnOrder { .. })
        | (SoloPhase::ChoosePower { .. }, SoloAction::DeclinePower) => Ok(()),

        (
            SoloPhase::PlayCard { .. },
            SoloAction::PlayCard {
                card_id,
                coord,
                rotation,
            },
        ) => {
            if rotation >= 6 || !state.hand.contains(&card_id) {
                return err();
            }
            let occupied = occupied_or_pinned_coords(state);
            if state.board.is_empty() {
                return if coord == HexCoord::ORIGIN {
                    Ok(())
                } else {
                    err()
                };
            }
            if state.board.contains_key(&coord) {
                if occupied.contains(&coord) || !is_sky_placement_mode(state) {
                    return err();
                }
                let before = BeforeConnectivity::new(&state.board, &state.cards, playmat);
                return if before.creativity_preserves(&state.cards, card_id, coord, rotation) {
                    Ok(())
                } else {
                    err()
                };
            }
            let radius_limit = state.config.common.board.board_radius_limit();
            if radius_limit
                .is_some_and(|lim| checked_origin_distance(coord).is_none_or(|d| d > lim))
            {
                return err();
            }
            let adjacent = ALL_EDGES.iter().any(|&e| {
                checked_neighbor_coord(coord, e).is_some_and(|n| state.board.contains_key(&n))
            });
            if !adjacent {
                return err();
            }
            let nbr_open =
                neighbor_outer_portal_mask(&state.board, &state.cards, coord, None, playmat);
            let base_pmask = card_outer_portal_mask(&state.cards, card_id);
            if nbr_open != 0 && (rotate_portal_mask(base_pmask, rotation) & nbr_open) != 0 {
                Ok(())
            } else {
                err()
            }
        }
        (SoloPhase::PlayCard { .. }, SoloAction::PassSealedPlacement) => {
            let mut probe = Vec::with_capacity(1);
            collect_play_card_actions(state, 1, &mut probe);
            if probe.is_empty() { Ok(()) } else { err() }
        }
        (SoloPhase::ChoosePower { played_card_id, .. }, SoloAction::ChoosePower { power }) => {
            if state.card(*played_card_id).powers.contains(&power) && is_power_live(state, power) {
                Ok(())
            } else {
                err()
            }
        }
        (
            SoloPhase::ResolvePower {
                power,
                source_card_id,
                ..
            },
            SoloAction::PowerFizzle,
        ) => {
            let mut probe = Vec::with_capacity(1);
            collect_power_targets(state, *power, *source_card_id, 1, &mut probe);
            if probe.is_empty() { Ok(()) } else { err() }
        }
        (SoloPhase::ResolvePower { power, .. }, act) => {
            validate_power_action_fast(state, *power, act)?;
            // Enforce full connectivity preservation for board-mutating powers.
            match act {
                SoloAction::PowerLogic { coord, rotation } => {
                    let before = BeforeConnectivity::new(&state.board, &state.cards, playmat);
                    if before.rotation_preserves(&state.board, &state.cards, coord, rotation) {
                        Ok(())
                    } else {
                        err()
                    }
                }
                SoloAction::PowerBrawn { from, to, rotation } => {
                    let before = BeforeConnectivity::new(&state.board, &state.cards, playmat);
                    if before.brawn_preserves(&state.board, &state.cards, from, to, rotation) {
                        Ok(())
                    } else {
                        err()
                    }
                }
                SoloAction::PowerDeviance {
                    coord_a,
                    coord_b,
                    rotation_a,
                    rotation_b,
                } => {
                    let lead_exp = get_actor_explorer(state, lead_actor(state));
                    let anchors = objective_anchors(state);
                    let key_a = deviance_sort_key(
                        lead_exp.pos.coord,
                        lead_exp.pos.world_edge,
                        &anchors,
                        coord_a,
                    );
                    let key_b = deviance_sort_key(
                        lead_exp.pos.coord,
                        lead_exp.pos.world_edge,
                        &anchors,
                        coord_b,
                    );
                    if key_a >= key_b {
                        return err();
                    }
                    let before = BeforeConnectivity::new(&state.board, &state.cards, playmat);
                    if before.deviance_preserves(
                        &state.board,
                        &state.cards,
                        coord_a,
                        coord_b,
                        rotation_a,
                        rotation_b,
                    ) {
                        Ok(())
                    } else {
                        err()
                    }
                }
                SoloAction::PowerCreativity {
                    hand_card_id,
                    target,
                    rotation,
                } => {
                    let before = BeforeConnectivity::new(&state.board, &state.cards, playmat);
                    if before.creativity_preserves(&state.cards, hand_card_id, target, rotation) {
                        Ok(())
                    } else {
                        err()
                    }
                }
                SoloAction::PowerKnowHow { coord } => {
                    let before = BeforeConnectivity::new(&state.board, &state.cards, playmat);
                    if before.removal_preserves(&state.cards, coord) {
                        Ok(())
                    } else {
                        err()
                    }
                }
                SoloAction::ChooseLead { .. }
                | SoloAction::ChooseTurnOrder { .. }
                | SoloAction::PlayCard { .. }
                | SoloAction::PassSealedPlacement
                | SoloAction::ChoosePower { .. }
                | SoloAction::DeclinePower
                | SoloAction::PowerFizzle
                | SoloAction::StepMove { .. }
                | SoloAction::ChooseSwapGoal { .. }
                | SoloAction::DiscardLuckCard { .. }
                | SoloAction::PowerCuriosity { .. }
                | SoloAction::PowerCharmPawn { .. }
                | SoloAction::PowerCharmHunterDir { .. }
                | SoloAction::PowerCharmRivalBounce
                | SoloAction::PowerGusto
                | SoloAction::PowerCommandPawn { .. }
                | SoloAction::PowerCommandSprint
                | SoloAction::PowerCommandRivalPlace { .. }
                | SoloAction::PowerStealth { .. }
                | SoloAction::PowerSanctuary
                | SoloAction::PowerLuck
                | SoloAction::PowerPhilosophy { .. }
                | SoloAction::PowerFaith { .. }
                | SoloAction::PowerWit { .. }
                | SoloAction::PowerGreed
                | SoloAction::PowerLust { .. } => Ok(()),
            }
        }
        (SoloPhase::Move { actor, kind, .. }, SoloAction::StepMove { branch }) => {
            let exp = get_actor_explorer(state, *actor);
            match solo_step_explorer(state, exp) {
                StepOutcome::Choice { options } => {
                    if matches!(kind, MoveKind::CursedMarch) {
                        if branch == Some(deterministic_cursed_branch(options)) {
                            Ok(())
                        } else {
                            err()
                        }
                    } else if branch == Some(options[0].branch) || branch == Some(options[1].branch)
                    {
                        Ok(())
                    } else {
                        err()
                    }
                }
                StepOutcome::Move { .. } | StepOutcome::DeadEnd | StepOutcome::Void => {
                    if branch.is_none() { Ok(()) } else { err() }
                }
            }
        }
        (SoloPhase::ChooseSwapGoal { actor, .. }, SoloAction::ChooseSwapGoal { swap, card_id }) => {
            if !swap {
                return if card_id.is_none() { Ok(()) } else { err() };
            }
            if !has_swappable_goal(state, *actor) {
                return err();
            }
            if !state.crossroads_cards.is_empty() {
                if card_id.is_some_and(|cid| state.crossroads_cards.contains(&cid)) {
                    Ok(())
                } else {
                    err()
                }
            } else if !state.draw_pile.is_empty() && card_id.is_none() {
                Ok(())
            } else {
                err()
            }
        }
        (SoloPhase::ChooseLuckDiscard { .. }, SoloAction::DiscardLuckCard { card_id }) => {
            if state.hand.contains(&card_id) {
                Ok(())
            } else {
                err()
            }
        }
        (SoloPhase::ChooseLuckDiscard { .. }, SoloAction::DeclinePower) => {
            if state.hand.is_empty() { Ok(()) } else { err() }
        }
        (
            SoloPhase::ChooseLead
            | SoloPhase::ChooseTurnOrder
            | SoloPhase::PlayCard { .. }
            | SoloPhase::ChoosePower { .. }
            | SoloPhase::Move { .. }
            | SoloPhase::ChooseSwapGoal { .. }
            | SoloPhase::ChooseLuckDiscard { .. }
            | SoloPhase::GameOver { .. },
            _,
        ) => err(),
    }
}
