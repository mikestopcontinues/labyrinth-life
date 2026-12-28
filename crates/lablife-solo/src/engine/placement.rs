use super::connectivity::creativity_preserves_connectivity;
use super::get_actor_explorer;
use crate::board::{
    card_outer_portal_mask, explorer_sightline_edge, hex_sector_relative, internal_reachable_exits,
    occupied_or_pinned_coords, predict_next_sightline_ray_with_overlay,
    prioritized_placement_coords, rotate_portal_mask, sightline_ray,
};
use crate::config::{OtherYouSynergy, RivalBoardMode, ShadowPredatorMode, SoloArchetypeConfig};
use crate::modes::{lead_actor, objective_anchors};
use crate::types::{ArchetypeState, SoloAction, SoloActor, SoloState};
use lablife_rules::graph::{
    get_candidate_placement_coords_unsorted, get_world_tile_type, resolve_outer_neighbor,
    BoardOverlay2,
};
use lablife_rules::hex::{ALL_EDGES, hex_distance, world_to_local_edge};
use lablife_rules::types::{EdgeIdx, Facing, HexCoord, Portal};

/// Deterministic zero-chirality stratified `PlayCard` candidate selector (`solo-v7` `[CRITICAL-1]`):
/// - `cap == usize::MAX`: 100% exhaustive legal placements (`proptest`, `RandomAgent`, UI).
/// - `cap <= 2`: un-quota'd early return (`advance_forced_solo_child_mut` forced-move probe —
///   eliminates false-forced `K == 1` detection when `hand[0]` has >= 2 placements and `hand[1..]` have 0!).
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
pub(super) fn collect_play_card_actions(
    state: &SoloState,
    cap: usize,
    out: &mut Vec<SoloAction>,
) {
    let hand_len = state.hand.len();
    if hand_len == 0 || cap == 0 {
        return;
    }
    let playmat = state.config.common.board.playmat_spec();
    let radius_limit = state.config.common.board.board_radius_limit();
    let occupied = occupied_or_pinned_coords(state);

    // Exhaustive (`usize::MAX`) or forced-move probe (`cap <= 2`): fast direct scan!
    if cap == usize::MAX || cap <= 2 {
        let anchors = objective_anchors(state);
        let coords = prioritized_placement_coords(
            &state.board,
            occupied.as_slice(),
            state.config.common.board,
            anchors.as_slice(),
        );
        for &cid in &state.hand {
            let base_pmask = card_outer_portal_mask(&state.cards, cid);
            for &coord in &coords {
                let is_sky = state.board.contains_key(&coord);
                for rot in ALL_EDGES {
                    let valid = if is_sky {
                        creativity_preserves_connectivity(state, cid, coord, rot, playmat)
                    } else {
                        let wmask = rotate_portal_mask(base_pmask, rot);
                        let mut connects = false;
                        for we in ALL_EDGES {
                            if (wmask & (1u8 << we)) == 0 {
                                continue;
                            }
                            let (nc, te) = resolve_outer_neighbor(coord, we, playmat);
                            if let Some(np) = state.board.get(&nc)
                                && get_world_tile_type(np, &state.cards, te).has_outer_portal()
                            {
                                connects = true;
                                break;
                            }
                        }
                        connects
                    };
                    if valid {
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
        for (hi, &cid) in state.hand.iter().enumerate() {
            let rem_cap = cap.saturating_sub(out.len());
            if rem_cap == 0 {
                break;
            }
            let budget = rem_cap.div_ceil(hand_len - hi);
            let mut added = 0usize;
            'sky: for &coord in &raw_coords {
                for rot in ALL_EDGES {
                    if creativity_preserves_connectivity(state, cid, coord, rot, playmat) {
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

    // Build Tier-1 priority coords (Sightline `curr_ext`/`next_ext`, partner exits, objective coords).
    let mut tier1_list: Vec<HexCoord> = Vec::with_capacity(8);
    let mut push_t1 = |c: HexCoord| {
        if !tier1_list.contains(&c) {
            tier1_list.push(c);
        }
    };
    match (&state.config.archetype, &state.mode) {
        (SoloArchetypeConfig::PatronTour { .. }, ArchetypeState::PatronTour(pt)) => {
            if let Some(ec) = sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge, playmat).1 {
                push_t1(ec);
            }
            if let Some((_, Some(nec))) =
                predict_next_sightline_ray_with_overlay(state, BoardOverlay2::None)
            {
                push_t1(nec);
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
                push_t1(ec);
            }
            if let Some(ec) = sightline_ray(
                &state.board,
                oy.partner.pos.coord,
                explorer_sightline_edge(oy.partner),
                playmat,
            )
            .1
            {
                push_t1(ec);
            }
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                rival_board_mode, ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) if *rival_board_mode != RivalBoardMode::OffBoardMarket => {
            if let Some(rp) = uw.rival_pawn {
                if let Some(ec) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge, playmat).1 {
                    push_t1(ec);
                }
                if let Some((_, Some(nec))) =
                    predict_next_sightline_ray_with_overlay(state, BoardOverlay2::None)
                {
                    push_t1(nec);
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
                if let Some(ec) = sightline_ray(&state.board, h.pos.pos.coord, h.gaze_edge, playmat).1 {
                    push_t1(ec);
                }
            }
        }
        _ => {}
    }

    // Occupied-only objective anchors for Tier-2 distance ordering (never let empty `ext` crowd Tier 0!).
    let mut occ_anchors: Vec<HexCoord> = Vec::with_capacity(8);
    for &c in occupied.as_slice() {
        if !occ_anchors.contains(&c) {
            occ_anchors.push(c);
        }
    }

    // Hoisted per-frontier-coord bitmasks computed ONCE across all hand cards!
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

    // Partition into Tier 0 (lead exits), Tier 1 (Sightline/partner/objective), Tier 2 (6-sector RR).
    let mut tier0_idx: Vec<usize> = Vec::new();
    let mut tier1_idx: Vec<usize> = Vec::new();
    let mut sector_buckets: [Vec<usize>; 6] = Default::default();

    for (idx, ci) in infos.iter().enumerate() {
        if ci.lead_portal_mask != 0 {
            tier0_idx.push(idx);
        } else if ci.partner_portal_mask != 0 || tier1_list.contains(&ci.coord) {
            tier1_idx.push(idx);
        } else {
            sector_buckets[(ci.sector as usize) % 6].push(idx);
        }
    }

    tier0_idx.sort_by_key(|&idx| {
        let ci = &infos[idx];
        let is_imm = lead_immediate_out_coord == Some(ci.coord);
        let is_reach = ALL_EDGES.iter().any(|&we| {
            (lead_reachable_world_mask & (1u8 << we)) != 0
                && resolve_outer_neighbor(lead_coord, we, playmat).0 == ci.coord
        });
        (!is_imm, !is_reach, ci.sector, ci.coord.q, ci.coord.r)
    });
    tier1_idx.sort_by_key(|&idx| {
        let ci = &infos[idx];
        let t1_rank = tier1_list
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
    // Interleave all 6 compass sectors round-robin so every direction is represented before pass 2!
    let max_sec_len = sector_buckets.iter().map(Vec::len).max().unwrap_or(0);
    let mut tier2_idx: Vec<usize> = Vec::with_capacity(infos.len());
    for pass in 0..max_sec_len {
        for b in &sector_buckets {
            if let Some(&idx) = b.get(pass) {
                tier2_idx.push(idx);
            }
        }
    }

    // Combine ordered coords with tier tag: 0 = Tier 0, 1 = Tier 1, 2 = Tier 2.
    let mut ordered_coords: Vec<(u8, usize)> = Vec::with_capacity(infos.len());
    let t0_start = 0usize;
    for &idx in &tier0_idx {
        ordered_coords.push((0, idx));
    }
    let t1_start = ordered_coords.len();
    for &idx in &tier1_idx {
        ordered_coords.push((1, idx));
    }
    let t2_start = ordered_coords.len();
    for &idx in &tier2_idx {
        ordered_coords.push((2, idx));
    }
    let n_ord = ordered_coords.len();

    // Pre-rank valid rotations for each `(hand_card, ordered_coord)` and water-fill per-card quotas!
    let mut card_rots: Vec<Vec<([EdgeIdx; 6], u8)>> = Vec::with_capacity(hand_len);
    let mut card_totals: Vec<usize> = Vec::with_capacity(hand_len);
    for &cid in &state.hand {
        let base_pmask = card_outer_portal_mask(&state.cards, cid);
        let mut rots_per_coord = Vec::with_capacity(n_ord);
        let mut total = 0usize;
        for &(_, ci_idx) in &ordered_coords {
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
            rots_per_coord.push((rot_arr, cnt as u8));
            total += cnt;
        }
        card_rots.push(rots_per_coord);
        card_totals.push(total);
    }

    // Water-fill exact per-card quotas so sparse cards donate unused slots to richer cards.
    let mut quotas = vec![0usize; hand_len];
    let mut rem_cap = cap;
    let mut active: Vec<usize> = (0..hand_len).filter(|&i| card_totals[i] > 0).collect();
    while rem_cap > 0 && !active.is_empty() {
        let share = (rem_cap / active.len()).max(1);
        let mut next_active = Vec::with_capacity(active.len());
        let mut progress = false;
        for &hi in &active {
            if rem_cap == 0 {
                break;
            }
            let room = card_totals[hi].saturating_sub(quotas[hi]);
            let take = room.min(share).min(rem_cap);
            if take > 0 {
                quotas[hi] += take;
                rem_cap -= take;
                progress = true;
            }
            if quotas[hi] < card_totals[hi] {
                next_active.push(hi);
            }
        }
        if !progress {
            break;
        }
        active = next_active;
    }

    let mut emitted_mask: Vec<u8> = vec![0u8; n_ord];
    for (hi, &cid) in state.hand.iter().enumerate() {
        let budget = quotas[hi];
        if budget == 0 {
            continue;
        }
        emitted_mask.fill(0);
        let base_pmask = card_outer_portal_mask(&state.cards, cid);
        let rots = &card_rots[hi];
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
                coord: infos[ordered_coords[ord_i].1].coord,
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
            if try_emit(ord_i, 0, &mut emitted_mask, &mut added, out) {
                t1_floor += 1;
            }
        }
        let mut t2_floor = 0usize;
        for ord_i in t2_start..n_ord {
            if added >= budget || t2_floor >= 2 {
                break;
            }
            if try_emit(ord_i, 0, &mut emitted_mask, &mut added, out) {
                t2_floor += 1;
            }
        }

        // Step B: 100% Intact Lead-Portal Rotations on Tier 0!
        for ord_i in t0_start..t1_start {
            if added >= budget {
                break;
            }
            let ci = &infos[ordered_coords[ord_i].1];
            let (arr, cnt) = rots[ord_i];
            for (r_pos, &rot) in arr.iter().enumerate().take(usize::from(cnt)) {
                if added >= budget {
                    break;
                }
                let wmask = rotate_portal_mask(base_pmask, rot);
                if (wmask & ci.lead_portal_mask) != 0 {
                    try_emit(ord_i, r_pos, &mut emitted_mask, &mut added, out);
                }
            }
        }

        // Step C: Broad 360° Frontier 1-Rot-Per-Coord Sweep across all remaining Tier 1 & Tier 2!
        for ord_i in t1_start..n_ord {
            if added >= budget {
                break;
            }
            try_emit(ord_i, 0, &mut emitted_mask, &mut added, out);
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
                try_emit(ord_i, r_pos, &mut emitted_mask, &mut added, out);
            }
        }
    }
}
