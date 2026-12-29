use crate::agents::value::evaluate_state_lexicographic;
use crate::encoder::{causal_persona_target_mask, exact_entry_points_at, quick_step_branch_score};
use lablife_rules::graph::{
    BoardOverlay2, card_outer_portal_mask, resolve_outer_neighbor, rotate_portal_mask,
};
use lablife_rules::hex::hex_distance;
use lablife_rules::types::HexCoord;
use lablife_solo::board::{is_on_sightline, sightline_ray};
use lablife_solo::config::{OtherYouSynergy, PatronScoring, SoloArchetypeConfig};
use lablife_solo::engine::{apply_action, apply_action_mut, get_legal_actions};
use lablife_solo::types::{
    ArchetypeState, SoloAction, SoloOutcome, SoloPhase, SoloState, SplitMix64,
};

/// Immediate 1-action observable score used by `GreedyAgent` (for non-`PlayCard` phases) and fast rollouts.
pub(super) fn greedy_action_score(state: &SoloState, action: SoloAction) -> f32 {
    // `[HIGH-5]` Zero-clone fork-aware branch evaluator (eliminates 100%-tied `s0 == s1` on Forks!).
    if let SoloAction::StepMove { branch } = action
        && matches!(state.phase, SoloPhase::Move { .. })
    {
        return quick_step_branch_score(state, branch);
    }
    let Ok(next) = apply_action(state, action) else {
        return -2.0;
    };
    let mut s = evaluate_state_lexicographic(&next);
    if let SoloAction::ChooseLead { primary } = action
        && let (
            SoloArchetypeConfig::TheOtherYou {
                goal_entries_to_bank,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) = (&state.config.archetype, &state.mode)
    {
        // Audit Loop 3 H4: break `ChooseLead` ties toward the lagging Twin (never hard-starve Twin B!).
        let pa = oy.banked_a.len() * (*goal_entries_to_bank as usize) + usize::from(oy.hits_a);
        let pb = oy.banked_b.len() * (*goal_entries_to_bank as usize) + usize::from(oy.hits_b);
        let lag_a = oy.goal_a.is_some() && (pa < pb || oy.goal_b.is_none());
        let lag_b = oy.goal_b.is_some() && (pb < pa || oy.goal_a.is_none());
        if (primary && lag_a) || (!primary && lag_b) {
            s += 0.025;
        } else if pa == pb && ((state.turn % 2 == 1) == primary) {
            s += 0.01;
        }
    }
    if let SoloAction::PlayCard { card_id, coord, .. } = action {
        let gm = lablife_solo::modes::active_goal_power_mask(state);
        if (state.card(card_id).power_mask() & gm) != 0 {
            s += 0.03;
        }
        // Wave-5 S5 / O5 bank-time Persona priority in `greedy_action_score`!
        if matches!(
            state.config.archetype,
            SoloArchetypeConfig::ShadowHunt {
                stalker_stun_on_match: true,
                ..
            } | SoloArchetypeConfig::TheOtherYou {
                muse_on_bank: true,
                ..
            }
        ) {
            let cpm = causal_persona_target_mask(state);
            if cpm != 0 && (state.card(card_id).power_mask() & cpm) != 0 {
                s += 0.05;
            }
        }
        if let (
            SoloArchetypeConfig::PatronTour {
                taste_bonus_pts, ..
            },
            ArchetypeState::PatronTour(pt),
        ) = (&state.config.archetype, &state.mode)
            && let Some(tp) = pt.taste_persona
        {
            let tp_mask = state.card(tp).power_mask();
            let taste_comm_mask = pt
                .commissions
                .iter()
                .flatten()
                .map(|&cid| state.card(cid).power_mask())
                .filter(|&m| (m & tp_mask) != 0)
                .fold(0u16, |acc, m| acc | m);
            if (state.card(card_id).power_mask() & taste_comm_mask) != 0 {
                s += 0.02 * f32::from(*taste_bonus_pts);
            }
        }
        if hex_distance(coord, state.explorer.pos.coord) == 1 {
            s += 0.02;
        }
    }
    if let SoloAction::PowerPhilosophy { hand_card_id, .. } = action {
        match (&state.config.archetype, &state.mode) {
            (
                SoloArchetypeConfig::ShadowHunt {
                    stalker_stun_on_match: true,
                    ..
                },
                ArchetypeState::ShadowHunt(sh),
            ) => {
                if let Some(sp) = sh.stalker_persona
                    && (state.card(hand_card_id).power_mask() & state.card(sp).power_mask()) != 0
                {
                    s += 0.05;
                }
            }
            (
                SoloArchetypeConfig::TheOtherYou {
                    muse_on_bank: true, ..
                },
                ArchetypeState::OtherYou(oy),
            ) => {
                if let Some(mp) = oy.mentor_persona
                    && (state.card(hand_card_id).power_mask() & state.card(mp).power_mask()) != 0
                {
                    s += 0.05;
                }
            }
            _ => {}
        }
    }
    let playmat = state.config.common.board.playmat_spec();
    if let SoloAction::PowerCharmHunterDir { hunter_idx, edge } = action {
        match (&state.config.archetype, &state.mode) {
            (
                SoloArchetypeConfig::PatronTour {
                    scoring,
                    taste_bonus_pts,
                    ..
                },
                ArchetypeState::PatronTour(pt),
            ) => {
                let comm_mask = pt
                    .commissions
                    .iter()
                    .flatten()
                    .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
                // Carbon High `[solo-v7b]` Point #2: Panorama-scaled (`dist.min(cap)` + Taste)
                // & proximity-aware `PowerCharmHunterDir` scoring in `greedy_action_score`!
                let pc = pt.patron.pos.coord;
                let exp_c = state.explorer.pos.coord;
                let patron_mask = state
                    .board
                    .get(&pc)
                    .map_or(0u16, |p| state.card(p.card_id).power_mask());
                let taste_mask = pt
                    .taste_persona
                    .map_or(0u16, |tp| state.card(tp).power_mask());
                let (ray, _) = sightline_ray(&state.board, pc, edge, playmat);
                let mut best_near = 0u8;
                let mut best_any = 0u8;
                for (ri, &c) in ray.as_slice().iter().enumerate() {
                    let dist = (ri + 1) as u8;
                    let Some(p) = state.board.get(&c) else {
                        continue;
                    };
                    let cm = state.card(p.card_id).power_mask();
                    if (cm & comm_mask) == 0 {
                        continue;
                    }
                    let mut c_best = 0u8;
                    for &cid in pt.commissions.iter().flatten() {
                        let c_m = state.card(cid).power_mask();
                        if (cm & c_m) == 0 {
                            continue;
                        }
                        let is_dual = *scoring == PatronScoring::DualLens
                            && (patron_mask & c_m) != 0
                            && ((cm | patron_mask) & c_m) == c_m;
                        let base = match scoring {
                            PatronScoring::StrictSightline => {
                                if dist >= 2 {
                                    2u8
                                } else {
                                    1u8
                                }
                            }
                            PatronScoring::DualLens => {
                                if is_dual {
                                    3u8
                                } else if dist >= 2 {
                                    2u8
                                } else {
                                    1u8
                                }
                            }
                            PatronScoring::DistanceScaled { cap } => dist.min(*cap).max(1),
                        };
                        let is_taste = taste_mask != 0 && (c_m & taste_mask) != 0;
                        c_best = c_best.max(base + if is_taste { *taste_bonus_pts } else { 0 });
                    }
                    best_any = best_any.max(c_best);
                    if hex_distance(exp_c, c) <= 2 {
                        best_near = best_near.max(c_best);
                    }
                }
                s += f32::from(best_near) * 0.045 + f32::from(best_any) * 0.015;
            }
            (
                SoloArchetypeConfig::UsurpersWake {
                    auditor_spotlight,
                    rival_race_target,
                    ..
                },
                ArchetypeState::UsurpersWake(uw),
            ) if uw.rival_pawn.is_some() => {
                // Audit Loop 5 [HIGH-1] + Wave-3.5 [HIGH-1]: break CHARM edge ties intelligently
                // for both Spotlight Heist offense AND fast-Rival steal defense!
                let rp = uw.rival_pawn.unwrap_or(state.explorer);
                let open_mask = uw
                    .slots
                    .iter()
                    .flatten()
                    .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
                let exp_c = state.explorer.pos.coord;
                let (fwd, _) = resolve_outer_neighbor(rp.pos.coord, edge, playmat);
                if *auditor_spotlight {
                    let (ray, _) = sightline_ray(&state.board, rp.pos.coord, edge, playmat);
                    let hits = ray
                        .as_slice()
                        .iter()
                        .filter(|&&c| {
                            state.board.get(&c).is_some_and(|p| {
                                (state.card(p.card_id).power_mask() & open_mask) != 0
                            })
                        })
                        .count();
                    if !state.turn_moved {
                        s += (hits.min(3) as f32) * 0.03;
                    }
                    if state.turn_moved
                        && !state.is_sanctuary_active()
                        && is_on_sightline(&state.board, rp.pos.coord, edge, exp_c, playmat)
                            .is_some()
                    {
                        s -= 0.14;
                    }
                    let rt = rival_race_target.map_or(8usize, usize::from);
                    let urgent_def = state.turn_moved || uw.rival_claimed.len() + 2 >= rt;
                    if urgent_def {
                        if !state.board.contains_key(&fwd)
                            || (fwd == exp_c && state.is_sanctuary_active())
                        {
                            s += 0.045;
                        } else if let Some(fp) = state.board.get(&fwd)
                            && (state.card(fp.card_id).power_mask() & open_mask) != 0
                        {
                            s -= 0.055;
                        }
                    }
                } else if !state.board.contains_key(&fwd) || fwd == exp_c {
                    s += 0.04; // Aim Rival into empty void / blocked hex to stall it!
                } else if let Some(fp) = state.board.get(&fwd)
                    && (state.card(fp.card_id).power_mask() & open_mask) != 0
                {
                    s -= 0.06; // Never aim Rival straight onto an open Contract!
                }
            }
            (SoloArchetypeConfig::ShadowHunt { gaze_dare, .. }, ArchetypeState::ShadowHunt(sh)) => {
                if let Some(h) = sh.hunters.get(hunter_idx as usize) {
                    let hc = h.pos.pos.coord;
                    let exp_c = state.explorer.pos.coord;
                    let hits_exp =
                        is_on_sightline(&state.board, hc, edge, exp_c, playmat).is_some();
                    if state.turn_moved && hits_exp && !state.is_sanctuary_active() {
                        s -= 0.16;
                    } else if *gaze_dare && !state.turn_moved {
                        let gm = lablife_solo::modes::active_goal_power_mask(state);
                        let (ray, _) = sightline_ray(&state.board, hc, edge, playmat);
                        let near_goals = ray
                            .as_slice()
                            .iter()
                            .filter(|&&c| {
                                hex_distance(exp_c, c) <= 3
                                    && state.board.get(&c).is_some_and(|p| {
                                        (state.card(p.card_id).power_mask() & gm) != 0
                                    })
                            })
                            .count();
                        s += (near_goals.min(2) as f32) * 0.03;
                    } else {
                        let (fwd, _) = resolve_outer_neighbor(hc, edge, playmat);
                        let cur_d = hex_distance(hc, exp_c);
                        if !state.board.contains_key(&fwd) || hex_distance(fwd, exp_c) > cur_d {
                            s += 0.025;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if let SoloAction::ChoosePower { power } = action
        && !matches!(
            power,
            lablife_rules::types::Power::Curiosity
                | lablife_rules::types::Power::Charm
                | lablife_rules::types::Power::Command
        )
    {
        s += 0.01;
    } else if let SoloAction::ChoosePower {
        power: lablife_rules::types::Power::Charm | lablife_rules::types::Power::Command,
    } = action
    {
        // Only reward picking `Charm`/`Command` when its best concrete target beats `DeclinePower`!
        let decline_v = evaluate_state_lexicographic(state);
        let targets = get_legal_actions(&next, 12);
        let best_t = targets
            .iter()
            .map(|&t| greedy_action_score(&next, t))
            .fold(f32::NEG_INFINITY, f32::max);
        if best_t > decline_v + 0.005 {
            s = best_t;
        } else {
            s = decline_v - 0.02;
        }
    }
    s
}

#[inline]
pub(super) fn rollout_eval_pair(state: &SoloState) -> (f32, f32) {
    let z = evaluate_state_lexicographic(state);
    let pwin = match state.phase {
        SoloPhase::GameOver {
            outcome: SoloOutcome::Victory,
        } => 1.0,
        SoloPhase::GameOver {
            outcome: SoloOutcome::Defeat(_),
        } => 0.0,
        SoloPhase::ChooseLead
        | SoloPhase::ChooseTurnOrder
        | SoloPhase::PlayCard { .. }
        | SoloPhase::ChoosePower { .. }
        | SoloPhase::ResolvePower { .. }
        | SoloPhase::Move { .. }
        | SoloPhase::ChooseSwapGoal { .. }
        | SoloPhase::ChooseLuckDiscard { .. } => ((z + 0.75) / 1.50).clamp(0.06, 0.94),
    };
    (z, pwin)
}

/// Ultra-fast zero-clone placement heuristic used inside `fast_rollout` (`[HIGH-5]`):
/// eliminates >85% of `SoloState::clone()` heap allocations per ISMCTS move while scoring exact
/// goal/vista/heist points, Explorer proximity, portal richness, and Sightline alignment!
#[inline]
fn fast_rollout_play_score(state: &SoloState, card_id: u16, coord: HexCoord, rot: u8) -> f32 {
    let cm = state.card(card_id).power_mask();
    let gm = lablife_solo::modes::active_goal_power_mask(state);
    let ov = BoardOverlay2::single_placed(coord, card_id, rot);
    let mut s = 0.0f32;
    let pts = exact_entry_points_at(state, cm, coord, ov, gm, 0);
    s += f32::from(pts) * 0.14;
    let d_exp = hex_distance(coord, state.explorer.pos.coord);
    if d_exp == 1 {
        s += 0.10;
    } else {
        s += 0.05 / f32::from(d_exp.max(1));
    }
    let wmask = rotate_portal_mask(card_outer_portal_mask(&state.cards, card_id), rot);
    s += (wmask.count_ones() as f32) * 0.015;
    let playmat = state.config.common.board.playmat_spec();
    if let ArchetypeState::PatronTour(pt) = &state.mode {
        let (ray, ext) = sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge, playmat);
        if ext == Some(coord) || ray.contains(&coord) {
            s += 0.12;
        }
    } else if let ArchetypeState::UsurpersWake(uw) = &state.mode
        && let Some(rp) = uw.rival_pawn
    {
        let (ray, ext) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge, playmat);
        if ext == Some(coord) || ray.contains(&coord) {
            s += 0.08;
        }
        if resolve_outer_neighbor(rp.pos.coord, uw.rival_edge, playmat).0 == coord && (cm & gm) != 0
        {
            s -= 0.15;
        }
    }
    s
}

#[inline]
fn fast_rollout_action_score(state: &SoloState, action: SoloAction) -> f32 {
    if let SoloAction::PlayCard {
        card_id,
        coord,
        rotation,
    } = action
    {
        return fast_rollout_play_score(state, card_id, coord, rotation);
    }
    if let SoloAction::StepMove { branch } = action {
        return quick_step_branch_score(state, branch);
    }
    if let SoloAction::ChoosePower { power } = action {
        // Carbon High `[CRITICAL-B2]`: score board-scrambling powers (`Logic`/`Brawn`/`Deviance`/
        // `Creativity`/`KnowHow`) below `DeclinePower` (`0.01`) inside fast blind rollouts so
        // rollouts stop randomly severing the Sightline corridor Explorer just built!
        let mut s = if matches!(
            power,
            lablife_rules::types::Power::Greed
                | lablife_rules::types::Power::Gusto
                | lablife_rules::types::Power::Stealth
                | lablife_rules::types::Power::Charm
                | lablife_rules::types::Power::Command
        ) {
            0.08
        } else if state.is_sanctuary_power(power) {
            0.04
        } else if matches!(
            power,
            lablife_rules::types::Power::Logic
                | lablife_rules::types::Power::Brawn
                | lablife_rules::types::Power::Deviance
                | lablife_rules::types::Power::Creativity
                | lablife_rules::types::Power::KnowHow
        ) {
            0.00
        } else {
            0.02
        };
        if let (
            SoloArchetypeConfig::TheOtherYou {
                mentor_persona,
                synergy,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) = (&state.config.archetype, &state.mode)
            && !oy.mentor_triggered_this_turn
            && (2..=3).contains(&hex_distance(
                state.explorer.pos.coord,
                oy.partner.pos.coord,
            ))
        {
            let trig = if *mentor_persona {
                oy.mentor_persona
            } else if *synergy == OtherYouSynergy::CrossTwinResonance {
                if oy.lead_is_a { oy.goal_b } else { oy.goal_a }
            } else {
                None
            };
            if trig.is_some_and(|tc| (state.card(tc).power_mask() & power.bit()) != 0) {
                s += 0.12;
            }
        }
        return s;
    }
    if matches!(action, SoloAction::DeclinePower) {
        return 0.01;
    }
    greedy_action_score(state, action)
}

pub(super) fn fast_rollout(
    state: &mut SoloState,
    steps: usize,
    rng: &mut SplitMix64,
) -> (f32, f32) {
    for _ in 0..steps {
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        // `[CRITICAL-1]` + `[HIGH-5]`: stratified 24-action budget (8/card across lead + Sightlines + frontier!)
        // paired with zero-clone fork-aware rollout scoring (`3x-4x` faster than cloning `SoloState`!).
        let legal = get_legal_actions(state, 24);
        if legal.is_empty() {
            break;
        }
        let picked = if legal.len() <= 2 {
            let a0 = legal[0];
            if legal.len() == 1 {
                a0
            } else if rng.gen_range_usize(6) == 0 {
                legal[rng.gen_range_usize(legal.len())]
            } else {
                let s0 = fast_rollout_action_score(state, legal[0]);
                let s1 = fast_rollout_action_score(state, legal[1]);
                if s0 >= s1 { legal[0] } else { legal[1] }
            }
        } else if rng.gen_range_usize(5) == 0 {
            legal[rng.gen_range_usize(legal.len())]
        } else {
            let mut best_a = legal[0];
            let mut best_s = f32::NEG_INFINITY;
            for _ in 0..4 {
                let cand = legal[rng.gen_range_usize(legal.len())];
                let s = fast_rollout_action_score(state, cand);
                if s > best_s {
                    best_s = s;
                    best_a = cand;
                }
            }
            best_a
        };
        if apply_action_mut(state, picked).is_err() {
            break;
        }
    }
    rollout_eval_pair(state)
}

#[cfg(test)]
mod tests {
    use super::greedy_action_score;
    use lablife_core::DeckGenerationConfig;
    use lablife_rules::hex::neighbor_coord;
    use lablife_rules::types::{HexCoord, Power, default_canonical_deck};
    use lablife_solo::board::best_connected_explorer_on;
    use lablife_solo::config::{HunterMotion, ShadowPredatorMode, SoloArchetypeConfig, SoloConfig};
    use lablife_solo::engine::create_solo_game;
    use lablife_solo::types::{ArchetypeState, SoloAction, SoloPhase};

    #[test]
    fn greedy_charm_hunter_dir_scores_distinct_hunters_by_hunter_idx() {
        let (cards, _) =
            default_canonical_deck("greedy-hunter-idx-test", DeckGenerationConfig::default())
                .expect("deck");
        let mut cfg = SoloConfig::shadow_hunt_baseline();
        if let SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunter_motion,
            predator_mode,
            ..
        } = &mut cfg.archetype
        {
            *hunter_count = 2;
            *hunter_motion = HunterMotion::AlwaysOneHexToward;
            *predator_mode = ShadowPredatorMode::TheGaze;
        }
        let mut st = create_solo_game("greedy-2h", cfg, cards).expect("state");
        // Explorer sits at (0,0); Hunter 0 at neighbor(0) = (0,-1); Hunter 1 at neighbor(3) = (0,1).
        // Edge 3 from Hunter 0 aims directly at Explorer (0,0) -> lethal Gaze (-0.16 penalty when turn_moved!).
        // Edge 3 from Hunter 1 aims away from Explorer into empty space (0,2) -> safe (+0.025 bonus!).
        st.explorer =
            best_connected_explorer_on(&st.board, &st.cards, HexCoord::ORIGIN, None).expect("exp");
        if let ArchetypeState::ShadowHunt(sh) = &mut st.mode {
            assert_eq!(sh.hunters.len(), 2);
            sh.hunters[0].pos = best_connected_explorer_on(
                &st.board,
                &st.cards,
                neighbor_coord(HexCoord::ORIGIN, 0),
                None,
            )
            .expect("h0");
            sh.hunters[0].gaze_edge = 0; // Start facing away
            sh.hunters[1].pos = best_connected_explorer_on(
                &st.board,
                &st.cards,
                neighbor_coord(HexCoord::ORIGIN, 3),
                None,
            )
            .expect("h1");
            sh.hunters[1].gaze_edge = 0; // Start facing Explorer!
        }
        st.turn_moved = true;
        st.phase = SoloPhase::ResolvePower {
            power: Power::Charm,
            source_card_id: st.hand[0],
            is_greed_bonus: false,
            greed_depth: 0,
        };

        let s_h0 = greedy_action_score(
            &st,
            SoloAction::PowerCharmHunterDir {
                hunter_idx: 0,
                edge: 3,
            },
        );
        let s_h1 = greedy_action_score(
            &st,
            SoloAction::PowerCharmHunterDir {
                hunter_idx: 1,
                edge: 3,
            },
        );
        assert!(
            s_h1 > s_h0 + 0.10,
            "turning Hunter 1 away (edge 3, score={s_h1}) must strictly outscore turning Hunter 0 onto Explorer (edge 3, score={s_h0})"
        );
    }
}
