use lablife_rules::graph::{BoardOverlay2, resolve_outer_neighbor};
use lablife_rules::hex::{ALL_EDGES, hex_distance};
use lablife_rules::types::HexCoord;
use lablife_solo::board::{is_on_sightline, sightline_ray, step_sightline_hex};
use lablife_solo::config::{
    PatronScoring, ShadowPredatorMode, SoloArchetypeConfig, TwinCollisionRule,
};
use lablife_solo::types::{ArchetypeState, SoloActor, SoloState};

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy)]
pub(crate) struct LookaheadOutlook {
    pub(crate) max_safe_steps: u8,
    pub(crate) score_hits: u8,
    pub(crate) poison_hits: u8,
    pub(crate) hits_dead_end: bool,
    pub(crate) hits_void: bool,
    pub(crate) leaves_start: bool,
    pub(crate) reaches_anchor: bool,
    pub(crate) reaches_origin: bool,
    pub(crate) min_nav_dist: i16,
    /// Terminal reachability summary for `StepMove` survival & `COMMAND` pawn positioning!
    pub(crate) can_end_safe: bool,
    pub(crate) lands_harmonic_orbit: bool,
    pub(crate) max_dist_from_explorer: i16,
    pub(crate) hits_explorer: bool,
    pub(crate) best_pawn_sight_pts: u8,
    pub(crate) best_pawn_ray_len: u8,
    pub(crate) min_pawn_ray_exp_dist: i16,
    pub(crate) can_stall_rival_fwd: bool,
    /// Exact wall-respecting hexes entered during Explorer's N-step DFS (used for rotation-aware
    /// `CHARM + Sightline` reachability without any extra DFS!).
    pub(crate) entered_coords: [HexCoord; 12],
    pub(crate) entered_len: u8,
}

impl Default for LookaheadOutlook {
    fn default() -> Self {
        Self {
            max_safe_steps: 0,
            score_hits: 0,
            poison_hits: 0,
            hits_dead_end: false,
            hits_void: false,
            leaves_start: false,
            reaches_anchor: false,
            reaches_origin: false,
            min_nav_dist: 0,
            can_end_safe: false,
            lands_harmonic_orbit: false,
            max_dist_from_explorer: 0,
            hits_explorer: false,
            best_pawn_sight_pts: 0,
            best_pawn_ray_len: 0,
            min_pawn_ray_exp_dist: 0,
            can_stall_rival_fwd: false,
            entered_coords: [HexCoord::ORIGIN; 12],
            entered_len: 0,
        }
    }
}

impl LookaheadOutlook {
    #[inline]
    pub(super) fn record_entered(&mut self, c: HexCoord) {
        let n = self.entered_len as usize;
        if self.entered_coords[..n].contains(&c) {
            return;
        }
        if n < self.entered_coords.len() {
            self.entered_coords[n] = c;
            self.entered_len += 1;
        }
    }

    #[inline]
    pub(super) fn enters(&self, c: HexCoord) -> bool {
        self.entered_coords[..self.entered_len as usize].contains(&c)
    }
}

/// Evaluates whether ending `actor`'s movement on `coord` avoids immediate end-of-turn hazard
/// (`ShadowHunt` Gaze/co-location, `Auditor's Spotlight` Red-Handed Catch, `OtherYou` `LoseLife`
/// Twin collision).
pub(super) fn coord_is_end_of_move_safe(
    state: &SoloState,
    actor: SoloActor,
    coord: HexCoord,
) -> bool {
    if state.is_sanctuary_active() {
        return true;
    }
    match (&state.config.archetype, &state.mode) {
        (SoloArchetypeConfig::ShadowHunt { predator_mode, .. }, ArchetypeState::ShadowHunt(sh))
            if actor == SoloActor::Primary =>
        {
            for h in &sh.hunters {
                // Stepping onto ANY Hunter (even stunned under StayPutStun1!) triggers lethal strike!
                if h.pos.pos.coord == coord {
                    return false;
                }
                if h.stunned {
                    continue;
                }
                if *predator_mode == ShadowPredatorMode::TheGaze
                    && !h.command_moved_this_turn
                    && is_on_sightline(
                        &state.board,
                        h.pos.pos.coord,
                        h.gaze_edge,
                        coord,
                        state.config.common.board.playmat_spec(),
                    )
                    .is_some()
                {
                    return false;
                }
            }
            true
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                auditor_spotlight: true,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) if actor == SoloActor::Primary => {
            if uw.rival_frozen_this_turn || uw.rival_embargoed_this_turn {
                return true;
            }
            let playmat = state.config.common.board.playmat_spec();
            uw.rival_pawn.is_none_or(|rp| {
                is_on_sightline(&state.board, rp.pos.coord, uw.rival_edge, coord, playmat).is_none()
            })
        }
        (
            SoloArchetypeConfig::TheOtherYou {
                collision_rule: TwinCollisionRule::LoseLife,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            let other = if matches!(actor, SoloActor::Partner) {
                state.explorer.pos.coord
            } else {
                oy.partner.pos.coord
            };
            coord != other
        }
        _ => true,
    }
}

/// Carbon High Blindspot #1 + `[HIGH-4]` fix: wall-aware, rotation-aware O(1) scan of all 6 Patron
/// `CHARM` angles under `overlay`, counting ONLY hexes Explorer's 5-step `outlook` actually enters!
pub(super) fn patron_best_charm_reachable_pts(
    state: &SoloState,
    overlay: BoardOverlay2,
    pos_mask: u16,
    outlook: &LookaheadOutlook,
) -> u8 {
    let (
        SoloArchetypeConfig::PatronTour {
            scoring,
            taste_bonus_pts,
            ..
        },
        ArchetypeState::PatronTour(pt),
    ) = (&state.config.archetype, &state.mode)
    else {
        return 0;
    };
    if pt.banked_this_turn {
        return 0;
    }
    let pc = pt.patron.pos.coord;
    let patron_mask = overlay
        .resolve(&state.board, pc)
        .map_or(0u16, |(pid, _)| state.card(pid).power_mask());
    let taste_mask = pt
        .taste_persona
        .map_or(0u16, |tp| state.card(tp).power_mask());
    let playmat = state.config.common.board.playmat_spec();
    let mut best = 0u8;
    for e in ALL_EDGES {
        let mut visited = [HexCoord::ORIGIN; 7];
        visited[0] = pc;
        let (mut cur, mut cur_e) = step_sightline_hex(pc, e, playmat);
        for dist in 1..=6u8 {
            let v_len = usize::from(dist);
            if visited[..v_len].contains(&cur) {
                break;
            }
            let Some((cid, _)) = overlay.resolve(&state.board, cur) else {
                break;
            };
            visited[v_len] = cur;
            let (next_cur, next_e) = step_sightline_hex(cur, cur_e, playmat);
            let probe = cur;
            cur = next_cur;
            cur_e = next_e;
            if !outlook.enters(probe)
                || state.has_actor_scored_coord_this_turn(SoloActor::Primary, probe)
            {
                continue;
            }
            let cm = state.card(cid).power_mask();
            if (cm & pos_mask) == 0 {
                continue;
            }
            for &comm_id in pt.commissions.iter().flatten() {
                let c_m = state.card(comm_id).power_mask();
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
                best = best.max(base + if is_taste { *taste_bonus_pts } else { 0 });
            }
        }
    }
    best.min(5)
}

/// Evaluates `Patron`/`Rival` standing at `pawn_coord` along `edge`:
/// returns `(weighted_ray_pts, ray_len, min_exp_to_ray_dist, fwd_is_stall)`.
pub(super) fn evaluate_pawn_sightline_at(
    state: &SoloState,
    actor: SoloActor,
    pawn_coord: HexCoord,
    edge: u8,
    pos_mask: u16,
) -> (u8, u8, i16, bool) {
    let exp_c = state.explorer.pos.coord;
    let playmat = state.config.common.board.playmat_spec();
    let (ray, _) = sightline_ray(&state.board, pawn_coord, edge, playmat);
    let ray_len = ray.len() as u8;
    let mut best_pts = 0u8;
    let mut min_d = 6i16;
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::PatronTour {
                scoring,
                taste_bonus_pts,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) if actor == SoloActor::Patron => {
            let patron_mask = state
                .board
                .get(&pawn_coord)
                .map_or(0u16, |p| state.card(p.card_id).power_mask());
            let taste_mask = pt
                .taste_persona
                .map_or(0u16, |tp| state.card(tp).power_mask());
            for (ri, &rc) in ray.as_slice().iter().enumerate() {
                let dist = (ri + 1) as u8;
                let Some(placed) = state.board.get(&rc) else {
                    continue;
                };
                let cm = state.card(placed.card_id).power_mask();
                if (cm & pos_mask) == 0 {
                    continue;
                }
                min_d = min_d.min(hex_distance(exp_c, rc));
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
                    best_pts = best_pts.max(base + if is_taste { *taste_bonus_pts } else { 0 });
                }
            }
            (best_pts.min(5), ray_len, min_d, false)
        }
        (_, ArchetypeState::UsurpersWake(_)) if actor == SoloActor::Rival => {
            let mut hits = 0u8;
            for &rc in ray.as_slice() {
                if let Some(p) = state.board.get(&rc)
                    && (state.card(p.card_id).power_mask() & pos_mask) != 0
                {
                    hits = hits.saturating_add(1);
                    min_d = min_d.min(hex_distance(exp_c, rc));
                }
            }
            let fwd =
                resolve_outer_neighbor(pawn_coord, edge, state.config.common.board.playmat_spec())
                    .0;
            let fwd_stall = !state.board.contains_key(&fwd)
                || fwd == exp_c
                || state
                    .board
                    .get(&fwd)
                    .is_some_and(|p| (state.card(p.card_id).power_mask() & pos_mask) == 0);
            (hits.min(3), ray_len, min_d, fwd_stall)
        }
        _ => (0, ray_len, min_d, false),
    }
}

pub(super) fn write_outlook_slice(dst: &mut [f32], o: LookaheadOutlook) {
    dst[0] = f32::from(o.max_safe_steps) / 5.0;
    dst[1] = f32::from(o.score_hits.min(3)) / 3.0;
    dst[2] = f32::from(o.poison_hits.min(2)) / 2.0;
    dst[3] = f32::from(o.hits_dead_end);
    dst[4] = f32::from(o.hits_void);
    dst[5] = f32::from(o.leaves_start);
    dst[6] = f32::from(o.reaches_anchor);
    dst[7] = f32::from(o.reaches_origin);
}
