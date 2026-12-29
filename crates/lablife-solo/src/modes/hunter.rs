use super::dispatch::active_goal_power_mask;
use crate::board::{
    choose_hunter_branch, discard_hex_with_stack, find_hunter_relocation,
    find_hunter_relocation_min_dist, first_valid_explorer_on, flush_pending_wake_collapses,
    is_on_sightline, occupied_or_pinned_coords, solo_step_explorer, step_sightline_hex,
};
use crate::cards::draw_top;
use crate::config::{
    HunterMotion, HunterRelocation, ShadowPredatorMode, SoloArchetypeConfig, StrikeSeverity,
};
use crate::types::{
    ArchetypeState, SoloActor, SoloDefeatReason, SoloOutcome, SoloPhase, SoloState,
};
use lablife_rules::graph::{StepOutcome, resolve_outer_neighbor};
use lablife_rules::hex::{ALL_EDGES, hex_distance};
use lablife_rules::types::ExplorerState;

/// Helper building occupied coords excluding `hunter_idx` itself so a 2-card board never
/// forces `find_hunter_relocation` to co-locate the Hunter onto `explorer_coord` (Audit Loop 3 L3).
fn other_hunter_and_exp_coords(state: &SoloState, hunter_idx: usize) -> crate::board::CoordSet8 {
    let mut coords = crate::board::CoordSet8::new();
    coords.push(state.explorer.pos.coord);
    if let ArchetypeState::ShadowHunt(sh) = &state.mode {
        for (i, h) in sh.hunters.iter().enumerate() {
            if i != hunter_idx {
                coords.push(h.pos.pos.coord);
            }
        }
    }
    coords
}

/// Resolves a Hunter strike. Returns `true` iff the strike actually landed (not Sanctuary-absorbed).
pub(super) fn apply_hunter_strike(
    state: &mut SoloState,
    hunter_idx: usize,
    severity: StrikeSeverity,
    relocation: HunterRelocation,
    prev_hunter_pos: Option<ExplorerState>,
) -> bool {
    let exp_coord = state.explorer.pos.coord;
    if state.is_sanctuary_active() {
        // Sanctuary absorbs strike — only bounce if Hunter is actually co-located on Explorer's hex!
        let cur_on_exp = matches!(
            &state.mode,
            ArchetypeState::ShadowHunt(sh)
                if sh.hunters.get(hunter_idx).is_some_and(|h| h.pos.pos.coord == exp_coord)
        );
        if !cur_on_exp {
            return false;
        }
        let restored = prev_hunter_pos
            .filter(|p| p.pos.coord != exp_coord && state.board.contains_key(&p.pos.coord))
            .map(|p| ExplorerState {
                pos: p.pos,
                facing: p.facing.flip(),
            });
        if let Some(rp) = restored {
            if let ArchetypeState::ShadowHunt(sh) = &mut state.mode
                && let Some(h) = sh.hunters.get_mut(hunter_idx)
            {
                h.pos = rp;
            }
            return false;
        }
        let others = other_hunter_and_exp_coords(state, hunter_idx);
        let bounce_pos = find_hunter_relocation(state, exp_coord, 0, others.as_slice(), false);
        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode
            && let Some(h) = sh.hunters.get_mut(hunter_idx)
        {
            if let Some(bp) = bounce_pos {
                h.pos = ExplorerState {
                    pos: bp.pos,
                    facing: bp.facing.flip(),
                };
            } else {
                h.pos.facing = h.pos.facing.flip();
            }
        }
        return false;
    }
    state.telemetry.hunter_strikes += 1;
    let mut burn_cards = 0usize;
    let mut defeated = false;
    if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
        match severity {
            StrikeSeverity::InstantLoss => defeated = true,
            StrikeSeverity::OneTorchOnly => {
                sh.torches = sh.torches.saturating_sub(1);
                defeated = sh.torches == 0;
            }
            StrikeSeverity::OneTorchMinus1 => {
                sh.torches = sh.torches.saturating_sub(1);
                sh.points = (sh.points - 1).max(0);
                defeated = sh.torches == 0;
            }
            StrikeSeverity::OneTorchBurn1Card => {
                sh.torches = sh.torches.saturating_sub(1);
                burn_cards = 1;
                defeated = sh.torches == 0;
            }
            StrikeSeverity::OneTorchBurn2Cards => {
                sh.torches = sh.torches.saturating_sub(1);
                burn_cards = 2;
                defeated = sh.torches == 0;
            }
        }
    }
    for _ in 0..burn_cards {
        if let Some(c) = draw_top(state) {
            state.discard_pile.push(c);
        }
    }
    if defeated {
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Defeat(SoloDefeatReason::HunterCapture),
        };
        return true;
    }
    // Relocate or stun Hunter per `HunterRelocation` (fixes farthest-hex teleport bug!).
    match relocation {
        HunterRelocation::Farthest => {
            let others = other_hunter_and_exp_coords(state, hunter_idx);
            let new_pos = find_hunter_relocation(state, exp_coord, 0, others.as_slice(), true);
            if let (Some(np), ArchetypeState::ShadowHunt(sh)) = (new_pos, &mut state.mode)
                && let Some(h) = sh.hunters.get_mut(hunter_idx)
            {
                h.pos = np;
            }
        }
        HunterRelocation::ClosestMinDist3 => {
            let others = other_hunter_and_exp_coords(state, hunter_idx);
            let new_pos = find_hunter_relocation_min_dist(state, exp_coord, 3, others.as_slice());
            if let (Some(np), ArchetypeState::ShadowHunt(sh)) = (new_pos, &mut state.mode)
                && let Some(h) = sh.hunters.get_mut(hunter_idx)
            {
                h.pos = np;
            }
        }
        HunterRelocation::StayPutStun1 => {
            let cur_on_exp = matches!(
                &state.mode,
                ArchetypeState::ShadowHunt(sh)
                    if sh.hunters.get(hunter_idx).is_some_and(|h| h.pos.pos.coord == exp_coord)
            );
            if cur_on_exp {
                let restored = prev_hunter_pos
                    .filter(|p| p.pos.coord != exp_coord && state.board.contains_key(&p.pos.coord));
                let fallback = if restored.is_none() {
                    let others = other_hunter_and_exp_coords(state, hunter_idx);
                    find_hunter_relocation(state, exp_coord, 0, others.as_slice(), false)
                } else {
                    None
                };
                if let (Some(np), ArchetypeState::ShadowHunt(sh)) =
                    (restored.or(fallback), &mut state.mode)
                    && let Some(h) = sh.hunters.get_mut(hunter_idx)
                {
                    h.pos = np;
                }
            }
            if let ArchetypeState::ShadowHunt(sh) = &mut state.mode
                && let Some(h) = sh.hunters.get_mut(hunter_idx)
            {
                h.stunned = true;
            }
        }
    }
    true
}

pub(super) fn run_hunter_phase(
    state: &mut SoloState,
    motion: HunterMotion,
    hunger_ambush: bool,
    severity: StrikeSeverity,
    relocation: HunterRelocation,
    predator_mode: ShadowPredatorMode,
) -> bool {
    let playmat = state.config.common.board.playmat_spec();
    let loud = state.turn_loud || state.turn_score_gained >= 2;
    let sanc = state.is_sanctuary_active();
    let mut skip_hunter = [false; 4];
    let mut gaze_locked = [false; 4];
    let hunter_count = if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
        sh.dared_this_turn = false;
        sh.dared_bounty_this_turn = false;
        sh.dare_bounty_paid_goals.clear();
        sh.banked_this_turn = false;
        for (i, h) in sh.hunters.iter_mut().enumerate().take(4) {
            let was_stunned = h.stunned;
            h.stunned = false;
            skip_hunter[i] = h.command_moved_this_turn || was_stunned;
            gaze_locked[i] = h.gaze_locked_this_turn;
            h.command_moved_this_turn = false;
            h.gaze_locked_this_turn = false;
        }
        sh.hunters.len()
    } else {
        return false;
    };

    match motion {
        HunterMotion::PathFollow {
            quiet_steps,
            surge_steps,
        } => {
            let steps = if loud { surge_steps } else { quiet_steps };
            for hi in 0..hunter_count {
                if hi < 4 && skip_hunter[hi] {
                    continue;
                }
                let mut exited_any = false;
                let mut voided = false;
                let mut hit_explorer_prev: Option<ExplorerState> = None;
                for _ in 0..steps {
                    let h_pos = if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                        sh.hunters[hi].pos
                    } else {
                        return false;
                    };
                    let outcome = solo_step_explorer(state, h_pos);
                    let (next_pos, entered) = match outcome {
                        StepOutcome::Move {
                            next,
                            entered_coord,
                        } => (next, entered_coord),
                        StepOutcome::Choice { options } => {
                            let chosen = choose_hunter_branch(
                                &state.board,
                                playmat,
                                h_pos.pos.coord,
                                state.explorer.pos.coord,
                                options,
                            );
                            let picked = if options[0].branch == chosen {
                                options[0]
                            } else {
                                options[1]
                            };
                            (picked.next, picked.entered_coord)
                        }
                        StepOutcome::DeadEnd => {
                            if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                                sh.hunters[hi].pos.facing = sh.hunters[hi].pos.facing.flip();
                            }
                            continue;
                        }
                        StepOutcome::Void => {
                            voided = true;
                            break;
                        }
                    };
                    let prev_coord = h_pos.pos.coord;
                    if let Some(ec) = entered {
                        if ec == state.explorer.pos.coord && sanc {
                            // Sanctuary repels the Hunter before it occupies Explorer's hex or devours prev_coord!
                            hit_explorer_prev = Some(h_pos);
                            break;
                        }
                        exited_any = true;
                        // Move hunter onto `next_pos`.
                        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                            sh.hunters[hi].pos = next_pos;
                        }
                        // Devour exited tile if uninhabited by ANY pawn and not Sanctuary-warded.
                        let other_pawn_on_prev =
                            occupied_or_pinned_coords(state).contains(&prev_coord);
                        let warded =
                            sanc && hex_distance(prev_coord, state.explorer.pos.coord) <= 1;
                        if !other_pawn_on_prev
                            && !warded
                            && discard_hex_with_stack(state, prev_coord)
                        {
                            state.telemetry.hunter_devours += 1;
                        }
                        flush_pending_wake_collapses(state);
                        if ec == state.explorer.pos.coord {
                            hit_explorer_prev = Some(h_pos);
                            break;
                        }
                    } else if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                        sh.hunters[hi].pos = next_pos;
                    }
                }

                if let Some(prev_pos) = hit_explorer_prev {
                    if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                        sh.hunters[hi].idle_turns = 0;
                    }
                    apply_hunter_strike(state, hi, severity, relocation, Some(prev_pos));
                    if matches!(state.phase, SoloPhase::GameOver { .. }) {
                        return true;
                    }
                } else {
                    let trigger_ambush = if voided {
                        true
                    } else if exited_any {
                        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                            sh.hunters[hi].idle_turns = 0;
                        }
                        false
                    } else {
                        let idle = if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                            sh.hunters[hi].idle_turns = sh.hunters[hi].idle_turns.saturating_add(1);
                            sh.hunters[hi].idle_turns
                        } else {
                            0
                        };
                        hunger_ambush && idle >= 2
                    };
                    if trigger_ambush {
                        if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                            sh.hunters[hi].idle_turns = 0;
                        }
                        state.telemetry.hunter_ambushes += 1;
                        let goal_mask = active_goal_power_mask(state);
                        let cur_coord = if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                            sh.hunters[hi].pos.pos.coord
                        } else {
                            return false;
                        };
                        let mut others = occupied_or_pinned_coords(state);
                        others.push(cur_coord);
                        if let Some(new_pos) = find_hunter_relocation(
                            state,
                            state.explorer.pos.coord,
                            goal_mask,
                            others.as_slice(),
                            false,
                        ) {
                            if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                                sh.hunters[hi].pos = new_pos;
                            }
                            let warded =
                                sanc && hex_distance(cur_coord, state.explorer.pos.coord) <= 1;
                            let other_on_cur =
                                occupied_or_pinned_coords(state).contains(&cur_coord);
                            if !other_on_cur && !warded && discard_hex_with_stack(state, cur_coord)
                            {
                                state.telemetry.hunter_devours += 1;
                            }
                            flush_pending_wake_collapses(state);
                        }
                    }
                }
            }
        }
        HunterMotion::WallPhaseHalfPerTurn
        | HunterMotion::LoudTriggeredOneHex
        | HunterMotion::AlwaysOneHexToward
        | HunterMotion::ScoreTriggeredOneHex
        | HunterMotion::ClockworkPursue => {
            let is_loud_step = match motion {
                HunterMotion::WallPhaseHalfPerTurn => {
                    if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                        sh.wall_phase_parity = !sh.wall_phase_parity;
                        sh.wall_phase_parity
                    } else {
                        false
                    }
                }
                HunterMotion::LoudTriggeredOneHex => {
                    state.turn_loud || state.turn_score_gained >= 1
                }
                HunterMotion::AlwaysOneHexToward | HunterMotion::ClockworkPursue => true,
                HunterMotion::ScoreTriggeredOneHex => state.turn_score_gained >= 1,
                HunterMotion::PathFollow { .. } => false,
            };
            let exp_coord = state.explorer.pos.coord;
            let exp_on_scored_hex =
                state.has_actor_scored_coord_this_turn(SoloActor::Primary, exp_coord);

            for hi in 0..hunter_count {
                if hi < 4 && skip_hunter[hi] {
                    continue;
                }
                let (h_pos, mislead, mut h_gaze) =
                    if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                        (
                            sh.hunters[hi].pos,
                            sh.hunters[hi].mislead_edge.take(),
                            sh.hunters[hi].gaze_edge,
                        )
                    } else {
                        return false;
                    };
                let h_coord = h_pos.pos.coord;
                let mut other_hunters = crate::board::CoordSet8::new();
                if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                    for (oi, oh) in sh.hunters.iter().enumerate() {
                        if oi != hi {
                            other_hunters.push(oh.pos.pos.coord);
                        }
                    }
                }

                let mut struck_this_hunter = false;
                if is_loud_step {
                    // Honor Charm mislead direction first if occupied & free of other hunters!
                    let forced_adj = mislead.and_then(|edge| {
                        let (nc, cont_e) = step_sightline_hex(h_coord, edge, playmat);
                        (state.board.contains_key(&nc) && !other_hunters.contains(&nc))
                            .then_some((cont_e, nc))
                    });
                    // Wave-4.5: ClockworkPursue marches straight along Gaze arrow if occupied, else
                    // pivots clockwise to closest occupied neighbor; ALL homing modes break ties
                    // 100% physically clockwise from the Hunter's Gaze arrow (ZERO axial `(q, r)` ties!).
                    let clockwork_fwd = (motion == HunterMotion::ClockworkPursue)
                        .then(|| {
                            let (nc, cont_e) = step_sightline_hex(h_coord, h_gaze, playmat);
                            (state.board.contains_key(&nc) && !other_hunters.contains(&nc))
                                .then_some((cont_e, nc))
                        })
                        .flatten();
                    let best_adj = forced_adj.or(clockwork_fwd).or_else(|| {
                        ALL_EDGES
                            .iter()
                            .map(|&e| {
                                let (c, cont_e) = step_sightline_hex(h_coord, e, playmat);
                                (e, cont_e, c)
                            })
                            .filter(|(_, _, c)| {
                                state.board.contains_key(c) && !other_hunters.contains(c)
                            })
                            .min_by_key(|&(e, _, c)| {
                                (hex_distance(c, exp_coord), (e + 6 - h_gaze) % 6)
                            })
                            .map(|(_, cont_e, c)| (cont_e, c))
                    });
                    if let Some((step_edge, nc)) = best_adj
                        && let Some(np) = first_valid_explorer_on(&state.board, &state.cards, nc)
                    {
                        if !(hi < 4 && gaze_locked[hi]) {
                            h_gaze = step_edge;
                        }
                        if nc == exp_coord {
                            if !sanc && let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                                sh.hunters[hi].pos = np;
                                sh.hunters[hi].gaze_edge = h_gaze;
                            }
                            flush_pending_wake_collapses(state);
                            apply_hunter_strike(state, hi, severity, relocation, Some(h_pos));
                            flush_pending_wake_collapses(state);
                            if matches!(state.phase, SoloPhase::GameOver { .. }) {
                                return true;
                            }
                            struck_this_hunter = true;
                        } else if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                            sh.hunters[hi].pos = np;
                            sh.hunters[hi].gaze_edge = h_gaze;
                            flush_pending_wake_collapses(state);
                        }
                    }
                } else if predator_mode == ShadowPredatorMode::BloodScentGoalProwl {
                    // Quiet Goal Prowl: step 1 occupied hex toward nearest Goal-matching board hex (never onto Explorer).
                    let goal_mask = active_goal_power_mask(state);
                    let target_goal_coord = if goal_mask != 0 {
                        state
                            .board
                            .values()
                            .filter(|p| {
                                p.coord != h_coord
                                    && (state.cards[(p.card_id as usize) - 1].power_mask()
                                        & goal_mask)
                                        != 0
                            })
                            .map(|p| p.coord)
                            .min_by_key(|&c| {
                                (
                                    hex_distance(h_coord, c),
                                    hex_distance(exp_coord, c),
                                    c.q,
                                    c.r,
                                )
                            })
                    } else {
                        None
                    };
                    if let Some(tg) = target_goal_coord {
                        let forced_adj = mislead.and_then(|edge| {
                            let (nc, _) = resolve_outer_neighbor(h_coord, edge, playmat);
                            (state.board.contains_key(&nc)
                                && nc != exp_coord
                                && !other_hunters.contains(&nc))
                            .then_some(nc)
                        });
                        let best_adj = forced_adj.or_else(|| {
                            ALL_EDGES
                                .iter()
                                .map(|&e| resolve_outer_neighbor(h_coord, e, playmat).0)
                                .filter(|c| {
                                    state.board.contains_key(c)
                                        && *c != exp_coord
                                        && !other_hunters.contains(c)
                                })
                                .min_by_key(|c| {
                                    (hex_distance(*c, tg), hex_distance(*c, exp_coord), c.q, c.r)
                                })
                        });
                        if let Some(nc) = best_adj
                            && let Some(np) =
                                first_valid_explorer_on(&state.board, &state.cards, nc)
                            && let ArchetypeState::ShadowHunt(sh) = &mut state.mode
                        {
                            sh.hunters[hi].pos = np;
                            flush_pending_wake_collapses(state);
                        }
                    }
                }

                if struck_this_hunter {
                    continue;
                }

                // Post-step Wave-2 predator strike geometry!
                let cur_h_coord = if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                    sh.hunters[hi].pos.pos.coord
                } else {
                    return false;
                };
                match predator_mode {
                    ShadowPredatorMode::Classic => {}
                    ShadowPredatorMode::BloodScent | ShadowPredatorMode::BloodScentGoalProwl => {
                        if is_loud_step
                            && exp_on_scored_hex
                            && hex_distance(cur_h_coord, exp_coord) == 1
                        {
                            let landed = apply_hunter_strike(state, hi, severity, relocation, None);
                            if landed && let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                                sh.blood_scent_strikes += 1;
                            }
                            if matches!(state.phase, SoloPhase::GameOver { .. }) {
                                return true;
                            }
                        }
                    }
                    ShadowPredatorMode::TheGaze => {
                        // Straight contiguous occupied-hex LOS along `h_gaze` (empty hex blocks LOS!).
                        let skip_charge = matches!(
                            state.config.archetype,
                            SoloArchetypeConfig::ShadowHunt {
                                gaze_dare: true,
                                ..
                            }
                        );
                        if let Some(dist) =
                            is_on_sightline(&state.board, cur_h_coord, h_gaze, exp_coord, playmat)
                        {
                            let mut prev_occupied = cur_h_coord;
                            let mut charge_edge = h_gaze;
                            for _ in 1..dist {
                                (prev_occupied, charge_edge) =
                                    step_sightline_hex(prev_occupied, charge_edge, playmat);
                            }
                            if !skip_charge
                                && !sanc
                                && prev_occupied != cur_h_coord
                                && !other_hunters.contains(&prev_occupied)
                                && let Some(charge_pos) = first_valid_explorer_on(
                                    &state.board,
                                    &state.cards,
                                    prev_occupied,
                                )
                                && let ArchetypeState::ShadowHunt(sh) = &mut state.mode
                            {
                                sh.hunters[hi].pos = charge_pos;
                                sh.hunters[hi].gaze_edge = charge_edge;
                                flush_pending_wake_collapses(state);
                            }
                            let landed = apply_hunter_strike(state, hi, severity, relocation, None);
                            flush_pending_wake_collapses(state);
                            if landed && let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                                sh.gaze_strikes += 1;
                            }
                            if matches!(state.phase, SoloPhase::GameOver { .. }) {
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }
    false
}
