use super::connectivity::BeforeConnectivity;
use super::get_actor_explorer;
use crate::board::{
    CoordSet8, card_outer_portal_mask, explorer_sightline_edge, hex_sector_relative,
    internal_reachable_exits, occupied_or_pinned_coords, predict_next_sightline_ray_with_overlay,
    prioritized_placement_coords, rotate_portal_mask, sightline_ray,
};
use crate::config::{OtherYouSynergy, RivalBoardMode, ShadowPredatorMode, SoloArchetypeConfig};
use crate::modes::{lead_actor, objective_anchors};
use crate::types::{ArchetypeState, SoloAction, SoloActor, SoloState};
use lablife_rules::graph::{
    BoardOverlay2, get_candidate_placement_coords_unsorted, get_world_tile_type,
    neighbor_outer_portal_mask, resolve_outer_neighbor,
};
use lablife_rules::hex::{ALL_EDGES, hex_distance, world_to_local_edge};
use lablife_rules::types::{EdgeIdx, Facing, HexCoord, Portal};

/// Deterministic zero-chirality stratified `PlayCard` candidate selector (`solo-v7` `[CRITICAL-1]`):
/// - `cap == usize::MAX`: 100% exhaustive legal placements (`proptest`, `RandomAgent`, UI).
/// - `cap <= 2`: unsorted early-exit probe (`advance_forced_solo_child_mut` — skips anchors and
///   frontier sorting, returning immediately once `out.len() >= cap`!).
/// - `2 < cap < usize::MAX`: hoists per-coord neighbor portal bitmasks ONCE across `state.hand`,
///   tiers coordinates zero-chirally around `lead_exp.pos.world_edge` (Tier 0 = lead portal exits,
///   Tier 1 = Sightline `curr_ext`/`next_ext` + partner exits + objective targets, Tier 2 = 6-sector
///   round-robin frontier), water-fills per-card quotas, guarantees 100% of lead-portal rotations
///   alongside Sightline & 360° frontier diversity!
#[derive(Clone, Copy)]
struct PlayCardCoordInfo {
    coord: HexCoord,
    nbr_open_mask: u8,
    nbr_wall_mask: u8,
    empty_inb_mask: u8,
    lead_portal_mask: u8,
    partner_portal_mask: u8,
    sector: u8,
    min_occ_dist: i16,
    lead_dist: i16,
}

#[allow(clippy::too_many_lines)]
pub(super) fn collect_play_card_actions(state: &SoloState, cap: usize, out: &mut Vec<SoloAction>) {
    let hand_len = state.hand.len();
    if hand_len == 0 || cap == 0 {
        return;
    }
    let playmat = state.config.common.board.playmat_spec();
    let radius_limit = state.config.common.board.board_radius_limit();
    let occupied = occupied_or_pinned_coords(state);

    // Forced-move probe (`cap <= 2`): unsorted early-exit fast path (skips `objective_anchors`
    // and full frontier sort; callers only distinguish `len == 0`, `len == 1` [unique!], `len >= 2`).
    if cap <= 2 {
        let (raw_coords, is_sky) = get_candidate_placement_coords_unsorted(
            &state.board,
            occupied.as_slice(),
            radius_limit,
        );
        if is_sky {
            let before = BeforeConnectivity::new(&state.board, &state.cards, playmat);
            for &coord in &raw_coords {
                if occupied.contains(&coord) {
                    continue;
                }
                for &cid in &state.hand {
                    for rot in ALL_EDGES {
                        if before.creativity_preserves(&state.cards, cid, coord, rot) {
                            out.push(SoloAction::PlayCard {
                                card_id: cid,
                                coord,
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
        for &coord in &raw_coords {
            let nbr_open =
                neighbor_outer_portal_mask(&state.board, &state.cards, coord, None, playmat);
            if nbr_open == 0 {
                continue;
            }
            for &cid in &state.hand {
                let base_pmask = card_outer_portal_mask(&state.cards, cid);
                for rot in ALL_EDGES {
                    if (rotate_portal_mask(base_pmask, rot) & nbr_open) != 0 {
                        out.push(SoloAction::PlayCard {
                            card_id: cid,
                            coord,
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

    // Exhaustive (`usize::MAX`): exact anchor-prioritized order for `proptest`, `RandomAgent`, UI.
    if cap == usize::MAX {
        let anchors = objective_anchors(state);
        let coords = prioritized_placement_coords(
            &state.board,
            occupied.as_slice(),
            state.config.common.board,
            anchors.as_slice(),
        );
        let is_sky = coords.first().is_some_and(|c| state.board.contains_key(c));
        if is_sky {
            let before = BeforeConnectivity::new(&state.board, &state.cards, playmat);
            for &cid in &state.hand {
                for &coord in &coords {
                    for rot in ALL_EDGES {
                        if before.creativity_preserves(&state.cards, cid, coord, rot) {
                            out.push(SoloAction::PlayCard {
                                card_id: cid,
                                coord,
                                rotation: rot,
                            });
                        }
                    }
                }
            }
        } else {
            let nbr_masks: Vec<u8> = coords
                .iter()
                .map(|&coord| {
                    neighbor_outer_portal_mask(&state.board, &state.cards, coord, None, playmat)
                })
                .collect();
            for &cid in &state.hand {
                let base_pmask = card_outer_portal_mask(&state.cards, cid);
                for (&coord, &nbr_open) in coords.iter().zip(&nbr_masks) {
                    if nbr_open == 0 {
                        continue;
                    }
                    for rot in ALL_EDGES {
                        if (rotate_portal_mask(base_pmask, rot) & nbr_open) != 0 {
                            out.push(SoloAction::PlayCard {
                                card_id: cid,
                                coord,
                                rotation: rot,
                            });
                        }
                    }
                }
            }
        }
        return;
    }

    let (mut raw_coords, is_sky) =
        get_candidate_placement_coords_unsorted(&state.board, occupied.as_slice(), radius_limit);
    if is_sky {
        raw_coords.retain(|c| !occupied.contains(c));
        let anchors = objective_anchors(state);
        raw_coords.sort_by_key(|&c| {
            let min_d = anchors
                .iter()
                .map(|&a| hex_distance(c, a))
                .min()
                .unwrap_or(0);
            (min_d, c.q, c.r)
        });
        let before = BeforeConnectivity::new(&state.board, &state.cards, playmat);
        for (hi, &cid) in state.hand.iter().enumerate() {
            let rem_cap = cap.saturating_sub(out.len());
            if rem_cap == 0 {
                break;
            }
            let budget = rem_cap.div_ceil(hand_len - hi);
            let mut added = 0usize;
            'sky: for &coord in &raw_coords {
                for rot in ALL_EDGES {
                    if before.creativity_preserves(&state.cards, cid, coord, rot) {
                        out.push(SoloAction::PlayCard {
                            card_id: cid,
                            coord,
                            rotation: rot,
                        });
                        added += 1;
                        if added >= budget || out.len() >= cap {
                            break 'sky;
                        }
                    }
                }
            }
        }
        return;
    }

    let lead = lead_actor(state);
    let lead_exp = get_actor_explorer(state, lead);
    let lead_coord = lead_exp.pos.coord;
    let ref_edge = lead_exp.pos.world_edge;
    let partner_coord = if let ArchetypeState::OtherYou(oy) = &state.mode {
        Some(if matches!(lead, SoloActor::Partner) {
            state.explorer.pos.coord
        } else {
            oy.partner.pos.coord
        })
    } else {
        None
    };

    // Exact world-edge exits on `lead_coord` reachable internally from `lead_exp`.
    let lead_immediate_out_coord =
        if lead_exp.pos.portal == Portal::Outer && lead_exp.facing == Facing::Out {
            Some(resolve_outer_neighbor(lead_coord, lead_exp.pos.world_edge, playmat).0)
        } else {
            None
        };
    let lead_reachable_world_mask = state.board.get(&lead_coord).map_or(0u8, |placed| {
        let le = world_to_local_edge(lead_exp.pos.world_edge, placed.rotation);
        let tiles = &state.cards[(placed.card_id as usize) - 1].tiles;
        let mut lm = internal_reachable_exits(tiles, le, lead_exp.pos.portal, lead_exp.facing);
        if lead_exp.pos.portal == Portal::Outer && lead_exp.facing == Facing::Out {
            lm |= 1u8 << le;
        }
        rotate_portal_mask(lm, placed.rotation)
    });

    // Stack-allocated Tier-1 priority coords (Sightline `curr_ext`/`next_ext`, partner/hunter rays).
    let mut tier1_list = CoordSet8::new();
    match (&state.config.archetype, &state.mode) {
        (SoloArchetypeConfig::PatronTour { .. }, ArchetypeState::PatronTour(pt)) => {
            if let Some(ec) =
                sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge, playmat).1
            {
                tier1_list.push(ec);
            }
            if let Some((_, Some(nec))) =
                predict_next_sightline_ray_with_overlay(state, BoardOverlay2::None)
            {
                tier1_list.push(nec);
            }
        }
        (
            SoloArchetypeConfig::TheOtherYou {
                synergy: OtherYouSynergy::TwinSightline,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            if let Some(ec) = sightline_ray(
                &state.board,
                state.explorer.pos.coord,
                explorer_sightline_edge(state.explorer),
                playmat,
            )
            .1
            {
                tier1_list.push(ec);
            }
            if let Some(ec) = sightline_ray(
                &state.board,
                oy.partner.pos.coord,
                explorer_sightline_edge(oy.partner),
                playmat,
            )
            .1
            {
                tier1_list.push(ec);
            }
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                rival_board_mode, ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) if *rival_board_mode != RivalBoardMode::OffBoardMarket => {
            if let Some(rp) = uw.rival_pawn {
                if let Some(ec) =
                    sightline_ray(&state.board, rp.pos.coord, uw.rival_edge, playmat).1
                {
                    tier1_list.push(ec);
                }
                if let Some((_, Some(nec))) =
                    predict_next_sightline_ray_with_overlay(state, BoardOverlay2::None)
                {
                    tier1_list.push(nec);
                }
            }
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                predator_mode: ShadowPredatorMode::TheGaze,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            for h in &sh.hunters {
                if let Some(ec) =
                    sightline_ray(&state.board, h.pos.pos.coord, h.gaze_edge, playmat).1
                {
                    tier1_list.push(ec);
                }
            }
        }
        _ => {}
    }

    // Hoisted per-frontier-coord bitmasks computed ONCE across all hand cards!
    let occ_anchors = occupied.as_slice();
    let mut infos: Vec<PlayCardCoordInfo> = Vec::with_capacity(raw_coords.len());
    for coord in raw_coords {
        let mut nbr_open_mask = 0u8;
        let mut nbr_wall_mask = 0u8;
        let mut empty_inb_mask = 0u8;
        let mut lead_portal_mask = 0u8;
        let mut partner_portal_mask = 0u8;
        for we in ALL_EDGES {
            let (nc, te) = resolve_outer_neighbor(coord, we, playmat);
            if let Some(np) = state.board.get(&nc) {
                if get_world_tile_type(np, &state.cards, te).has_outer_portal() {
                    nbr_open_mask |= 1u8 << we;
                    if nc == lead_coord {
                        lead_portal_mask |= 1u8 << we;
                    }
                    if partner_coord == Some(nc) {
                        partner_portal_mask |= 1u8 << we;
                    }
                } else {
                    nbr_wall_mask |= 1u8 << we;
                }
            } else if radius_limit.is_none_or(|r| hex_distance(HexCoord::ORIGIN, nc) <= r) {
                empty_inb_mask |= 1u8 << we;
            }
        }
        if nbr_open_mask == 0 {
            continue;
        }
        let min_occ_dist = occ_anchors
            .iter()
            .map(|&a| hex_distance(coord, a))
            .min()
            .unwrap_or(0);
        infos.push(PlayCardCoordInfo {
            coord,
            nbr_open_mask,
            nbr_wall_mask,
            empty_inb_mask,
            lead_portal_mask,
            partner_portal_mask,
            sector: hex_sector_relative(lead_coord, coord, ref_edge),
            min_occ_dist,
            lead_dist: hex_distance(coord, lead_coord),
        });
    }
    if infos.is_empty() {
        return;
    }

    // Partition into Tier 0 (<= 6 lead exits), Tier 1 (<= 14 Sightline/partner), Tier 2 (6-sector RR).
    let mut tier0_idx = [0usize; 6];
    let mut tier0_len = 0usize;
    let mut tier1_idx = [0usize; 16];
    let mut tier1_len = 0usize;
    let mut sector_buckets: [Vec<usize>; 6] = Default::default();

    for (idx, ci) in infos.iter().enumerate() {
        if ci.lead_portal_mask != 0 && tier0_len < tier0_idx.len() {
            tier0_idx[tier0_len] = idx;
            tier0_len += 1;
        } else if (ci.partner_portal_mask != 0 || tier1_list.contains(&ci.coord))
            && tier1_len < tier1_idx.len()
        {
            tier1_idx[tier1_len] = idx;
            tier1_len += 1;
        } else {
            sector_buckets[(ci.sector as usize) % 6].push(idx);
        }
    }

    tier0_idx[..tier0_len].sort_by_key(|&idx| {
        let ci = &infos[idx];
        let is_imm = lead_immediate_out_coord == Some(ci.coord);
        let is_reach = ALL_EDGES.iter().any(|&we| {
            (lead_reachable_world_mask & (1u8 << we)) != 0
                && resolve_outer_neighbor(lead_coord, we, playmat).0 == ci.coord
        });
        (!is_imm, !is_reach, ci.sector, ci.coord.q, ci.coord.r)
    });
    let t1_slice = tier1_list.as_slice();
    tier1_idx[..tier1_len].sort_by_key(|&idx| {
        let ci = &infos[idx];
        let t1_rank = t1_slice
            .iter()
            .position(|&c| c == ci.coord)
            .unwrap_or(if ci.partner_portal_mask != 0 { 16 } else { 32 });
        (t1_rank, ci.lead_dist, ci.sector, ci.coord.q, ci.coord.r)
    });
    for b in &mut sector_buckets {
        b.sort_by_key(|&idx| {
            let ci = &infos[idx];
            (ci.min_occ_dist, ci.lead_dist, ci.coord.q, ci.coord.r)
        });
    }

    let mut ordered_coords: Vec<usize> = Vec::with_capacity(infos.len());
    let t0_start = 0usize;
    ordered_coords.extend_from_slice(&tier0_idx[..tier0_len]);
    let t1_start = ordered_coords.len();
    ordered_coords.extend_from_slice(&tier1_idx[..tier1_len]);
    let t2_start = ordered_coords.len();
    // Interleave all 6 compass sectors round-robin so every direction is represented before pass 2!
    let max_sec_len = sector_buckets.iter().map(Vec::len).max().unwrap_or(0);
    for pass in 0..max_sec_len {
        for b in &sector_buckets {
            if let Some(&idx) = b.get(pass) {
                ordered_coords.push(idx);
            }
        }
    }
    let n_ord = ordered_coords.len();

    // Flattened contiguous rotation buffer (`hand_len * n_ord`) + stack-backed totals/quotas!
    let mut card_rots: Vec<([EdgeIdx; 6], u8)> = Vec::with_capacity(hand_len * n_ord);
    let mut stack_totals = [0usize; 16];
    let mut heap_totals: Vec<usize> = Vec::new();
    let card_totals: &mut [usize] = if hand_len <= stack_totals.len() {
        &mut stack_totals[..hand_len]
    } else {
        heap_totals.resize(hand_len, 0);
        &mut heap_totals
    };

    for (hi, &cid) in state.hand.iter().enumerate() {
        let base_pmask = card_outer_portal_mask(&state.cards, cid);
        let mut total = 0usize;
        for &ci_idx in &ordered_coords {
            let ci = &infos[ci_idx];
            let mut scored = [((false, false, 0u8, 0u8, 0i8, 0i8), 0u8); 6];
            let mut cnt = 0usize;
            for rot in ALL_EDGES {
                let wmask = rotate_portal_mask(base_pmask, rot);
                let bridges = (wmask & ci.nbr_open_mask).count_ones() as u8;
                if bridges == 0 {
                    continue;
                }
                let connects_lead = (wmask & ci.lead_portal_mask) != 0;
                let connects_partner = (wmask & ci.partner_portal_mask) != 0;
                let open_fr = (wmask & ci.empty_inb_mask).count_ones() as u8;
                let blocked = (wmask & ci.nbr_wall_mask).count_ones() as i8;
                let key = (
                    connects_lead,
                    connects_partner,
                    bridges,
                    open_fr,
                    -blocked,
                    -(rot as i8),
                );
                scored[cnt] = (key, rot);
                cnt += 1;
            }
            scored[..cnt].sort_by_key(|a| std::cmp::Reverse(a.0));
            let mut rot_arr = [0u8; 6];
            for k in 0..cnt {
                rot_arr[k] = scored[k].1;
            }
            card_rots.push((rot_arr, cnt as u8));
            total += cnt;
        }
        card_totals[hi] = total;
    }

    // Allocation-free water-fill exact per-card quotas so sparse cards donate slots to richer cards.
    let mut stack_quotas = [0usize; 16];
    let mut heap_quotas: Vec<usize> = Vec::new();
    let quotas: &mut [usize] = if hand_len <= stack_quotas.len() {
        &mut stack_quotas[..hand_len]
    } else {
        heap_quotas.resize(hand_len, 0);
        &mut heap_quotas
    };
    let mut rem_cap = cap;
    let mut active_cnt = card_totals.iter().filter(|&&t| t > 0).count();
    while rem_cap > 0 && active_cnt > 0 {
        let share = (rem_cap / active_cnt).max(1);
        let mut next_active_cnt = 0usize;
        let mut progress = false;
        for hi in 0..hand_len {
            if quotas[hi] >= card_totals[hi] {
                continue;
            }
            if rem_cap > 0 {
                let room = card_totals[hi] - quotas[hi];
                let take = room.min(share).min(rem_cap);
                if take > 0 {
                    quotas[hi] += take;
                    rem_cap -= take;
                    progress = true;
                }
            }
            if quotas[hi] < card_totals[hi] {
                next_active_cnt += 1;
            }
        }
        if !progress {
            break;
        }
        active_cnt = next_active_cnt;
    }

    let mut stack_emitted = [0u8; 256];
    let mut heap_emitted: Vec<u8> = Vec::new();
    let emitted_mask: &mut [u8] = if n_ord <= stack_emitted.len() {
        &mut stack_emitted[..n_ord]
    } else {
        heap_emitted.resize(n_ord, 0);
        &mut heap_emitted
    };

    for (hi, &cid) in state.hand.iter().enumerate() {
        let budget = quotas[hi];
        if budget == 0 {
            continue;
        }
        emitted_mask.fill(0);
        let base_pmask = card_outer_portal_mask(&state.cards, cid);
        let rots = &card_rots[hi * n_ord..(hi + 1) * n_ord];
        let mut added = 0usize;

        let try_emit = |ord_i: usize,
                        r_pos: usize,
                        emitted: &mut [u8],
                        added: &mut usize,
                        out: &mut Vec<SoloAction>|
         -> bool {
            let (arr, cnt) = rots[ord_i];
            if r_pos >= usize::from(cnt) {
                return false;
            }
            let rot = arr[r_pos];
            if (emitted[ord_i] & (1u8 << rot)) != 0 {
                return false;
            }
            emitted[ord_i] |= 1u8 << rot;
            out.push(SoloAction::PlayCard {
                card_id: cid,
                coord: infos[ordered_coords[ord_i]].coord,
                rotation: rot,
            });
            *added += 1;
            true
        };

        // Step A: Reserve Objective/Frontier Floor (1 best rot on up to 4 Tier-1 + top 2 Tier-2).
        let mut t1_floor = 0usize;
        for ord_i in t1_start..t2_start {
            if added >= budget || t1_floor >= 4 {
                break;
            }
            if try_emit(ord_i, 0, emitted_mask, &mut added, out) {
                t1_floor += 1;
            }
        }
        let mut t2_floor = 0usize;
        for ord_i in t2_start..n_ord {
            if added >= budget || t2_floor >= 2 {
                break;
            }
            if try_emit(ord_i, 0, emitted_mask, &mut added, out) {
                t2_floor += 1;
            }
        }

        // Step B: 100% Intact Lead-Portal Rotations on Tier 0!
        for ord_i in t0_start..t1_start {
            if added >= budget {
                break;
            }
            let ci = &infos[ordered_coords[ord_i]];
            let (arr, cnt) = rots[ord_i];
            for (r_pos, &rot) in arr.iter().enumerate().take(usize::from(cnt)) {
                if added >= budget {
                    break;
                }
                let wmask = rotate_portal_mask(base_pmask, rot);
                if (wmask & ci.lead_portal_mask) != 0 {
                    try_emit(ord_i, r_pos, emitted_mask, &mut added, out);
                }
            }
        }

        // Step C: Broad 360° Frontier 1-Rot-Per-Coord Sweep across all remaining Tier 1 & Tier 2!
        for ord_i in t1_start..n_ord {
            if added >= budget {
                break;
            }
            try_emit(ord_i, 0, emitted_mask, &mut added, out);
        }

        // Step D: Round-robin extra rotations across [Tier 0 -> Tier 1 -> Tier 2].
        for r_pos in 0..6usize {
            if added >= budget {
                break;
            }
            for ord_i in 0..n_ord {
                if added >= budget {
                    break;
                }
                try_emit(ord_i, r_pos, emitted_mask, &mut added, out);
            }
        }
    }
}
