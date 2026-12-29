use super::turn_flow::resume_after_move;
use super::{get_actor_explorer, get_actor_explorer_mut, reset_actor_idle};
use crate::board::{
    deterministic_cursed_branch, discard_hex_with_stack, flush_pending_wake_collapses,
    occupied_or_pinned_coords, queue_wake_collapse, solo_step_explorer,
};
use crate::config::{ShadowPredatorMode, SoloArchetypeConfig};
use crate::error::SoloError;
use crate::modes::{has_swappable_goal, on_hazard_hit, on_hex_entered, on_restless_violation};
use crate::types::{AfterSoloMove, ArchetypeState, MoveKind, SoloActor, SoloPhase, SoloState};
use lablife_rules::graph::{StepOutcome, resolve_outer_neighbor};
use lablife_rules::hex::{ALL_EDGES, hex_distance};
use lablife_rules::types::{ExplorerState, HexCoord, Portal};

pub(super) fn resolve_step_move(
    state: &mut SoloState,
    branch: Option<Portal>,
) -> Result<(), SoloError> {
    let SoloPhase::Move {
        actor,
        steps_remaining,
        kind,
        after,
        start_coord,
        hit_hazard_this_move: mut hit_hazard,
        entered_other_hex_this_move: entered_other,
    } = state.phase
    else {
        return Err(SoloError::InvalidPhase("not in Move"));
    };

    let exp = get_actor_explorer(state, actor);
    let outcome = solo_step_explorer(state, exp);
    state.telemetry.total_steps += 1;

    match outcome {
        StepOutcome::DeadEnd | StepOutcome::Void => {
            let is_void = matches!(outcome, StepOutcome::Void);
            hit_hazard = true;
            let ignore = matches!(
                kind,
                MoveKind::Command {
                    ignore_hazards: true,
                }
            );
            if !ignore {
                let ended = on_hazard_hit(state, actor, is_void);
                if ended {
                    return Ok(());
                }
            }
            // Reverse facing on DeadEnd/Void.
            get_actor_explorer_mut(state, actor).facing = exp.facing.flip();
            if is_void
                && !matches!(
                    actor,
                    SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron
                )
                && has_swappable_goal(state, actor)
                && (!state.crossroads_cards.is_empty() || !state.draw_pile.is_empty())
            {
                // Audit Loop 2 H1: record move completion (`turn_moved`, telemetry, idle reset)
                // BEFORE entering `ChooseSwapGoal` so MoveThenPlay/ChoicePerTurn never double-move!
                if record_move_completion(
                    state,
                    actor,
                    kind,
                    start_coord,
                    hit_hazard,
                    entered_other,
                ) {
                    return Ok(());
                }
                state.phase = SoloPhase::ChooseSwapGoal { actor, after };
                return Ok(());
            }
            finish_move(
                state,
                actor,
                kind,
                after,
                start_coord,
                hit_hazard,
                entered_other,
            );
        }
        StepOutcome::Move {
            next,
            entered_coord,
        } => {
            apply_single_step_dest(
                state,
                actor,
                exp.pos.coord,
                next,
                entered_coord,
                steps_remaining,
                kind,
                after,
                start_coord,
                hit_hazard,
                entered_other,
            );
        }
        StepOutcome::Choice { options } => {
            let chosen = if matches!(kind, MoveKind::CursedMarch) {
                deterministic_cursed_branch(options)
            } else {
                branch.unwrap_or(options[0].branch)
            };
            let picked = if options[0].branch == chosen {
                options[0]
            } else {
                options[1]
            };
            apply_single_step_dest(
                state,
                actor,
                exp.pos.coord,
                picked.next,
                picked.entered_coord,
                steps_remaining,
                kind,
                after,
                start_coord,
                hit_hazard,
                entered_other,
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn apply_single_step_dest(
    state: &mut SoloState,
    actor: SoloActor,
    prev_coord: HexCoord,
    next: ExplorerState,
    entered_coord: Option<HexCoord>,
    steps_remaining: u8,
    kind: MoveKind,
    after: AfterSoloMove,
    start_coord: HexCoord,
    hit_hazard: bool,
    mut entered_other: bool,
) {
    *get_actor_explorer_mut(state, actor) = next;

    if let Some(ec) = entered_coord {
        if ec != start_coord {
            entered_other = true;
            reset_actor_idle(state, actor);
        }
        // WakeCollapse queues a triggered hex on exit and collapses it the moment no pawn remains
        // on it — retaining shared hexes cleanly until the final pawn exits!
        match actor {
            SoloActor::Primary => {
                if let Some(tc) = state.primary_triggered_hex.take()
                    && tc != ec
                {
                    queue_wake_collapse(state, tc);
                }
            }
            SoloActor::Partner => {
                let trig = if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                    oy.partner_triggered_hex.take()
                } else {
                    None
                };
                if let Some(tc) = trig
                    && tc != ec
                {
                    queue_wake_collapse(state, tc);
                }
            }
            SoloActor::Hunter(_) => {
                // Player-commanded Hunter movement does NOT devour player's board!
                if !matches!(kind, MoveKind::Command { .. })
                    && !occupied_or_pinned_coords(state).contains(&prev_coord)
                {
                    let sanc = state.is_sanctuary_active()
                        && hex_distance(prev_coord, state.explorer.pos.coord) <= 1;
                    if !sanc && discard_hex_with_stack(state, prev_coord) {
                        state.telemetry.hunter_devours += 1;
                    }
                }
            }
            SoloActor::Rival | SoloActor::Patron => {}
        }
        flush_pending_wake_collapses(state);

        let hunter_struck_explorer =
            matches!(actor, SoloActor::Hunter(_)) && ec == state.explorer.pos.coord;
        let mark_wake = on_hex_entered(state, actor, ec);
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            return;
        }
        if hunter_struck_explorer {
            finish_move(
                state,
                actor,
                kind,
                after,
                start_coord,
                hit_hazard,
                entered_other,
            );
            return;
        }
        if mark_wake {
            match actor {
                SoloActor::Primary => state.primary_triggered_hex = Some(ec),
                SoloActor::Partner => {
                    if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                        oy.partner_triggered_hex = Some(ec);
                    }
                }
                SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {}
            }
        }
    }

    if steps_remaining <= 1 {
        finish_move(
            state,
            actor,
            kind,
            after,
            start_coord,
            hit_hazard,
            entered_other,
        );
    } else {
        state.phase = SoloPhase::Move {
            actor,
            steps_remaining: steps_remaining - 1,
            kind,
            after,
            start_coord,
            hit_hazard_this_move: hit_hazard,
            entered_other_hex_this_move: entered_other,
        };
    }
}

/// Records telemetry, idle/restless updates, and `turn_moved = true` for a completed Move phase.
/// Returns `true` if Restless Labyrinth triggered `GameOver`.
fn record_move_completion(
    state: &mut SoloState,
    actor: SoloActor,
    kind: MoveKind,
    start_coord: HexCoord,
    hit_hazard: bool,
    entered_other: bool,
) -> bool {
    if matches!(kind, MoveKind::Normal)
        && !matches!(
            actor,
            SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron
        )
    {
        state.telemetry.total_move_phases += 1;
        let end_coord = get_actor_explorer(state, actor).pos.coord;
        if end_coord == start_coord {
            state.telemetry.zero_exit_move_phases += 1;
            // Audit Loop 5 [HIGH-4]: zero-penalty Wall/Void bumps in PatronTour cannot reset
            // Restless idle turns to camp stationary waiting for the camera to sweep around!
            let count_as_idle = !entered_other
                && (!hit_hazard || matches!(state.mode, ArchetypeState::PatronTour(_)));
            if count_as_idle {
                state.telemetry.pure_rotary_move_phases += 1;
                let idle = match actor {
                    SoloActor::Primary => {
                        if state.primary_last_idle_coord == Some(end_coord) {
                            state.primary_idle_turns = state.primary_idle_turns.saturating_add(1);
                        } else {
                            state.primary_idle_turns = 1;
                            state.primary_last_idle_coord = Some(end_coord);
                        }
                        state.primary_idle_turns
                    }
                    SoloActor::Partner => {
                        if state.partner_last_idle_coord == Some(end_coord) {
                            state.partner_idle_turns = state.partner_idle_turns.saturating_add(1);
                        } else {
                            state.partner_idle_turns = 1;
                            state.partner_last_idle_coord = Some(end_coord);
                        }
                        state.partner_idle_turns
                    }
                    SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => 0,
                };
                // Only penalize on 2+ consecutive pure-rotary moves on the SAME hex!
                if idle >= 2 {
                    state.telemetry.stall_rotary_move_phases += 1;
                    reset_actor_idle(state, actor);
                    on_restless_violation(state);
                    if matches!(state.phase, SoloPhase::GameOver { .. }) {
                        return true;
                    }
                }
            } else {
                reset_actor_idle(state, actor);
            }
        } else {
            reset_actor_idle(state, actor);
        }
        state.turn_moved = true;
    }
    false
}

fn finish_move(
    state: &mut SoloState,
    actor: SoloActor,
    kind: MoveKind,
    after: AfterSoloMove,
    start_coord: HexCoord,
    hit_hazard: bool,
    entered_other: bool,
) {
    // Under `ShadowPredatorMode::TheGaze`, `COMMAND` leaves Hunter's arrow pointing away from Explorer!
    if let SoloActor::Hunter(hi) = actor
        && matches!(
            state.config.archetype,
            SoloArchetypeConfig::ShadowHunt {
                predator_mode: ShadowPredatorMode::TheGaze,
                ..
            }
        )
        && let ArchetypeState::ShadowHunt(sh) = &mut state.mode
        && let Some(h) = sh.hunters.get_mut(hi as usize)
    {
        let hc = h.pos.pos.coord;
        let ec = state.explorer.pos.coord;
        let playmat = state.config.common.board.playmat_spec();
        if let Some(&away_edge) = ALL_EDGES
            .iter()
            .max_by_key(|&&e| hex_distance(resolve_outer_neighbor(hc, e, playmat).0, ec))
        {
            h.gaze_edge = away_edge;
            h.gaze_locked_this_turn = true;
        }
    }
    if record_move_completion(state, actor, kind, start_coord, hit_hazard, entered_other) {
        return;
    }
    resume_after_move(state, after);
}
