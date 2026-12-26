use crate::board::{
    best_connected_explorer_on, card_outer_portal_mask, deterministic_cursed_branch,
    discard_hex_with_stack, explorer_sightline_edge, hex_sector_relative, internal_reachable_exits,
    occupied_or_pinned_coords, predict_next_sightline_ray_with_overlay,
    prioritized_placement_coords, rotate_portal_mask, sightline_ray, solo_step_explorer,
};
use crate::cards::{draw_top, mark_top_known, prepare_initial_pool, push_bottom_known};
use crate::config::{
    ArithmeticContractLaw, CharmCommandTreatment, ClockCoupling, ShadowPredatorMode,
    SoloArchetypeConfig, SoloConfig, SoloLuckMode, UsurperObsession,
};
use crate::modes::{
    active_goal_actor, active_goal_power_mask, apply_end_of_turn_archetype,
    apply_end_of_turn_erosion, check_clock_expiration, check_other_you_reunion, has_swappable_goal,
    lead_actor, objective_anchors, on_hazard_hit, on_hex_entered, on_post_board_change,
    on_restless_violation, push_charm_actions, push_command_actions, push_philosophy_actions,
    replace_active_goal, resolve_haul_theft_card, setup_archetype,
};
use crate::types::{
    AfterSoloMove, ArchetypeState, MarketTarget, MoveKind, SoloAction, SoloActor,
    SoloDefeatReason, SoloOutcome, SoloPhase, SoloState, SoloTelemetry, SplitMix64,
};
use labyrinth_deck::hash_seed_64;
use labyrinth_rules::graph::{
    get_candidate_placement_coords_unsorted, get_stealth_shortcuts, get_world_tile_type,
    has_any_path_connection_at, is_valid_tile_pos, resolve_outer_neighbor, BoardOverlay2,
    StepOutcome,
};
use labyrinth_rules::hex::{ALL_EDGES, hex_distance, world_to_local_edge};
use labyrinth_rules::types::{
    CardDef, CardId, EdgeIdx, ExplorerState, Facing, HexCoord, PlacedCard, Portal, Power,
    TurnOrderMode,
};
use std::sync::Arc;

/// Creates a fresh 1P solo game state from `seed`, `config`, and the canonical 120-card deck.
pub fn create_solo_game(
    seed: &str,
    config: SoloConfig,
    cards: Arc<[CardDef]>,
) -> Result<SoloState, String> {
    config.validate()?;
    let mut rng = SplitMix64::new(hash_seed_64(&format!("solo:{seed}")));
    let (mut pool, stripped_reserve) =
        prepare_initial_pool(&cards, config.common.charm_command, &mut rng);

    let (board, explorer, mode, phase) = setup_archetype(&config, &cards, &mut pool)?;

    // Hand size 3 (standard solo brief).
    let hand_n = 3usize.min(pool.len());
    let hand: Vec<CardId> = pool.drain(0..hand_n).collect();

    // Crossroads3 reserve for Void optional swaps (only when deck has room).
    let crossroads_n = 3usize.min(pool.len().saturating_sub(12));
    let crossroads_cards: Vec<CardId> = pool.drain(0..crossroads_n).collect();

    // Split remaining pool into draw_pile (+ optional clock_pile) + unseen_reserve!
    let (draw_pile, clock_pile, mut unseen_reserve) = match config.common.clock {
        ClockCoupling::DeckAsClock { deck_size } => {
            let dn = (deck_size as usize).min(pool.len());
            let draw = pool.drain(0..dn).collect();
            (draw, Vec::new(), pool)
        }
        ClockCoupling::SeparateClock { clock_turns } => {
            let cn = (clock_turns as usize).min(pool.len());
            let clock = pool.drain(0..cn).collect();
            (pool, clock, Vec::new())
        }
    };

    // Wave-2 CRN hygiene: ALWAYS draw face-up Persona cards and Rival head-start handicap cards
    // from the BACK of the unused box reserve AFTER dealing flower, goals, market, hand,
    // crossroads, draw_pile, and clock_pile so Controls & Treatments share 100% identical deals!
    let mut mode = mode;
    match (&config.archetype, &mut mode) {
        (
            SoloArchetypeConfig::UsurpersWake {
                obsession,
                rival_starting_claims,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if *obsession != UsurperObsession::None
                && let Some(p) = unseen_reserve.pop()
            {
                uw.usurper_persona = Some(p);
            }
            for _ in 0..*rival_starting_claims {
                if let Some(c) = unseen_reserve.pop() {
                    uw.rival_claimed.push(c);
                }
            }
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                stalker_signature,
                stalker_stun_on_match,
                open_goal_count,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) if *stalker_signature || *stalker_stun_on_match => {
            let pick_idx = if *open_goal_count == 1
                && let Some(Some(goal_id)) = sh.goals.first()
            {
                unseen_reserve
                    .iter()
                    .rposition(|&c| !crate::cards::shares_any_power(&cards, c, *goal_id))
                    .or_else(|| unseen_reserve.len().checked_sub(1))
            } else {
                unseen_reserve.len().checked_sub(1)
            };
            if let Some(idx) = pick_idx {
                sh.stalker_persona = Some(unseen_reserve.remove(idx));
            }
        }
        (
            SoloArchetypeConfig::PatronTour {
                taste_persona: true,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) => {
            pt.taste_persona = unseen_reserve.pop();
        }
        (
            SoloArchetypeConfig::TheOtherYou {
                mentor_persona,
                muse_on_bank,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) if *mentor_persona || *muse_on_bank => {
            oy.mentor_persona = unseen_reserve.pop();
        }
        _ => {}
    }

    let peak_board = board.len() as u16;
    let mut state = SoloState {
        rng,
        config: Arc::new(config),
        cards,
        board,
        explorer,
        hand,
        draw_pile,
        clock_pile,
        discard_pile: Vec::new(),
        crossroads_cards,
        stripped_reserve,
        unseen_reserve: Arc::from(unseen_reserve),
        known_top_deck_count: 0,
        known_bottom_deck_count: 0,
        turn: 1,
        turn_played_card: false,
        turn_moved: false,
        turn_chain_powers_mask: 0,
        turn_loud: false,
        turn_score_gained: 0,
        turn_scored_coords: Vec::new(),
        last_placed_coord: None,
        primary_triggered_hex: None,
        primary_idle_turns: 0,
        partner_idle_turns: 0,
        primary_last_idle_coord: None,
        partner_last_idle_coord: None,
        sanctuary_active_turn: None,
        sanctuary_last_turn: None,
        phase,
        mode,
        telemetry: SoloTelemetry {
            turns: 1,
            peak_board_cards: peak_board,
            ..SoloTelemetry::default()
        },
    };
    on_post_board_change(&mut state);
    Ok(state)
}

/// Returns all exact uncapped legal actions (used by `proptest` and `RandomAgent`).
pub fn get_all_legal_actions(state: &SoloState) -> Vec<SoloAction> {
    collect_legal_actions(state, usize::MAX)
}

/// Returns up to `max_actions` legal actions using per-card quotas and objective proximity
/// anchors so `MAX_CANDIDATE_ACTIONS = 64` never starves distant Gates/Destinations (fixes M4!).
pub fn get_legal_actions(state: &SoloState, max_actions: usize) -> Vec<SoloAction> {
    collect_legal_actions(state, max_actions.max(1))
}

fn collect_legal_actions(state: &SoloState, cap: usize) -> Vec<SoloAction> {
    let mut out = Vec::with_capacity(cap.min(64));
    match &state.phase {
        SoloPhase::GameOver { .. } => return out,
        SoloPhase::SetupAssignTributes => {
            if let SoloArchetypeConfig::DevilsArithmetic { tribute_split, .. } =
                state.config.archetype
            {
                let perms = unique_perms_3(tribute_split);
                for p in perms {
                    out.push(SoloAction::AssignTributes { counts: p });
                }
            }
        }
        SoloPhase::ChooseLead => {
            out.push(SoloAction::ChooseLead { primary: true });
            out.push(SoloAction::ChooseLead { primary: false });
        }
        SoloPhase::ChooseTurnOrder => {
            out.push(SoloAction::ChooseTurnOrder { play_first: true });
            out.push(SoloAction::ChooseTurnOrder { play_first: false });
        }
        SoloPhase::PlayCard { .. } => {
            collect_play_card_actions(state, cap, &mut out);
            if out.is_empty() {
                // Sealed-maze fallback (fixes M5: never return 0 legal actions!).
                out.push(SoloAction::PassSealedPlacement);
            }
        }
        SoloPhase::ChoosePower { played_card_id, .. } => {
            let powers = state.card(*played_card_id).powers;
            for p in powers {
                if is_power_live(state, p) {
                    out.push(SoloAction::ChoosePower { power: p });
                }
            }
            // Always allow DeclinePower (fixes M2: persisted chain mask across Greed!).
            out.push(SoloAction::DeclinePower);
        }
        SoloPhase::ResolvePower {
            power,
            source_card_id,
            ..
        } => {
            collect_power_targets(state, *power, *source_card_id, cap, &mut out);
            if out.is_empty() {
                out.push(SoloAction::PowerFizzle);
            }
        }
        SoloPhase::Move {
            actor,
            kind,
            steps_remaining,
            ..
        } => {
            let exp = get_actor_explorer(state, *actor);
            // Push StepMove BEFORE SplitPivot so rollout tie-breaks advance forward rather than
            // flipping 180 degrees backward on Step 1!
            match solo_step_explorer(state, exp) {
                StepOutcome::Choice { options } => {
                    if matches!(kind, MoveKind::CursedMarch) {
                        out.push(SoloAction::StepMove {
                            branch: Some(deterministic_cursed_branch(options)),
                        });
                    } else {
                        out.push(SoloAction::StepMove {
                            branch: Some(options[0].branch),
                        });
                        out.push(SoloAction::StepMove {
                            branch: Some(options[1].branch),
                        });
                    }
                }
                StepOutcome::Move { .. } | StepOutcome::DeadEnd | StepOutcome::Void => {
                    out.push(SoloAction::StepMove { branch: None });
                }
            }
            if let MoveKind::Command {
                split_pivot_available: true,
                ..
            } = kind
                && *steps_remaining > 0
            {
                out.push(SoloAction::SplitPivot {
                    facing: exp.facing.flip(),
                });
            }
        }
        SoloPhase::ChooseSwapGoal { actor, .. } => {
            out.push(SoloAction::ChooseSwapGoal {
                swap: false,
                card_id: None,
            });
            if has_swappable_goal(state, *actor) {
                if !state.crossroads_cards.is_empty() {
                    for &cid in &state.crossroads_cards {
                        out.push(SoloAction::ChooseSwapGoal {
                            swap: true,
                            card_id: Some(cid),
                        });
                    }
                } else if !state.draw_pile.is_empty() {
                    out.push(SoloAction::ChooseSwapGoal {
                        swap: true,
                        card_id: None,
                    });
                }
            }
        }
        SoloPhase::ChooseLuckDiscard { .. } => {
            for &cid in &state.hand {
                out.push(SoloAction::DiscardLuckCard { card_id: cid });
            }
            if out.is_empty() {
                out.push(SoloAction::DeclinePower);
            }
        }
        SoloPhase::ChooseOuroborosRewardRotate => {
            out.push(SoloAction::OuroborosSkipRotate);
            let protected = occupied_or_pinned_coords(state);
            let gates = if let ArchetypeState::Ouroboros(ob) = &state.mode {
                ob.gate_coords
            } else {
                [HexCoord::ORIGIN; 3]
            };
            let reward_any = matches!(
                state.config.archetype,
                SoloArchetypeConfig::OuroborosHex {
                    goal_match_reward: crate::config::OuroborosReward::FreeRotateAny,
                    ..
                }
            );
            let playmat = state.config.common.board.playmat_spec();
            // Allow rotating Gates ±60° directly as well as uninhabited non-Gate cards (connectivity-checked!).
            for gc in gates {
                if gc == state.explorer.pos.coord {
                    continue;
                }
                if let Some(placed) = state.board.get(&gc) {
                    for &delta in &[1u8, 5u8] {
                        let rot = (placed.rotation + delta) % 6;
                        if rotation_preserves_connectivity(state, placed.coord, rot, playmat) {
                            out.push(SoloAction::OuroborosFreeRotate {
                                coord: placed.coord,
                                rotation: rot,
                            });
                            if out.len() >= cap {
                                return out;
                            }
                        }
                    }
                }
            }
            for placed in state.board.values() {
                if protected.contains(&placed.coord) || gates.contains(&placed.coord) {
                    continue;
                }
                let rots: &[EdgeIdx] = if reward_any {
                    &[1, 2, 3, 4, 5]
                } else {
                    &[1, 5]
                };
                for &delta in rots {
                    let rot = (placed.rotation + delta) % 6;
                    if rotation_preserves_connectivity(state, placed.coord, rot, playmat) {
                        out.push(SoloAction::OuroborosFreeRotate {
                            coord: placed.coord,
                            rotation: rot,
                        });
                        if out.len() >= cap {
                            return out;
                        }
                    }
                }
            }
        }
        SoloPhase::ChooseCasingTheft { .. } => {
            out.push(SoloAction::ChooseCasingTheft { keep_index: 0 });
            out.push(SoloAction::ChooseCasingTheft { keep_index: 1 });
        }
        SoloPhase::ChoosePeekOrder { .. } => {
            out.push(SoloAction::ChoosePeekOrder { swap_top_two: false });
            out.push(SoloAction::ChoosePeekOrder { swap_top_two: true });
        }
    }
    if out.len() > cap {
        out.truncate(cap);
    }
    out
}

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
fn collect_play_card_actions(state: &SoloState, cap: usize, out: &mut Vec<SoloAction>) {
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
        (SoloArchetypeConfig::PatronTour { scoring, .. }, ArchetypeState::PatronTour(pt)) => {
            if *scoring == crate::config::PatronScoring::ReverseLantern {
                if let Some(ec) = sightline_ray(
                    &state.board,
                    state.explorer.pos.coord,
                    explorer_sightline_edge(state.explorer),
                )
                .1
                {
                    push_t1(ec);
                }
                let sleep_fwd = labyrinth_rules::hex::neighbor_coord(pt.patron.pos.coord, pt.patron_edge);
                if !state.board.contains_key(&sleep_fwd) {
                    push_t1(sleep_fwd);
                }
            } else {
                if let Some(ec) = sightline_ray(&state.board, pt.patron.pos.coord, pt.patron_edge).1 {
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
            SoloArchetypeConfig::TheOtherYou {
                synergy: crate::config::OtherYouSynergy::TwinSightline,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            if let Some(ec) = sightline_ray(
                &state.board,
                state.explorer.pos.coord,
                explorer_sightline_edge(state.explorer),
            )
            .1
            {
                push_t1(ec);
            }
            if let Some(ec) = sightline_ray(
                &state.board,
                oy.partner.pos.coord,
                explorer_sightline_edge(oy.partner),
            )
            .1
            {
                push_t1(ec);
            }
        }
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode: crate::config::HeistSubMode::WatchmanSpotlight,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => {
            if let Some(w) = nh.watchman {
                if let Some(ec) = sightline_ray(&state.board, w.pos.coord, nh.watchman_edge).1 {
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
            SoloArchetypeConfig::UsurpersWake {
                rival_board_mode, ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) if *rival_board_mode != crate::config::RivalBoardMode::OffBoardMarket => {
            if let Some(rp) = uw.rival_pawn {
                if let Some(ec) = sightline_ray(&state.board, rp.pos.coord, uw.rival_edge).1 {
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
                if let Some(ec) = sightline_ray(&state.board, h.pos.pos.coord, h.gaze_edge).1 {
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

    // For Ferryman / Ouroboros / NoHonor, include nearest objective frontier coords in Tier 1.
    if matches!(
        state.mode,
        ArchetypeState::Ferryman(_) | ArchetypeState::Ouroboros(_) | ArchetypeState::NoHonor(_)
    ) {
        let anchors = objective_anchors(state);
        let mut obj_cands: Vec<(i16, u8, HexCoord)> = infos
            .iter()
            .filter(|ci| ci.lead_portal_mask == 0)
            .map(|ci| {
                let d = anchors
                    .iter()
                    .filter(|&&a| a != lead_coord)
                    .map(|&a| hex_distance(ci.coord, a))
                    .min()
                    .unwrap_or(ci.lead_dist);
                (d, ci.sector, ci.coord)
            })
            .collect();
        obj_cands.sort_by_key(|&(d, s, c)| (d, s, c.q, c.r));
        for (_, _, c) in obj_cands.into_iter().take(3) {
            push_t1(c);
        }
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

pub fn is_power_live(state: &SoloState, p: Power) -> bool {
    is_power_live_inner(state, p, 0)
}

fn is_power_live_inner(state: &SoloState, p: Power, visited_meta: u16) -> bool {
    // Prevent indirect Faith <-> Wit <-> Lust cycles while respecting turn chain mask.
    if (state.turn_chain_powers_mask & p.bit()) != 0 || (visited_meta & p.bit()) != 0 {
        return false;
    }
    if matches!(
        state.config.common.charm_command,
        CharmCommandTreatment::StripDeck91 | CharmCommandTreatment::DeadCharmCommand
    ) && matches!(p, Power::Charm | Power::Command)
    {
        return false;
    }
    if state.is_sanctuary_power(p) {
        return !state.is_sanctuary_on_cooldown();
    }
    let next_visited = visited_meta | p.bit();
    match p {
        Power::Luck => !state.draw_pile.is_empty(),
        Power::Greed => {
            let max_g = state.config.common.greed_chain_limit.unwrap_or(u8::MAX);
            if let SoloPhase::ChoosePower { greed_depth, .. }
            | SoloPhase::ResolvePower { greed_depth, .. } = state.phase
            {
                greed_depth < max_g && !state.draw_pile.is_empty()
            } else {
                !state.draw_pile.is_empty()
            }
        }
        Power::Philosophy => {
            if state.hand.is_empty() {
                return false;
            }
            let mut tmp = Vec::with_capacity(4);
            push_philosophy_actions(state, &mut tmp);
            !tmp.is_empty()
        }
        Power::Faith => {
            let gm = active_goal_power_mask(state);
            Power::ALL.iter().any(|&gp| {
                (gm & gp.bit()) != 0 && gp != Power::Faith && is_power_live_inner(state, gp, next_visited)
            })
        }
        Power::Charm => {
            let mut tmp = Vec::with_capacity(4);
            push_charm_actions(state, &mut tmp);
            !tmp.is_empty()
        }
        Power::Command => {
            let mut tmp = Vec::with_capacity(4);
            push_command_actions(state, &mut tmp);
            !tmp.is_empty()
        }
        Power::Wit => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            let Some(placed) = state.board.get(&lead_exp.pos.coord) else {
                return false;
            };
            state
                .card(placed.card_id)
                .powers
                .iter()
                .any(|&wp| wp != Power::Wit && is_power_live_inner(state, wp, next_visited))
        }
        Power::Lust => state.hand.iter().any(|&hc| {
            state
                .card(hc)
                .powers
                .iter()
                .any(|&lp| lp != Power::Lust && is_power_live_inner(state, lp, next_visited))
        }),
        Power::Stealth => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            !get_stealth_shortcuts(&state.board, &state.cards, lead_exp.pos, true).is_empty()
        }
        Power::Logic | Power::Brawn | Power::Deviance | Power::Creativity | Power::KnowHow => {
            let mut tmp = Vec::with_capacity(1);
            collect_power_targets(state, p, 0, 1, &mut tmp);
            !tmp.is_empty()
        }
        Power::Gusto | Power::Curiosity => true,
    }
}

fn collect_power_targets(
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
            let to_limit = if cap == usize::MAX { tos.len() } else { 6.min(tos.len()) };
            let rot_cap_per_pair = if cap == usize::MAX || cap <= 2 { 6usize } else { 2usize };
            for from in froms {
                let Some(placed) = state.board.get(&from) else {
                    continue;
                };
                for &to in &tos[..to_limit] {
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

/// Applies a single legal `SoloAction` purely, returning a new `SoloState`.
pub fn apply_action(prev: &SoloState, action: SoloAction) -> Result<SoloState, String> {
    let mut state = prev.clone();
    apply_action_mut(&mut state, action)?;
    Ok(state)
}

/// Applies a single legal `SoloAction` in place (zero-clone hot path for MCTS/rollouts/eval!).
pub fn apply_action_mut(state: &mut SoloState, action: SoloAction) -> Result<(), String> {
    if matches!(state.phase, SoloPhase::GameOver { .. }) {
        return Err("game is already over".into());
    }
    state.telemetry.actions_applied += 1;

    match action {
        SoloAction::AssignTributes { counts } => {
            if !matches!(state.phase, SoloPhase::SetupAssignTributes) {
                return Err("not in SetupAssignTributes".into());
            }
            let is_fine_print = matches!(
                state.config.archetype,
                SoloArchetypeConfig::DevilsArithmetic {
                    contract_law: ArithmeticContractLaw::FinePrint,
                    ..
                }
            );
            if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
                let mut pool: Vec<CardId> = Vec::with_capacity(16);
                for p in &mut da.tribute_piles {
                    pool.append(p);
                }
                let expected: usize = counts.iter().map(|&c| c as usize).sum();
                if pool.len() != expected {
                    return Err("tribute permutation sum mismatch".into());
                }
                for (i, &cnt) in counts.iter().enumerate() {
                    da.tribute_counts[i] = cnt;
                    da.tribute_piles[i] = pool.drain(0..cnt as usize).collect();
                    da.locked_power[i] = if is_fine_print && cnt == 1 {
                        Some(state.cards[(da.contracts[i] as usize) - 1].powers[1])
                    } else {
                        None
                    };
                }
            }
            state.phase = match state.config.common.turn_order {
                TurnOrderMode::PlayThenMove => SoloPhase::PlayCard {
                    is_greed_bonus: false,
                    greed_depth: 0,
                },
                TurnOrderMode::MoveThenPlay => {
                    begin_primary_move_phase(state, AfterSoloMove::PlayCard)
                }
                TurnOrderMode::ChoicePerTurn => SoloPhase::ChooseTurnOrder,
            };
        }
        SoloAction::ChooseLead { primary } => {
            if !matches!(state.phase, SoloPhase::ChooseLead) {
                return Err("not in ChooseLead".into());
            }
            if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                oy.lead_is_a = primary;
            }
            state.phase = match state.config.common.turn_order {
                TurnOrderMode::PlayThenMove => SoloPhase::PlayCard {
                    is_greed_bonus: false,
                    greed_depth: 0,
                },
                TurnOrderMode::MoveThenPlay => {
                    begin_primary_move_phase(state, AfterSoloMove::PlayCard)
                }
                TurnOrderMode::ChoicePerTurn => SoloPhase::ChooseTurnOrder,
            };
        }
        SoloAction::ChooseTurnOrder { play_first } => {
            if !matches!(state.phase, SoloPhase::ChooseTurnOrder) {
                return Err("not in ChooseTurnOrder".into());
            }
            if play_first {
                state.phase = SoloPhase::PlayCard {
                    is_greed_bonus: false,
                    greed_depth: 0,
                };
            } else {
                state.phase = begin_primary_move_phase(state, AfterSoloMove::PlayCard);
            }
        }
        SoloAction::PlayCard {
            card_id,
            coord,
            rotation,
        } => {
            let SoloPhase::PlayCard {
                is_greed_bonus,
                greed_depth,
            } = state.phase
            else {
                return Err("not in PlayCard".into());
            };
            let idx = state
                .hand
                .iter()
                .position(|&c| c == card_id)
                .ok_or_else(|| "card not in hand".to_string())?;
            state.hand.remove(idx);
            let old = state
                .board
                .insert(coord, PlacedCard::new(card_id, coord, rotation));
            if let Some(prev_placed) = old {
                // ReplaceToDiscard cleanly conserves any replaced card + under_stack.
                state.discard_pile.push(prev_placed.card_id);
                for &uid in prev_placed.under_stack_slice() {
                    state.discard_pile.push(uid);
                }
            }
            state.telemetry.peak_board_cards =
                state.telemetry.peak_board_cards.max(state.board.len() as u16);
            state.turn_played_card = true;
            state.last_placed_coord = Some(coord);

            if let ArchetypeState::Ferryman(f) = &mut state.mode {
                let keep_farther = matches!(
                    state.config.archetype,
                    SoloArchetypeConfig::TheFerryman {
                        next_destination: crate::config::NextDestRule::FarthestPlacementThisTurn,
                        ..
                    }
                );
                f.last_placed_coord = match (keep_farther, f.last_placed_coord) {
                    (true, Some(prev_c))
                        if hex_distance(f.dest_coord, prev_c) > hex_distance(f.dest_coord, coord) =>
                    {
                        Some(prev_c)
                    }
                    _ => Some(coord),
                };
            }

            on_post_board_change(state);
            if matches!(state.phase, SoloPhase::GameOver { .. }) {
                return Ok(());
            }

            // Record offered live powers for telemetry.
            for p in state.card(card_id).powers {
                if is_power_live(state, p) {
                    state.telemetry.power_offered[p.index()] += 1;
                }
            }
            state.phase = SoloPhase::ChoosePower {
                played_card_id: card_id,
                is_greed_bonus,
                greed_depth,
            };
        }
        SoloAction::PassSealedPlacement => {
            if !matches!(state.phase, SoloPhase::PlayCard { .. }) {
                return Err("not in PlayCard".into());
            }
            state.phase = SoloPhase::GameOver {
                outcome: SoloOutcome::Defeat(SoloDefeatReason::MazeSealed),
            };
        }
        SoloAction::ChoosePower { power } => {
            let SoloPhase::ChoosePower {
                played_card_id,
                is_greed_bonus,
                greed_depth,
            } = state.phase
            else {
                return Err("not in ChoosePower".into());
            };
            if !is_power_live(state, power) {
                return Err("selected power is not live".into());
            }
            record_power_activation(state, power, None);
            state.phase = SoloPhase::ResolvePower {
                power,
                source_card_id: played_card_id,
                is_greed_bonus,
                greed_depth,
            };
        }
        SoloAction::DeclinePower => match state.phase {
            SoloPhase::ChoosePower { is_greed_bonus, .. } => {
                state.telemetry.powers_declined += 1;
                advance_after_power(state, is_greed_bonus);
            }
            SoloPhase::ChooseLuckDiscard {
                is_greed_bonus,
                is_ouroboros_reward,
                ..
            } => {
                if is_ouroboros_reward {
                    if let ArchetypeState::Ouroboros(ob) = &mut state.mode {
                        ob.reward_available = false;
                        ob.reward_used_this_turn = true;
                    }
                    end_turn(state);
                } else {
                    advance_after_power(state, is_greed_bonus);
                }
            }
            SoloPhase::SetupAssignTributes
            | SoloPhase::ChooseLead
            | SoloPhase::ChooseTurnOrder
            | SoloPhase::PlayCard { .. }
            | SoloPhase::ResolvePower { .. }
            | SoloPhase::Move { .. }
            | SoloPhase::ChooseSwapGoal { .. }
            | SoloPhase::ChooseOuroborosRewardRotate
            | SoloPhase::ChooseCasingTheft { .. }
            | SoloPhase::ChoosePeekOrder { .. }
            | SoloPhase::GameOver { .. } => {
                return Err("not in ChoosePower/ChooseLuckDiscard".into());
            }
        },
        SoloAction::PowerFizzle => {
            let SoloPhase::ResolvePower { is_greed_bonus, .. } = state.phase else {
                return Err("not in ResolvePower".into());
            };
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::StepMove { branch } => {
            resolve_step_move(state, branch)?;
        }
        SoloAction::SplitPivot { facing } => {
            if let SoloPhase::Move {
                actor,
                kind:
                    MoveKind::Command {
                        ignore_hazards,
                        split_pivot_available: true,
                    },
                steps_remaining,
                after,
                start_coord,
                hit_hazard_this_move,
                entered_other_hex_this_move,
            } = state.phase
            {
                let exp = get_actor_explorer_mut(state, actor);
                exp.facing = facing;
                state.phase = SoloPhase::Move {
                    actor,
                    steps_remaining,
                    kind: MoveKind::Command {
                        ignore_hazards,
                        split_pivot_available: false,
                    },
                    after,
                    start_coord,
                    hit_hazard_this_move,
                    entered_other_hex_this_move,
                };
            } else {
                return Err("SplitPivot not legal here".into());
            }
        }
        SoloAction::ChooseSwapGoal { swap, card_id } => {
            let SoloPhase::ChooseSwapGoal { actor, after } = state.phase else {
                return Err("not in ChooseSwapGoal".into());
            };
            if swap && has_swappable_goal(state, actor) {
                if let Some(cid) = card_id
                    && let Some(pos) = state.crossroads_cards.iter().position(|&c| c == cid)
                {
                    let picked = state.crossroads_cards.remove(pos);
                    replace_active_goal(state, actor, picked);
                    if let Some(repl) = draw_top(state) {
                        state.crossroads_cards.push(repl);
                    }
                } else if let Some(drawn) = draw_top(state) {
                    replace_active_goal(state, actor, drawn);
                }
            }
            resume_after_move(state, after);
        }
        SoloAction::DiscardLuckCard { card_id } => {
            let SoloPhase::ChooseLuckDiscard {
                discard_remaining: rem,
                is_greed_bonus,
                greed_depth,
                is_ouroboros_reward,
            } = state.phase
            else {
                return Err("not in ChooseLuckDiscard".into());
            };
            let pos = state
                .hand
                .iter()
                .position(|&c| c == card_id)
                .ok_or_else(|| "card not in hand".to_string())?;
            state.hand.remove(pos);
            if !is_ouroboros_reward
                && matches!(
                    state.config.common.luck_mode,
                    SoloLuckMode::Draw2Keep3ReturnBottom
                )
            {
                push_bottom_known(state, card_id);
            } else {
                state.discard_pile.push(card_id);
            }
            if is_ouroboros_reward {
                if let ArchetypeState::Ouroboros(ob) = &mut state.mode {
                    ob.reward_available = false;
                    ob.reward_used_this_turn = true;
                }
                end_turn(state);
            } else if rem <= 1 || state.hand.len() <= 3 {
                advance_after_power(state, is_greed_bonus);
            } else {
                state.phase = SoloPhase::ChooseLuckDiscard {
                    discard_remaining: rem - 1,
                    is_greed_bonus,
                    greed_depth,
                    is_ouroboros_reward: false,
                };
            }
        }
        SoloAction::ChooseCasingTheft { keep_index } => {
            let SoloPhase::ChooseCasingTheft { options } = state.phase else {
                return Err("not in ChooseCasingTheft".into());
            };
            let (keep, drop_c) = if keep_index == 0 {
                (options[0], options[1])
            } else {
                (options[1], options[0])
            };
            state.discard_pile.push(drop_c);
            if !resolve_haul_theft_card(state, keep) {
                finish_turn_rollover(state);
            }
        }
        SoloAction::ChoosePeekOrder { swap_top_two } => {
            if !matches!(state.phase, SoloPhase::ChoosePeekOrder { .. }) {
                return Err("not in ChoosePeekOrder".into());
            }
            if swap_top_two && state.draw_pile.len() >= 2 {
                state.draw_pile.swap(0, 1);
            }
            if let Some(card) = draw_top(state) {
                if !resolve_haul_theft_card(state, card) {
                    finish_turn_rollover(state);
                }
            } else {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                };
            }
        }
        SoloAction::OuroborosFreeRotate { coord, rotation } => {
            if !matches!(state.phase, SoloPhase::ChooseOuroborosRewardRotate) {
                return Err("not in ChooseOuroborosRewardRotate".into());
            }
            if let Some(p) = state.board.get_mut(&coord) {
                p.rotation = rotation % 6;
            }
            if let ArchetypeState::Ouroboros(ob) = &mut state.mode {
                ob.reward_available = false;
                ob.reward_used_this_turn = true;
            }
            on_post_board_change(state);
            if !matches!(state.phase, SoloPhase::GameOver { .. }) {
                end_turn(state);
            }
        }
        SoloAction::OuroborosSkipRotate => {
            if !matches!(state.phase, SoloPhase::ChooseOuroborosRewardRotate) {
                return Err("not in ChooseOuroborosRewardRotate".into());
            }
            if let ArchetypeState::Ouroboros(ob) = &mut state.mode {
                ob.reward_available = false;
                ob.reward_used_this_turn = true;
            }
            end_turn(state);
        }
        // ---- Power Resolutions ----
        power_act @ (SoloAction::PowerCuriosity { .. }
        | SoloAction::PowerCharmPawn { .. }
        | SoloAction::PowerCharmHunterDir { .. }
        | SoloAction::PowerCharmSwapTributes { .. }
        | SoloAction::PowerCharmMuteContract { .. }
        | SoloAction::PowerCharmLockContractPower { .. }
        | SoloAction::PowerCharmRotateContracts { .. }
        | SoloAction::PowerCharmConcealPower { .. }
        | SoloAction::PowerCharmRivalBounce
        | SoloAction::PowerCharmFerryMove { .. }
        | SoloAction::PowerCharmRotateGate { .. }
        | SoloAction::PowerCharmPeekTop2
        | SoloAction::PowerGusto
        | SoloAction::PowerCommandPawn { .. }
        | SoloAction::PowerCommandSplitMove
        | SoloAction::PowerCommandSwapContracts { .. }
        | SoloAction::PowerCommandTransferTribute { .. }
        | SoloAction::PowerCommandSwapGateTaboo
        | SoloAction::PowerCommandSprint
        | SoloAction::PowerCommandRivalPlace { .. }
        | SoloAction::PowerCommandFerryMove2 { .. }
        | SoloAction::PowerCommandTeleportGate { .. }
        | SoloAction::PowerStealth { .. }
        | SoloAction::PowerLogic { .. }
        | SoloAction::PowerBrawn { .. }
        | SoloAction::PowerDeviance { .. }
        | SoloAction::PowerCreativity { .. }
        | SoloAction::PowerKnowHow { .. }
        | SoloAction::PowerSanctuary
        | SoloAction::PowerLuck
        | SoloAction::PowerPhilosophy { .. }
        | SoloAction::PowerPhilosophyPermute { .. }
        | SoloAction::PowerFaith { .. }
        | SoloAction::PowerWit { .. }
        | SoloAction::PowerGreed
        | SoloAction::PowerLust { .. }) => {
            let SoloPhase::ResolvePower {
                is_greed_bonus,
                greed_depth,
                source_card_id,
                ..
            } = state.phase
            else {
                return Err("not in ResolvePower".into());
            };
            apply_power_resolution(state, power_act, source_card_id, is_greed_bonus, greed_depth)?;
        }
    }

    Ok(())
}

/// Centralized side-effect/telemetry tracker for BOTH direct `ChoosePower` and indirect
/// `Faith`/`Wit`/`Lust` chains so loudness (`ShadowHunt`), Sanctuary/Greed/Luck counts, and
/// `two_power_chain_counts` are never bypassed!
fn record_power_activation(state: &mut SoloState, power: Power, indirect_source: Option<Power>) {
    if let Some(src) = indirect_source {
        state
            .telemetry
            .two_power_chain_counts
            .push((src.index() as u8, power.index() as u8));
    } else {
        state.telemetry.power_picked[power.index()] += 1;
    }
    if state.is_sanctuary_power(power) {
        state.telemetry.sanctuary_uses += 1;
    }
    if power == Power::Greed {
        state.telemetry.greed_uses += 1;
    }
    if power == Power::Luck {
        state.telemetry.luck_uses += 1;
    }
    let is_gaze_dare = matches!(
        state.config.archetype,
        SoloArchetypeConfig::ShadowHunt {
            gaze_dare: true,
            ..
        }
    );
    if !is_gaze_dare
        && power == Power::Command
        && let ArchetypeState::ShadowHunt(sh) = &mut state.mode
        && sh.dared_this_turn
    {
        // Audit Loop 3 M2 + Wave-3 DareOnly Bounty clawback: prevent MoveThenPlay Dare+Command loophole!
        let claw = 1 + i16::from(sh.dared_bounty_this_turn);
        sh.dared_this_turn = false;
        sh.dared_bounty_this_turn = false;
        sh.points = (sh.points - claw).max(0);
    }
    if matches!(power, Power::Charm | Power::Command)
        && let ArchetypeState::OtherYou(oy) = &mut state.mode
    {
        oy.used_cc_this_turn = true;
    }
    // Wave-3 `mentor_persona` OR Wave-4 O2 `CrossTwinResonance`: activating a Power matching the
    // Mentor card (or the OTHER Twin's active Goal card!) while in Harmonic Orbit (`dist 2..=3`)
    // grants +1 bonus Goal hit (capped at once per turn!).
    let cfg_clone = state.config.clone();
    if let (
        SoloArchetypeConfig::TheOtherYou {
            mentor_persona,
            synergy,
            goal_entries_to_bank,
            goal_quota_each,
            ..
        },
        ArchetypeState::OtherYou(oy),
    ) = (&cfg_clone.archetype, &mut state.mode)
        && !oy.mentor_triggered_this_turn
        && (2..=3).contains(&hex_distance(state.explorer.pos.coord, oy.partner.pos.coord))
    {
        let trigger_card = if *mentor_persona {
            oy.mentor_persona
        } else if *synergy == crate::config::OtherYouSynergy::CrossTwinResonance {
            if oy.lead_is_a { oy.goal_b } else { oy.goal_a }
        } else {
            None
        };
        if let Some(tc) = trigger_card
            && (state.cards[(tc as usize) - 1].power_mask() & power.bit()) != 0
        {
            let quota = *goal_quota_each as usize;
            let can_a =
                !oy.spent_a && oy.banked_a.len() < quota && !oy.pending_bank_a && oy.goal_a.is_some();
            let can_b =
                !oy.spent_b && oy.banked_b.len() < quota && !oy.pending_bank_b && oy.goal_b.is_some();
            // For CrossTwinResonance, prefer awarding the hit to the OTHER Twin's Goal matched!
            let prefer_a = if *synergy == crate::config::OtherYouSynergy::CrossTwinResonance
                && !*mentor_persona
            {
                !oy.lead_is_a
            } else {
                oy.lead_is_a
            };
            let grant_a = if prefer_a { can_a } else { !can_b && can_a };
            let grant_b = if prefer_a { !can_a && can_b } else { can_b };
            if grant_a {
                oy.hits_a = oy.hits_a.saturating_add(1).min(*goal_entries_to_bank);
                if oy.hits_a >= *goal_entries_to_bank {
                    oy.pending_bank_a = true;
                }
                oy.hit_a_this_turn = true;
                oy.mentor_triggered_this_turn = true;
                oy.mentor_triggers += 1;
                state.turn_score_gained += 1;
                state.telemetry.made_progress_this_turn = true;
            } else if grant_b {
                oy.hits_b = oy.hits_b.saturating_add(1).min(*goal_entries_to_bank);
                if oy.hits_b >= *goal_entries_to_bank {
                    oy.pending_bank_b = true;
                }
                oy.hit_b_this_turn = true;
                oy.mentor_triggered_this_turn = true;
                oy.mentor_triggers += 1;
                state.turn_score_gained += 1;
                state.telemetry.made_progress_this_turn = true;
            }
        }
    }
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::ShadowHunt {
                stalker_signature: true,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            if let Some(sp) = sh.stalker_persona
                && (state.cards[(sp as usize) - 1].power_mask() & power.bit()) != 0
            {
                state.turn_loud = true;
            }
        }
        _ => {
            if matches!(power, Power::Gusto | Power::Greed | Power::Stealth) {
                state.turn_loud = true;
            }
        }
    }
    state.turn_chain_powers_mask |= power.bit();
}

fn reset_actor_idle(state: &mut SoloState, actor: SoloActor) {
    match actor {
        SoloActor::Primary => {
            state.primary_idle_turns = 0;
            state.primary_last_idle_coord = None;
        }
        SoloActor::Partner => {
            state.partner_idle_turns = 0;
            state.partner_last_idle_coord = None;
        }
        SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {}
    }
}

fn coord_has_path_neighbor(
    board: &labyrinth_rules::types::BoardMap,
    cards: &[CardDef],
    coord: HexCoord,
    playmat: Option<labyrinth_rules::types::PlaymatSpec>,
) -> bool {
    let Some(placed) = board.get(&coord) else {
        return false;
    };
    for edge in ALL_EDGES {
        if !get_world_tile_type(placed, cards, edge).has_outer_portal() {
            continue;
        }
        let (n_coord, target_edge) = resolve_outer_neighbor(coord, edge, playmat);
        if let Some(neighbor) = board.get(&n_coord)
            && get_world_tile_type(neighbor, cards, target_edge).has_outer_portal()
        {
            return true;
        }
    }
    false
}

/// Monotonic path-connectivity validator (Audit Loop 2 H4):
/// 1. Every `newly_placed_or_rotated` coord present in `after` has >= 1 path-connected neighbor
///    (when `after.len() > 1`).
/// 2. No surviving card that had >= 1 path-connected neighbor in `before` drops to 0 in `after`.
/// 3. No two surviving cards in the same path-connected component in `before` end up in different
///    components in `after` (forbids multi-card island splits while allowing moves next to
///    pre-existing eroded/devoured orphans).
fn preserves_or_improves_connectivity(
    before: &labyrinth_rules::types::BoardMap,
    after: &labyrinth_rules::types::BoardMap,
    cards: &[CardDef],
    newly_placed_or_rotated: &[HexCoord],
    playmat: Option<labyrinth_rules::types::PlaymatSpec>,
) -> bool {
    if after.len() <= 1 {
        return true;
    }
    for &c in newly_placed_or_rotated {
        if after.contains_key(&c) && !coord_has_path_neighbor(after, cards, c, playmat) {
            return false;
        }
    }
    let mut b_coords = [HexCoord::ORIGIN; 128];
    let mut b_len = 0usize;
    for &c in before.keys() {
        if b_len < 128 {
            b_coords[b_len] = c;
            b_len += 1;
        }
    }
    let mut a_coords = [HexCoord::ORIGIN; 128];
    let mut a_len = 0usize;
    for &c in after.keys() {
        if a_len < 128 {
            a_coords[a_len] = c;
            a_len += 1;
        }
    }

    let assign_comps = |board: &labyrinth_rules::types::BoardMap,
                        coords: &[HexCoord],
                        comp_out: &mut [u8; 128],
                        deg_out: &mut [u8; 128]| {
        let mut next_comp = 1u8;
        let mut queue = [0usize; 128];
        for start in 0..coords.len() {
            if comp_out[start] != 0 {
                continue;
            }
            let cid = next_comp;
            next_comp = next_comp.saturating_add(1);
            comp_out[start] = cid;
            let mut qh = 0usize;
            let mut qt = 0usize;
            queue[qt] = start;
            qt += 1;
            while qh < qt {
                let u = queue[qh];
                qh += 1;
                let uc = coords[u];
                let Some(placed) = board.get(&uc) else {
                    continue;
                };
                for edge in ALL_EDGES {
                    if !get_world_tile_type(placed, cards, edge).has_outer_portal() {
                        continue;
                    }
                    let (nc, target_edge) = resolve_outer_neighbor(uc, edge, playmat);
                    if let Some(neighbor) = board.get(&nc)
                        && get_world_tile_type(neighbor, cards, target_edge).has_outer_portal()
                    {
                        deg_out[u] = deg_out[u].saturating_add(1);
                        if let Some(v) = coords.iter().position(|&x| x == nc)
                            && comp_out[v] == 0
                        {
                            comp_out[v] = cid;
                            queue[qt] = v;
                            qt += 1;
                        }
                    }
                }
            }
        }
    };

    let mut b_comp = [0u8; 128];
    let mut b_deg = [0u8; 128];
    assign_comps(before, &b_coords[..b_len], &mut b_comp, &mut b_deg);

    let mut a_comp = [0u8; 128];
    let mut a_deg = [0u8; 128];
    assign_comps(after, &a_coords[..a_len], &mut a_comp, &mut a_deg);

    let mut b_to_a_comp = [0u8; 129];
    for bi in 0..b_len {
        let c = b_coords[bi];
        let Some(ai) = a_coords[..a_len].iter().position(|&x| x == c) else {
            continue;
        };
        if b_deg[bi] > 0 && a_deg[ai] == 0 {
            return false;
        }
        let bc = usize::from(b_comp[bi]);
        let ac = a_comp[ai];
        if b_to_a_comp[bc] == 0 {
            b_to_a_comp[bc] = ac;
        } else if b_to_a_comp[bc] != ac {
            return false;
        }
    }
    true
}

pub(crate) fn rotation_preserves_connectivity(
    state: &SoloState,
    coord: HexCoord,
    rotation: EdgeIdx,
    playmat: Option<labyrinth_rules::types::PlaymatSpec>,
) -> bool {
    let mut tmp = state.board.clone();
    if let Some(p) = tmp.get_mut(&coord) {
        p.rotation = rotation % 6;
    } else {
        return false;
    }
    preserves_or_improves_connectivity(&state.board, &tmp, &state.cards, &[coord], playmat)
}

fn brawn_preserves_connectivity(
    state: &SoloState,
    from: HexCoord,
    to: HexCoord,
    rotation: EdgeIdx,
    playmat: Option<labyrinth_rules::types::PlaymatSpec>,
) -> bool {
    if state.board.contains_key(&to) {
        return false;
    }
    let mut tmp = state.board.clone();
    let Some(mut moved) = tmp.remove(&from) else {
        return false;
    };
    moved.coord = to;
    moved.rotation = rotation % 6;
    tmp.insert(to, moved);
    preserves_or_improves_connectivity(&state.board, &tmp, &state.cards, &[to], playmat)
}

fn deviance_preserves_connectivity(
    state: &SoloState,
    coord_a: HexCoord,
    coord_b: HexCoord,
    rotation_a: EdgeIdx,
    rotation_b: EdgeIdx,
    playmat: Option<labyrinth_rules::types::PlaymatSpec>,
) -> bool {
    let mut tmp = state.board.clone();
    let (Some(mut pa), Some(mut pb)) = (tmp.remove(&coord_a), tmp.remove(&coord_b)) else {
        return false;
    };
    pa.coord = coord_b;
    pa.rotation = rotation_a % 6;
    pb.coord = coord_a;
    pb.rotation = rotation_b % 6;
    tmp.insert(coord_b, pa);
    tmp.insert(coord_a, pb);
    preserves_or_improves_connectivity(
        &state.board,
        &tmp,
        &state.cards,
        &[coord_a, coord_b],
        playmat,
    )
}

fn creativity_preserves_connectivity(
    state: &SoloState,
    hand_card_id: CardId,
    target: HexCoord,
    rotation: EdgeIdx,
    playmat: Option<labyrinth_rules::types::PlaymatSpec>,
) -> bool {
    let mut tmp = state.board.clone();
    if !tmp.contains_key(&target) {
        return false;
    }
    tmp.insert(target, PlacedCard::new(hand_card_id, target, rotation % 6));
    preserves_or_improves_connectivity(&state.board, &tmp, &state.cards, &[target], playmat)
}

fn removal_preserves_connectivity(
    state: &SoloState,
    coord: HexCoord,
    playmat: Option<labyrinth_rules::types::PlaymatSpec>,
) -> bool {
    let mut tmp = state.board.clone();
    if tmp.remove(&coord).is_none() {
        return false;
    }
    preserves_or_improves_connectivity(&state.board, &tmp, &state.cards, &[], playmat)
}

fn apply_power_resolution(
    state: &mut SoloState,
    action: SoloAction,
    source_card_id: CardId,
    is_greed_bonus: bool,
    greed_depth: u8,
) -> Result<(), String> {
    match action {
        SoloAction::PowerCuriosity { facing } => {
            let lead = lead_actor(state);
            get_actor_explorer_mut(state, lead).facing = facing;
            on_post_board_change(state);
            if !matches!(state.phase, SoloPhase::GameOver { .. }) {
                advance_after_power(state, is_greed_bonus);
            }
        }
        SoloAction::PowerCharmPawn { target, facing } => {
            let exp = get_actor_explorer_mut(state, target);
            exp.facing = facing;
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCharmHunterDir { hunter_idx, edge } => {
            let e = edge % 6;
            match &mut state.mode {
                ArchetypeState::ShadowHunt(sh) => {
                    let is_gaze = matches!(
                        state.config.archetype,
                        SoloArchetypeConfig::ShadowHunt {
                            predator_mode: ShadowPredatorMode::TheGaze,
                            ..
                        }
                    );
                    if let Some(h) = sh.hunters.get_mut(hunter_idx as usize) {
                        if is_gaze {
                            h.gaze_edge = e;
                            h.gaze_locked_this_turn = true;
                        } else {
                            h.mislead_edge = Some(e);
                        }
                    }
                }
                ArchetypeState::PatronTour(pt) => {
                    pt.patron_edge = e;
                    pt.patron_locked_this_turn = true;
                }
                ArchetypeState::UsurpersWake(uw) => {
                    uw.rival_edge = e;
                    uw.rival_edge_locked_this_turn = true;
                }
                ArchetypeState::NoHonor(nh) if nh.watchman.is_some() => {
                    nh.watchman_edge = e;
                    nh.watchman_locked_this_turn = true;
                }
                ArchetypeState::OtherYou(_)
                | ArchetypeState::DevilsArithmetic(_)
                | ArchetypeState::NoHonor(_)
                | ArchetypeState::Ferryman(_)
                | ArchetypeState::Ouroboros(_) => {}
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCharmSwapTributes { slot_a, slot_b } => {
            if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
                let a = slot_a as usize;
                let b = slot_b as usize;
                da.tribute_counts.swap(a, b);
                da.tribute_piles.swap(a, b);
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCharmMuteContract { slot } => {
            if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
                let s = (slot as usize).min(2);
                da.muted_slot = Some(s as u8);
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCharmLockContractPower { slot, power } => {
            if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
                let s = (slot as usize).min(2);
                da.turn_locked_power[s] = Some(power);
                da.locked_power[s] = Some(power);
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCharmRotateContracts { delta } => {
            if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
                da.role_offset = ((da.role_offset as i8 + delta).rem_euclid(3)) as u8;
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCharmConcealPower { power } => {
            if let ArchetypeState::NoHonor(nh) = &mut state.mode {
                nh.concealed_power = Some(power);
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCharmRivalBounce => {
            if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                uw.rival_dir_right = !uw.rival_dir_right;
                let w = uw.slots.len();
                if w > 1 {
                    if uw.rival_dir_right {
                        if (uw.rival_slot as usize) + 1 >= w {
                            uw.rival_dir_right = false;
                            uw.rival_slot = uw.rival_slot.saturating_sub(1);
                        } else {
                            uw.rival_slot += 1;
                        }
                    } else if uw.rival_slot == 0 {
                        uw.rival_dir_right = true;
                        uw.rival_slot += 1;
                    } else {
                        uw.rival_slot -= 1;
                    }
                }
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCharmFerryMove { target, coord }
        | SoloAction::PowerCommandFerryMove2 { target, coord } => {
            if let ArchetypeState::Ferryman(f) = &mut state.mode {
                match target {
                    MarketTarget::Passenger => f.passenger_coord = coord,
                    MarketTarget::Destination => f.dest_coord = coord,
                }
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCharmRotateGate { gate_idx, delta } => {
            let ArchetypeState::Ouroboros(ob) = &state.mode else {
                return Err("not Ouroboros".into());
            };
            let gc = ob.gate_coords[gate_idx as usize];
            if let Some(p) = state.board.get_mut(&gc) {
                p.rotation = ((p.rotation as i8 + delta).rem_euclid(6)) as EdgeIdx;
            }
            on_post_board_change(state);
            if !matches!(state.phase, SoloPhase::GameOver { .. }) {
                advance_after_power(state, is_greed_bonus);
            }
        }
        SoloAction::PowerCharmPeekTop2 => {
            mark_top_known(state, 2);
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerGusto => {
            state.phase = SoloPhase::Move {
                actor: lead_actor(state),
                steps_remaining: 5,
                kind: MoveKind::Gusto,
                after: AfterSoloMove::FinishPower {
                    is_greed_bonus,
                    greed_depth,
                },
                start_coord: get_actor_explorer(state, lead_actor(state)).pos.coord,
                hit_hazard_this_move: false,
                entered_other_hex_this_move: false,
            };
        }
        SoloAction::PowerCommandPawn { target } => {
            let (steps, ignore_hazards) = match &state.config.archetype {
                SoloArchetypeConfig::TheOtherYou { cadence, .. } => match cadence {
                    crate::config::DualCadence::Both5 => (5u8, true),
                    crate::config::DualCadence::Both4 | crate::config::DualCadence::Alternate => {
                        (3u8, true)
                    }
                },
                SoloArchetypeConfig::ShadowHunt { .. } => {
                    if let (SoloActor::Hunter(hi), ArchetypeState::ShadowHunt(sh)) =
                        (target, &mut state.mode)
                        && let Some(h) = sh.hunters.get_mut(hi as usize)
                    {
                        h.command_moved_this_turn = true;
                        h.mislead_edge = None;
                    }
                    // Commanded Hunter ignores player hazard penalties (Audit Loop 2 H2!).
                    (5u8, true)
                }
                SoloArchetypeConfig::PatronTour { .. } => {
                    if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                        pt.patron_command_moved_this_turn = true;
                    }
                    (5u8, true)
                }
                SoloArchetypeConfig::UsurpersWake { .. } => {
                    if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                        uw.rival_command_moved_this_turn = true;
                    }
                    (5u8, true)
                }
                SoloArchetypeConfig::NoHonorAmongThieves {
                    sub_mode: crate::config::HeistSubMode::WatchmanSpotlight,
                    ..
                } => {
                    if let ArchetypeState::NoHonor(nh) = &mut state.mode {
                        nh.watchman_command_moved_this_turn = true;
                    }
                    (5u8, true)
                }
                SoloArchetypeConfig::DevilsArithmetic { .. }
                | SoloArchetypeConfig::NoHonorAmongThieves { .. }
                | SoloArchetypeConfig::TheFerryman { .. }
                | SoloArchetypeConfig::OuroborosHex { .. } => (5u8, false),
            };
            state.phase = SoloPhase::Move {
                actor: target,
                steps_remaining: steps,
                kind: MoveKind::Command {
                    ignore_hazards,
                    split_pivot_available: false,
                },
                after: AfterSoloMove::FinishPower {
                    is_greed_bonus,
                    greed_depth,
                },
                start_coord: get_actor_explorer(state, target).pos.coord,
                hit_hazard_this_move: false,
                entered_other_hex_this_move: false,
            };
        }
        SoloAction::PowerCommandSplitMove => {
            state.phase = SoloPhase::Move {
                actor: SoloActor::Primary,
                steps_remaining: 5,
                kind: MoveKind::Command {
                    ignore_hazards: false,
                    split_pivot_available: true,
                },
                after: AfterSoloMove::FinishPower {
                    is_greed_bonus,
                    greed_depth,
                },
                start_coord: state.explorer.pos.coord,
                hit_hazard_this_move: false,
                entered_other_hex_this_move: false,
            };
        }
        SoloAction::PowerCommandSwapContracts { slot_a, slot_b } => {
            let is_fine_print = matches!(
                state.config.archetype,
                SoloArchetypeConfig::DevilsArithmetic {
                    contract_law: ArithmeticContractLaw::FinePrint,
                    ..
                }
            );
            if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
                let a = (slot_a as usize).min(2);
                let b = (slot_b as usize).min(2);
                da.contracts.swap(a, b);
                da.locked_power.swap(a, b);
                da.turn_locked_power.swap(a, b);
                for s in [a, b] {
                    if da.tribute_counts[s] != 1 {
                        da.locked_power[s] = None;
                    } else if is_fine_print && da.locked_power[s].is_none() {
                        da.locked_power[s] = Some(state.cards[(da.contracts[s] as usize) - 1].powers[1]);
                    }
                }
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCommandTransferTribute { from_slot, to_slot } => {
            let is_fine_print = matches!(
                state.config.archetype,
                SoloArchetypeConfig::DevilsArithmetic {
                    contract_law: ArithmeticContractLaw::FinePrint,
                    ..
                }
            );
            if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
                let f = (from_slot as usize).min(2);
                let t = (to_slot as usize).min(2);
                if f != t
                    && da.tribute_counts[f] > 0
                    && let Some(card) = da.tribute_piles[f].pop()
                {
                    da.tribute_counts[f] -= 1;
                    da.tribute_piles[t].push(card);
                    da.tribute_counts[t] = da.tribute_counts[t].saturating_add(1);
                    if da.tribute_counts[t] >= 2 {
                        da.locked_power[t] = None;
                    } else if da.tribute_counts[t] == 1 && is_fine_print && da.locked_power[t].is_none() {
                        da.locked_power[t] = Some(state.cards[(da.contracts[t] as usize) - 1].powers[1]);
                    }
                    if da.tribute_counts[f] == 0 {
                        da.locked_power[f] = None;
                    } else if da.tribute_counts[f] == 1 && is_fine_print && da.locked_power[f].is_none() {
                        da.locked_power[f] = Some(state.cards[(da.contracts[f] as usize) - 1].powers[1]);
                    }
                }
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCommandSwapGateTaboo => {
            if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
                let gate = ((da.role_offset + 1) % 3) as usize;
                let taboo = ((da.role_offset + 2) % 3) as usize;
                da.contracts.swap(gate, taboo);
                da.contradiction_scores.swap(gate, taboo);
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCommandSprint => {
            let is_cursed =
                state.config.common.charm_command == CharmCommandTreatment::CursedSelf;
            state.phase = SoloPhase::Move {
                actor: SoloActor::Primary,
                steps_remaining: 3,
                kind: if is_cursed {
                    MoveKind::CursedMarch
                } else {
                    MoveKind::Command {
                        ignore_hazards: true,
                        split_pivot_available: false,
                    }
                },
                after: AfterSoloMove::FinishPower {
                    is_greed_bonus,
                    greed_depth,
                },
                start_coord: state.explorer.pos.coord,
                hit_hazard_this_move: false,
                entered_other_hex_this_move: false,
            };
        }
        SoloAction::PowerCommandRivalPlace { slot, swap_others } => {
            if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                let w = uw.slots.len();
                let target = (slot as usize).min(w - 1);
                uw.rival_slot = target as u8;
                if swap_others && w >= 3 {
                    let others: Vec<usize> = (0..w).filter(|&i| i != target).collect();
                    uw.slots.swap(others[0], others[1]);
                    uw.protected_this_turn.swap(others[0], others[1]);
                    uw.pending_refill.swap(others[0], others[1]);
                }
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerCommandTeleportGate {
            gate_idx,
            portal_edge,
        } => {
            let ArchetypeState::Ouroboros(ob) = &state.mode else {
                return Err("not Ouroboros".into());
            };
            let gc = ob.gate_coords[gate_idx as usize];
            if let Some(placed) = state.board.get(&gc) {
                let t = get_world_tile_type(placed, &state.cards, portal_edge);
                if t.has_outer_portal() {
                    if let Some(tc) = state.primary_triggered_hex.take()
                        && tc != gc
                        && !occupied_or_pinned_coords(state).contains(&tc)
                    {
                        discard_hex_with_stack(state, tc);
                    }
                    state.explorer = ExplorerState {
                        pos: labyrinth_rules::types::TilePos {
                            coord: gc,
                            world_edge: portal_edge,
                            portal: labyrinth_rules::types::Portal::Outer,
                        },
                        facing: Facing::In,
                    };
                    reset_actor_idle(state, SoloActor::Primary);
                }
            }
            on_post_board_change(state);
            if !matches!(state.phase, SoloPhase::GameOver { .. }) {
                advance_after_power(state, is_greed_bonus);
            }
        }
        SoloAction::PowerStealth { dest, facing } => {
            let lead = lead_actor(state);
            if is_valid_tile_pos(&state.board, &state.cards, dest) {
                let prev_coord = get_actor_explorer(state, lead).pos.coord;
                *get_actor_explorer_mut(state, lead) = ExplorerState { pos: dest, facing };
                if prev_coord != dest.coord {
                    reset_actor_idle(state, lead);
                }
                // Collapse exited triggered hex on Stealth teleport for the active lead actor!
                let exited_trig = match lead {
                    SoloActor::Primary => state.primary_triggered_hex.take(),
                    SoloActor::Partner => {
                        if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                            oy.partner_triggered_hex.take()
                        } else {
                            None
                        }
                    }
                    SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => None,
                };
                if let Some(tc) = exited_trig
                    && tc != dest.coord
                    && !occupied_or_pinned_coords(state).contains(&tc)
                {
                    discard_hex_with_stack(state, tc);
                }
                check_other_you_reunion(state);
                if prev_coord != dest.coord && on_hex_entered(state, lead, dest.coord) {
                    match lead {
                        SoloActor::Primary => state.primary_triggered_hex = Some(dest.coord),
                        SoloActor::Partner => {
                            if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                                oy.partner_triggered_hex = Some(dest.coord);
                            }
                        }
                        SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {}
                    }
                }
            }
            on_post_board_change(state);
            if !matches!(state.phase, SoloPhase::GameOver { .. }) {
                advance_after_power(state, is_greed_bonus);
            }
        }
        SoloAction::PowerLogic { coord, rotation } => {
            if let Some(p) = state.board.get_mut(&coord) {
                p.rotation = rotation % 6;
            }
            on_post_board_change(state);
            if !matches!(state.phase, SoloPhase::GameOver { .. }) {
                advance_after_power(state, is_greed_bonus);
            }
        }
        SoloAction::PowerBrawn { from, to, rotation } => {
            if let Some(mut card) = state.board.remove(&from) {
                card.coord = to;
                card.rotation = rotation % 6;
                if let Some(old) = state.board.insert(to, card) {
                    state.discard_pile.push(old.card_id);
                    for &uid in old.under_stack_slice() {
                        state.discard_pile.push(uid);
                    }
                }
            }
            on_post_board_change(state);
            if !matches!(state.phase, SoloPhase::GameOver { .. }) {
                advance_after_power(state, is_greed_bonus);
            }
        }
        SoloAction::PowerDeviance {
            coord_a,
            coord_b,
            rotation_a,
            rotation_b,
        } => {
            if let (Some(mut pa), Some(mut pb)) =
                (state.board.remove(&coord_a), state.board.remove(&coord_b))
            {
                pa.coord = coord_b;
                pa.rotation = rotation_a % 6;
                pb.coord = coord_a;
                pb.rotation = rotation_b % 6;
                state.board.insert(coord_b, pa);
                state.board.insert(coord_a, pb);
            }
            on_post_board_change(state);
            if !matches!(state.phase, SoloPhase::GameOver { .. }) {
                advance_after_power(state, is_greed_bonus);
            }
        }
        SoloAction::PowerCreativity {
            hand_card_id,
            target,
            rotation,
        } => {
            if let Some(pos) = state.hand.iter().position(|&c| c == hand_card_id) {
                state.hand.remove(pos);
                if let Some(old) = state
                    .board
                    .insert(target, PlacedCard::new(hand_card_id, target, rotation % 6))
                {
                    state.hand.push(old.card_id);
                    for &uid in old.under_stack_slice() {
                        state.discard_pile.push(uid);
                    }
                }
            }
            on_post_board_change(state);
            if !matches!(state.phase, SoloPhase::GameOver { .. }) {
                advance_after_power(state, is_greed_bonus);
            }
        }
        SoloAction::PowerKnowHow { coord } => {
            discard_hex_with_stack(state, coord);
            on_post_board_change(state);
            if !matches!(state.phase, SoloPhase::GameOver { .. }) {
                advance_after_power(state, is_greed_bonus);
            }
        }
        SoloAction::PowerSanctuary => {
            state.sanctuary_active_turn = Some(state.turn);
            state.sanctuary_last_turn = Some(state.turn);
            if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                match &state.config.archetype {
                    SoloArchetypeConfig::UsurpersWake {
                        rival_sanctuary: crate::config::RivalSanctuaryMode::Embargo,
                        ..
                    } => uw.rival_embargoed_this_turn = true,
                    SoloArchetypeConfig::UsurpersWake {
                        rival_sanctuary: crate::config::RivalSanctuaryMode::Freeze,
                        ..
                    } => uw.rival_frozen_this_turn = true,
                    SoloArchetypeConfig::TheOtherYou { .. }
                    | SoloArchetypeConfig::ShadowHunt { .. }
                    | SoloArchetypeConfig::DevilsArithmetic { .. }
                    | SoloArchetypeConfig::NoHonorAmongThieves { .. }
                    | SoloArchetypeConfig::TheFerryman { .. }
                    | SoloArchetypeConfig::OuroborosHex { .. }
                    | SoloArchetypeConfig::PatronTour { .. } => {}
                }
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerLuck => {
            match state.config.common.luck_mode {
                SoloLuckMode::Draw2Keep3ReturnBottom => {
                    let mut drawn = 0u8;
                    for _ in 0..2 {
                        if let Some(c) = draw_top(state) {
                            state.hand.push(c);
                            drawn += 1;
                        }
                    }
                    // Skip trim if hand <= 3 (fixes M3!).
                    if drawn > 0 && state.hand.len() > 3 {
                        state.phase = SoloPhase::ChooseLuckDiscard {
                            discard_remaining: (state.hand.len() - 3) as u8,
                            is_greed_bonus,
                            greed_depth,
                            is_ouroboros_reward: false,
                        };
                    } else {
                        advance_after_power(state, is_greed_bonus);
                    }
                }
                SoloLuckMode::TopDeckPower => {
                    if let Some(c) = draw_top(state) {
                        state.discard_pile.push(c);
                        for p in state.card(c).powers {
                            if is_power_live(state, p) {
                                state.telemetry.power_offered[p.index()] += 1;
                            }
                        }
                        state.phase = SoloPhase::ChoosePower {
                            played_card_id: c,
                            is_greed_bonus,
                            greed_depth,
                        };
                    } else {
                        advance_after_power(state, is_greed_bonus);
                    }
                }
                SoloLuckMode::DiscardAndDraw => {
                    let old = std::mem::take(&mut state.hand);
                    state.discard_pile.extend(old);
                    for _ in 0..3 {
                        if let Some(c) = draw_top(state) {
                            state.hand.push(c);
                        }
                    }
                    advance_after_power(state, is_greed_bonus);
                }
            }
        }
        SoloAction::PowerPhilosophy { hand_card_id, slot } => {
            let is_fine_print = matches!(
                state.config.archetype,
                SoloArchetypeConfig::DevilsArithmetic {
                    contract_law: ArithmeticContractLaw::FinePrint,
                    ..
                }
            );
            if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
                if let Some(pos) = state.hand.iter().position(|&c| c == hand_card_id) {
                    let s = (slot as usize).min(2);
                    state.hand.remove(pos);
                    let old = da.contracts[s];
                    da.contracts[s] = hand_card_id;
                    da.turn_locked_power[s] = None;
                    // Audit Loop 3 H3: preserve FinePrint single-power lock on 1-Tribute slots!
                    da.locked_power[s] = if is_fine_print && da.tribute_counts[s] == 1 {
                        Some(state.cards[(hand_card_id as usize) - 1].powers[1])
                    } else {
                        None
                    };
                    state.hand.push(old);
                }
            } else if let ArchetypeState::UsurpersWake(uw) = &mut state.mode {
                let s = slot as usize;
                if uw.slots.get(s).is_some_and(Option::is_some)
                    && let Some(pos) = state.hand.iter().position(|&c| c == hand_card_id)
                {
                    state.hand.remove(pos);
                    if let Some(o) = uw.slots[s].replace(hand_card_id) {
                        state.hand.push(o);
                    }
                }
            } else if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                let s = slot as usize;
                if pt.commissions.get(s).is_some_and(Option::is_some)
                    && let Some(pos) = state.hand.iter().position(|&c| c == hand_card_id)
                {
                    state.hand.remove(pos);
                    if let Some(o) = pt.commissions[s].replace(hand_card_id) {
                        state.hand.push(o);
                    }
                }
            } else if let ArchetypeState::NoHonor(nh) = &mut state.mode
                && !nh.vault_slots.is_empty()
            {
                let s = slot as usize;
                if nh.vault_slots.get(s).is_some_and(Option::is_some)
                    && let Some(pos) = state.hand.iter().position(|&c| c == hand_card_id)
                {
                    state.hand.remove(pos);
                    if let Some(o) = nh.vault_slots[s].replace(hand_card_id) {
                        state.hand.push(o);
                    }
                }
            } else if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                let s = slot as usize;
                if sh.goals.get(s).is_some_and(Option::is_some)
                    && let Some(pos) = state.hand.iter().position(|&c| c == hand_card_id)
                {
                    state.hand.remove(pos);
                    if let Some(old) = sh.goals[s].replace(hand_card_id) {
                        state.discard_pile.push(old);
                    }
                    sh.goal_hits[s] = 0;
                    if let Some(c) = draw_top(state) {
                        state.hand.push(c);
                    }
                }
            } else if let Some(goal_actor) = active_goal_actor(state)
                && let Some(pos) = state.hand.iter().position(|&c| c == hand_card_id)
            {
                state.hand.remove(pos);
                replace_active_goal(state, goal_actor, hand_card_id);
                if let Some(c) = draw_top(state) {
                    state.hand.push(c);
                }
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerPhilosophyPermute { slot_a, slot_b } => {
            let is_fine_print = matches!(
                state.config.archetype,
                SoloArchetypeConfig::DevilsArithmetic {
                    contract_law: ArithmeticContractLaw::FinePrint,
                    ..
                }
            );
            if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
                let a = (slot_a as usize).min(2);
                let b = (slot_b as usize).min(2);
                da.contracts.swap(a, b);
                da.locked_power.swap(a, b);
                da.turn_locked_power.swap(a, b);
                for s in [a, b] {
                    if da.tribute_counts[s] != 1 {
                        da.locked_power[s] = None;
                    } else if is_fine_print && da.locked_power[s].is_none() {
                        da.locked_power[s] =
                            Some(state.cards[(da.contracts[s] as usize) - 1].powers[1]);
                    }
                }
            }
            advance_after_power(state, is_greed_bonus);
        }
        SoloAction::PowerFaith { power } => {
            record_power_activation(state, power, Some(Power::Faith));
            state.phase = SoloPhase::ResolvePower {
                power,
                source_card_id,
                is_greed_bonus,
                greed_depth,
            };
        }
        SoloAction::PowerWit { power } => {
            record_power_activation(state, power, Some(Power::Wit));
            state.phase = SoloPhase::ResolvePower {
                power,
                source_card_id,
                is_greed_bonus,
                greed_depth,
            };
        }
        SoloAction::PowerLust {
            hand_card_id,
            power,
        } => {
            record_power_activation(state, power, Some(Power::Lust));
            state.phase = SoloPhase::ResolvePower {
                power,
                source_card_id: hand_card_id,
                is_greed_bonus,
                greed_depth,
            };
        }
        SoloAction::PowerGreed => {
            // Engine Law #3: greed_chain_limit = Some(1) and DO NOT reset turn_chain_powers_mask!
            if let Some(c) = draw_top(state) {
                state.hand.push(c);
            }
            if state.hand.is_empty() {
                advance_after_power(state, is_greed_bonus);
            } else {
                state.phase = SoloPhase::PlayCard {
                    is_greed_bonus: true,
                    greed_depth: greed_depth.saturating_add(1),
                };
            }
        }
        SoloAction::AssignTributes { .. }
        | SoloAction::ChooseLead { .. }
        | SoloAction::ChooseTurnOrder { .. }
        | SoloAction::PlayCard { .. }
        | SoloAction::PassSealedPlacement
        | SoloAction::ChoosePower { .. }
        | SoloAction::DeclinePower
        | SoloAction::PowerFizzle
        | SoloAction::StepMove { .. }
        | SoloAction::SplitPivot { .. }
        | SoloAction::ChooseSwapGoal { .. }
        | SoloAction::DiscardLuckCard { .. }
        | SoloAction::ChooseCasingTheft { .. }
        | SoloAction::ChoosePeekOrder { .. }
        | SoloAction::OuroborosFreeRotate { .. }
        | SoloAction::OuroborosSkipRotate => {
            return Err(format!("unexpected action in ResolvePower: {action:?}"));
        }
    }
    Ok(())
}

fn resolve_step_move(state: &mut SoloState, branch: Option<labyrinth_rules::types::Portal>) -> Result<(), String> {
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
        return Err("not in Move".into());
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
                    ..
                }
            );
            // Allow Void Escape in NoHonor even during Command sprint!
            let is_no_honor_void = is_void
                && matches!(
                    state.config.archetype,
                    SoloArchetypeConfig::NoHonorAmongThieves {
                        extraction_zone: crate::config::ExtractionZone::VoidLeap,
                        ..
                    } | SoloArchetypeConfig::NoHonorAmongThieves {
                        sub_mode: crate::config::HeistSubMode::WatchmanSpotlight,
                        ..
                    }
                );
            if !ignore || is_no_honor_void {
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
            finish_move(state, actor, kind, after, start_coord, hit_hazard, entered_other);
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
        // WakeCollapse triggers the moment ANY pawn leaves its previously triggered hex (fixes C5!).
        match actor {
            SoloActor::Primary => {
                if let Some(tc) = state.primary_triggered_hex.take()
                    && tc != ec
                    && !occupied_or_pinned_coords(state).contains(&tc)
                {
                    discard_hex_with_stack(state, tc);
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
                    && !occupied_or_pinned_coords(state).contains(&tc)
                {
                    discard_hex_with_stack(state, tc);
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

        let hunter_struck_explorer =
            matches!(actor, SoloActor::Hunter(_)) && ec == state.explorer.pos.coord;
        let mark_wake = on_hex_entered(state, actor, ec);
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            return;
        }
        if hunter_struck_explorer {
            finish_move(state, actor, kind, after, start_coord, hit_hazard, entered_other);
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

    on_post_board_change(state);
    if matches!(state.phase, SoloPhase::GameOver { .. }) {
        return;
    }

    if steps_remaining <= 1 {
        finish_move(state, actor, kind, after, start_coord, hit_hazard, entered_other);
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
            let count_as_idle =
                !entered_other && (!hit_hazard || matches!(state.mode, ArchetypeState::PatronTour(_)));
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
        if let Some(&away_edge) = ALL_EDGES
            .iter()
            .max_by_key(|&&e| hex_distance(labyrinth_rules::hex::neighbor_coord(hc, e), ec))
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

fn resume_after_move(state: &mut SoloState, after: AfterSoloMove) {
    match after {
        AfterSoloMove::PlayCard => {
            state.phase = SoloPhase::PlayCard {
                is_greed_bonus: false,
                greed_depth: 0,
            };
        }
        AfterSoloMove::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
        } => {
            state.phase = SoloPhase::ChoosePower {
                played_card_id,
                is_greed_bonus,
                greed_depth,
            };
        }
        AfterSoloMove::FinishPower {
            is_greed_bonus,
            greed_depth: _,
        } => {
            advance_after_power(state, is_greed_bonus);
        }
        AfterSoloMove::SecondExplorerMove {
            actor,
            steps,
            then_play_card,
        } => {
            let start = get_actor_explorer(state, actor).pos.coord;
            state.phase = SoloPhase::Move {
                actor,
                steps_remaining: steps,
                kind: MoveKind::Normal,
                after: if then_play_card {
                    AfterSoloMove::PlayCard
                } else {
                    AfterSoloMove::EndTurn
                },
                start_coord: start,
                hit_hazard_this_move: false,
                entered_other_hex_this_move: false,
            };
        }
        AfterSoloMove::EndTurn => {
            // Wave-2 `DevilsArithmetic` `seal_dividend` (Audit Loop 3 H1): drain queued dividends
            // one at a time, setting `ChoosePower { greed_depth: 1 }` BEFORE checking `is_power_live`
            // so `Greed` respects `greed_chain_limit` cleanly and never inflates `power_offered`!
            loop {
                let next_div = if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
                    if da.pending_dividend_cards.is_empty() {
                        None
                    } else {
                        Some(da.pending_dividend_cards.remove(0))
                    }
                } else {
                    None
                };
                let Some(div_card) = next_div else {
                    break;
                };
                state.phase = SoloPhase::ChoosePower {
                    played_card_id: div_card,
                    is_greed_bonus: true,
                    greed_depth: 1,
                };
                let mut any_live = false;
                for p in state.card(div_card).powers {
                    if is_power_live(state, p) {
                        state.telemetry.power_offered[p.index()] += 1;
                        any_live = true;
                    }
                }
                if any_live {
                    return;
                }
            }
            if let ArchetypeState::Ouroboros(ob) = &state.mode
                && ob.reward_available
                && !ob.reward_used_this_turn
            {
                match &state.config.archetype {
                    SoloArchetypeConfig::OuroborosHex {
                        goal_match_reward:
                            crate::config::OuroborosReward::FreeRotate60
                            | crate::config::OuroborosReward::FreeRotateAny,
                        ..
                    } => {
                        state.phase = SoloPhase::ChooseOuroborosRewardRotate;
                        return;
                    }
                    SoloArchetypeConfig::OuroborosHex {
                        goal_match_reward: crate::config::OuroborosReward::Draw1Discard1,
                        ..
                    } => {
                        if let Some(c) = draw_top(state) {
                            state.hand.push(c);
                            state.phase = SoloPhase::ChooseLuckDiscard {
                                discard_remaining: 1,
                                is_greed_bonus: false,
                                greed_depth: 0,
                                is_ouroboros_reward: true,
                            };
                            return;
                        }
                    }
                    SoloArchetypeConfig::OuroborosHex {
                        goal_match_reward: crate::config::OuroborosReward::None,
                        ..
                    }
                    | SoloArchetypeConfig::TheOtherYou { .. }
                    | SoloArchetypeConfig::ShadowHunt { .. }
                    | SoloArchetypeConfig::DevilsArithmetic { .. }
                    | SoloArchetypeConfig::NoHonorAmongThieves { .. }
                    | SoloArchetypeConfig::UsurpersWake { .. }
                    | SoloArchetypeConfig::TheFerryman { .. }
                    | SoloArchetypeConfig::PatronTour { .. } => {}
                }
            }
            end_turn(state);
        }
    }
}

fn advance_after_power(state: &mut SoloState, _is_greed_bonus: bool) {
    if state.turn_moved {
        resume_after_move(state, AfterSoloMove::EndTurn);
    } else {
        state.phase = begin_primary_move_phase(state, AfterSoloMove::EndTurn);
    }
}

fn begin_primary_move_phase(state: &SoloState, after: AfterSoloMove) -> SoloPhase {
    let lead = lead_actor(state);
    let (steps, next_after) = if let SoloArchetypeConfig::TheOtherYou {
        cadence,
        follow_steps,
        ..
    } = &state.config.archetype
    {
        match cadence {
            crate::config::DualCadence::Both5 => (
                5u8,
                match after {
                    AfterSoloMove::EndTurn => AfterSoloMove::SecondExplorerMove {
                        actor: crate::modes::non_lead_actor(state),
                        steps: (*follow_steps).min(5),
                        then_play_card: false,
                    },
                    AfterSoloMove::PlayCard => AfterSoloMove::SecondExplorerMove {
                        actor: crate::modes::non_lead_actor(state),
                        steps: (*follow_steps).min(5),
                        then_play_card: true,
                    },
                    other @ (AfterSoloMove::ChoosePower { .. }
                    | AfterSoloMove::FinishPower { .. }
                    | AfterSoloMove::SecondExplorerMove { .. }) => other,
                },
            ),
            crate::config::DualCadence::Both4 => (
                4u8,
                match after {
                    AfterSoloMove::EndTurn => AfterSoloMove::SecondExplorerMove {
                        actor: crate::modes::non_lead_actor(state),
                        steps: (*follow_steps).min(4),
                        then_play_card: false,
                    },
                    AfterSoloMove::PlayCard => AfterSoloMove::SecondExplorerMove {
                        actor: crate::modes::non_lead_actor(state),
                        steps: (*follow_steps).min(4),
                        then_play_card: true,
                    },
                    other @ (AfterSoloMove::ChoosePower { .. }
                    | AfterSoloMove::FinishPower { .. }
                    | AfterSoloMove::SecondExplorerMove { .. }) => other,
                },
            ),
            crate::config::DualCadence::Alternate => (5u8, after),
        }
    } else {
        (5u8, after)
    };
    SoloPhase::Move {
        actor: lead,
        steps_remaining: steps,
        kind: MoveKind::Normal,
        after: next_after,
        start_coord: get_actor_explorer(state, lead).pos.coord,
        hit_hazard_this_move: false,
        entered_other_hex_this_move: false,
    }
}

fn end_turn(state: &mut SoloState) {
    if matches!(state.phase, SoloPhase::GameOver { .. }) {
        return;
    }
    if state.telemetry.made_progress_this_turn {
        state.telemetry.no_progress_streak = 0;
    } else {
        state.telemetry.no_progress_streak += 1;
        state.telemetry.max_no_progress_streak = state
            .telemetry
            .max_no_progress_streak
            .max(state.telemetry.no_progress_streak);
    }

    // Track end-of-turn Erosion (`RemoveGoalMatching` / `RemoveAnyUninhabited`).
    apply_end_of_turn_erosion(state);
    if matches!(state.phase, SoloPhase::GameOver { .. }) {
        return;
    }

    // Run archetype end-of-turn hooks (Hunter, Tether/Sync, Theft/Collapse, Rival steal/refill).
    if apply_end_of_turn_archetype(state) {
        return;
    }

    finish_turn_rollover(state);
}

fn finish_turn_rollover(state: &mut SoloState) {
    if matches!(state.phase, SoloPhase::GameOver { .. }) {
        return;
    }

    // Check SeparateClock tick.
    if check_clock_expiration(state) {
        return;
    }

    // Refill hand back to 3 cards.
    while state.hand.len() < 3 {
        let Some(c) = draw_top(state) else {
            // DeckAsClock empties -> immediate loss (except legacy off-board UsurpersWake without win_race_target)!
            if let (
                SoloArchetypeConfig::UsurpersWake {
                    net_target,
                    win_race_target: None,
                    ..
                },
                ArchetypeState::UsurpersWake(uw),
            ) = (&state.config.archetype, &state.mode)
            {
                let net = uw.player_claimed.len() as i16 - uw.hazard_debt;
                let won = net > uw.rival_claimed.len() as i16 && net >= *net_target;
                state.phase = SoloPhase::GameOver {
                    outcome: if won {
                        SoloOutcome::Victory
                    } else {
                        SoloOutcome::Defeat(SoloDefeatReason::RivalBeatTarget)
                    },
                };
            } else {
                state.phase = SoloPhase::GameOver {
                    outcome: SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted),
                };
            }
            return;
        };
        state.hand.push(c);
    }

    // Advance turn counters (keep telemetry.turns == state.turn!).
    if state.turn >= 60 {
        state.phase = SoloPhase::GameOver {
            outcome: SoloOutcome::Defeat(SoloDefeatReason::StepBudgetExceeded),
        };
        return;
    }
    state.turn += 1;
    state.telemetry.turns = state.turn;
    state.turn_played_card = false;
    state.turn_moved = false;
    state.turn_chain_powers_mask = 0;
    state.turn_loud = false;
    state.turn_score_gained = 0;
    state.turn_scored_coords.clear();
    state.last_placed_coord = None;
    state.sanctuary_active_turn = None;
    state.telemetry.made_progress_this_turn = false;

    // Ensure explorer (and Twin B in The Other You) are valid in case an edge case removed a card beneath them.
    let playmat = state.config.common.board.playmat_spec();
    if !is_valid_tile_pos(&state.board, &state.cards, state.explorer.pos)
        && let Some(e) =
            best_connected_explorer_on(&state.board, &state.cards, state.explorer.pos.coord, playmat)
    {
        state.explorer = e;
    }
    if let ArchetypeState::OtherYou(oy) = &state.mode
        && !is_valid_tile_pos(&state.board, &state.cards, oy.partner.pos)
        && let Some(e) =
            best_connected_explorer_on(&state.board, &state.cards, oy.partner.pos.coord, playmat)
        && let ArchetypeState::OtherYou(oy_mut) = &mut state.mode
    {
        oy_mut.partner = e;
    }
    if let ArchetypeState::PatronTour(pt) = &state.mode
        && !is_valid_tile_pos(&state.board, &state.cards, pt.patron.pos)
        && let Some(e) =
            best_connected_explorer_on(&state.board, &state.cards, pt.patron.pos.coord, playmat)
        && let ArchetypeState::PatronTour(pt_mut) = &mut state.mode
    {
        pt_mut.patron = e;
    }
    if let ArchetypeState::UsurpersWake(uw) = &state.mode
        && let Some(rp) = uw.rival_pawn
        && !is_valid_tile_pos(&state.board, &state.cards, rp.pos)
        && let Some(e) =
            best_connected_explorer_on(&state.board, &state.cards, rp.pos.coord, playmat)
        && let ArchetypeState::UsurpersWake(uw_mut) = &mut state.mode
    {
        uw_mut.rival_pawn = Some(e);
    }
    if let ArchetypeState::NoHonor(nh) = &state.mode
        && let Some(w) = nh.watchman
        && !is_valid_tile_pos(&state.board, &state.cards, w.pos)
        && let Some(e) =
            best_connected_explorer_on(&state.board, &state.cards, w.pos.coord, playmat)
        && let ArchetypeState::NoHonor(nh_mut) = &mut state.mode
    {
        nh_mut.watchman = Some(e);
    }

    if matches!(
        state.config.archetype,
        SoloArchetypeConfig::TheOtherYou {
            choose_lead: true,
            ..
        }
    ) {
        state.phase = SoloPhase::ChooseLead;
        return;
    }

    state.phase = match state.config.common.turn_order {
        TurnOrderMode::PlayThenMove => SoloPhase::PlayCard {
            is_greed_bonus: false,
            greed_depth: 0,
        },
        TurnOrderMode::MoveThenPlay => begin_primary_move_phase(state, AfterSoloMove::PlayCard),
        TurnOrderMode::ChoicePerTurn => SoloPhase::ChooseTurnOrder,
    };
}

pub fn get_actor_explorer(state: &SoloState, actor: SoloActor) -> ExplorerState {
    match actor {
        SoloActor::Primary => state.explorer,
        SoloActor::Partner => {
            if let ArchetypeState::OtherYou(oy) = &state.mode {
                oy.partner
            } else {
                state.explorer
            }
        }
        SoloActor::Hunter(i) => {
            if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                sh.hunters.get(i as usize).map_or(state.explorer, |h| h.pos)
            } else {
                state.explorer
            }
        }
        SoloActor::Rival => {
            if let ArchetypeState::UsurpersWake(uw) = &state.mode {
                uw.rival_pawn.unwrap_or(state.explorer)
            } else if let ArchetypeState::NoHonor(nh) = &state.mode {
                nh.watchman.unwrap_or(state.explorer)
            } else {
                state.explorer
            }
        }
        SoloActor::Patron => {
            if let ArchetypeState::PatronTour(pt) = &state.mode {
                pt.patron
            } else {
                state.explorer
            }
        }
    }
}

fn get_actor_explorer_mut(state: &mut SoloState, actor: SoloActor) -> &mut ExplorerState {
    match actor {
        SoloActor::Primary => &mut state.explorer,
        SoloActor::Partner => {
            if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                &mut oy.partner
            } else {
                &mut state.explorer
            }
        }
        SoloActor::Hunter(i) => {
            if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                sh.hunters
                    .get_mut(i as usize)
                    .map_or(&mut state.explorer, |h| &mut h.pos)
            } else {
                &mut state.explorer
            }
        }
        SoloActor::Rival => match &mut state.mode {
            ArchetypeState::UsurpersWake(uw) => {
                uw.rival_pawn.as_mut().unwrap_or(&mut state.explorer)
            }
            ArchetypeState::NoHonor(nh) => nh.watchman.as_mut().unwrap_or(&mut state.explorer),
            ArchetypeState::OtherYou(_)
            | ArchetypeState::ShadowHunt(_)
            | ArchetypeState::DevilsArithmetic(_)
            | ArchetypeState::Ferryman(_)
            | ArchetypeState::Ouroboros(_)
            | ArchetypeState::PatronTour(_) => &mut state.explorer,
        },
        SoloActor::Patron => {
            if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                &mut pt.patron
            } else {
                &mut state.explorer
            }
        }
    }
}

fn unique_perms_3(v: [u8; 3]) -> Vec<[u8; 3]> {
    let raw = [
        [v[0], v[1], v[2]],
        [v[0], v[2], v[1]],
        [v[1], v[0], v[2]],
        [v[1], v[2], v[0]],
        [v[2], v[0], v[1]],
        [v[2], v[1], v[0]],
    ];
    let mut out = Vec::with_capacity(6);
    for p in raw {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}
