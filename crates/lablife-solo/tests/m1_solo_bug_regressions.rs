#![allow(clippy::expect_used, clippy::panic)]

use lablife_core::DeckGenerationConfig;
use lablife_rules::graph::{
    StepOutcome, get_world_tile_type, resolve_outer_neighbor, step_explorer,
};
use lablife_rules::hex::{
    ALL_EDGES, get_playmat_rim_exit_with_spec, hex_distance, neighbor_coord, opposite_edge,
};
use lablife_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, Facing, HexCoord, PlacedCard, Portal, Power,
    TilePos, TileType, default_canonical_deck,
};
use lablife_solo::board::{
    best_connected_explorer_on, choose_hunter_branch, connected_occupied_component,
    is_on_sightline, prioritized_placement_coords, sightline_ray, step_sightline_hex,
};
use lablife_solo::config::{
    BoardGeometry, CharmCommandTreatment, DefenseSlot, ErosionRule, HunterMotion, OtherYouSynergy,
    PatronMotion, RivalBoardMode, ShadowPredatorMode, SoloArchetypeConfig, SoloConfig,
    SoloTurnOrderMode, StalkerBountyMode, StrikeSeverity, TwinCollisionRule,
};
use lablife_solo::engine::{
    apply_action, create_solo_game, get_all_legal_actions, get_legal_actions, is_power_live,
};
use lablife_solo::invariants::assert_solo_invariants;
use lablife_solo::modes::{apply_end_of_turn_archetype, on_hex_entered};
use lablife_solo::types::{
    AfterSoloMove, ArchetypeState, MoveKind, SoloAction, SoloActor, SoloPhase,
};
use std::sync::Arc;

fn test_deck() -> Arc<[CardDef]> {
    default_canonical_deck("m1-solo-bug-regressions", DeckGenerationConfig::default())
        .expect("canonical deck")
        .0
}

fn find_card_with_tile_at(cards: &[CardDef], target: TileType) -> (CardId, EdgeIdx) {
    for card in cards {
        for edge in ALL_EDGES {
            if card.tiles[edge as usize] == target {
                return (card.id, edge);
            }
        }
    }
    panic!("no card with tile {target:?}");
}

#[test]
fn bug1_hunter_path_follow_chooses_ccw_branch_at_internal_fork() {
    let cards = test_deck();
    let (fork_card_id, local_edge) = find_card_with_tile_at(&cards, TileType::Fork);
    // Rotate so the Fork tile sits on world_edge = 0 (nn).
    // ccw_edge(0) = 5 -> (-1, 0); cw_edge(0) = 1 -> (1, -1).
    let rot = (6 - local_edge) % 6;
    let mut board = BoardMap::new();
    board.insert(
        HexCoord::ORIGIN,
        PlacedCard::new(fork_card_id, HexCoord::ORIGIN, rot),
    );

    let hunter = ExplorerState {
        pos: TilePos {
            coord: HexCoord::ORIGIN,
            world_edge: 0,
            portal: Portal::Outer,
        },
        facing: Facing::In,
    };
    let StepOutcome::Choice { options } = step_explorer(&board, &cards, hunter, None) else {
        panic!("expected internal Fork Choice on Facing::In");
    };
    assert_eq!(options[0].next.pos.coord, options[1].next.pos.coord);
    assert_eq!(
        options[0].next.pos.world_edge,
        options[1].next.pos.world_edge
    );

    // Explorer sits strictly closer to CCW neighbor (-1, 0) than CW neighbor (1, -1).
    let exp_ccw = HexCoord::new(-2, 0);
    assert_eq!(
        choose_hunter_branch(&board, None, HexCoord::ORIGIN, exp_ccw, options),
        Portal::Ccw,
        "Hunter must pick Portal::Ccw when CCW edge moves strictly closer to Explorer"
    );

    // Mirror: Explorer sits strictly closer to CW neighbor (1, -1).
    let exp_cw = HexCoord::new(2, -2);
    assert_eq!(
        choose_hunter_branch(&board, None, HexCoord::ORIGIN, exp_cw, options),
        Portal::Cw,
        "Hunter must pick Portal::Cw when CW edge moves strictly closer to Explorer"
    );

    // Tie: equidistant Explorer breaks tie to Portal::Cw.
    let exp_tie = HexCoord::new(0, -1);
    assert_eq!(
        choose_hunter_branch(&board, None, HexCoord::ORIGIN, exp_tie, options),
        Portal::Cw,
    );
}

#[test]
fn bug2_shadow_hunt_move_then_play_multi_dare_command_clawback_is_lossless() {
    let cards = test_deck();
    let mut cfg = SoloConfig::shadow_hunt_baseline();
    cfg.common.turn_order = SoloTurnOrderMode::MoveThenPlay;
    cfg.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    if let SoloArchetypeConfig::ShadowHunt {
        hunter_count,
        hunter_motion,
        predator_mode,
        strike_severity,
        target_points,
        goal_entries_to_bank,
        open_goal_count,
        dare_bonus,
        gaze_dare,
        stalker_signature,
        stalker_bounty,
        ..
    } = &mut cfg.archetype
    {
        *hunter_count = 1;
        *hunter_motion = HunterMotion::LoudTriggeredOneHex;
        *predator_mode = ShadowPredatorMode::Classic;
        *strike_severity = StrikeSeverity::OneTorchOnly;
        *target_points = 12;
        *goal_entries_to_bank = 2;
        *open_goal_count = 2;
        *dare_bonus = true;
        *gaze_dare = false;
        *stalker_signature = true;
        *stalker_bounty = StalkerBountyMode::DareOnly;
    }

    let mut base = create_solo_game("bug2-multi-dare", cfg, cards.clone()).expect("game");
    assert_eq!(assert_solo_invariants(&base), Vec::<String>::new());

    // Ensure Goal 0 shares a power with `stalker_persona` (bounty-eligible) and find two distinct
    // occupied board hexes adjacent (`dist == 1`) to Hunter 0 matching Goal 0 and Goal 1!
    let (h_coord, sp, g0, g1) = if let ArchetypeState::ShadowHunt(sh) = &base.mode {
        (
            sh.hunters[0].pos.pos.coord,
            sh.stalker_persona.expect("stalker persona"),
            sh.goals[0].expect("g0"),
            sh.goals[1].expect("g1"),
        )
    } else {
        panic!("expected ShadowHunt");
    };

    // Make Goal 0 bounty-eligible by swapping it with a card from `unseen_reserve` sharing a power with `sp`.
    let sp_mask = base.card(sp).power_mask();
    let mut res = base.unseen_reserve.to_vec();
    let mut g0_id = g0;
    if (base.card(g0_id).power_mask() & sp_mask) == 0 {
        let pos = res
            .iter()
            .position(|&c| (base.card(c).power_mask() & sp_mask) != 0)
            .expect("bounty card in reserve");
        std::mem::swap(&mut res[pos], &mut g0_id);
        if let ArchetypeState::ShadowHunt(sh) = &mut base.mode {
            sh.goals[0] = Some(g0_id);
        }
    }
    let g0_mask = base.card(g0_id).power_mask();
    let g1_mask = base.card(g1).power_mask();

    // Pick two distinct occupied board hexes at distance 1 from Hunter 0 and NOT equal to Hunter 0.
    let adj_hexes: Vec<HexCoord> = base
        .board
        .keys()
        .copied()
        .filter(|&c| c != h_coord && hex_distance(c, h_coord) == 1)
        .collect();
    assert!(
        adj_hexes.len() >= 2,
        "expected >= 2 occupied hexes adjacent to Hunter"
    );
    let dare_hex_1 = adj_hexes[0];
    let dare_hex_2 = adj_hexes[1];

    // Swap board cards at `dare_hex_1` and `dare_hex_2` with cards from `unseen_reserve` matching g0 & g1
    // (preserving exact 120-card partition!).
    let swap_board_card =
        |board: &mut BoardMap, res: &mut Vec<CardId>, coord: HexCoord, mask: u16| {
            let cur_id = board.get(&coord).expect("occupied").card_id;
            if (cards[(cur_id as usize) - 1].power_mask() & mask) != 0 {
                return;
            }
            let pos = res
                .iter()
                .position(|&c| (cards[(c as usize) - 1].power_mask() & mask) != 0)
                .expect("matching card in reserve");
            let repl = res[pos];
            res[pos] = cur_id;
            if let Some(p) = board.get_mut(&coord) {
                p.card_id = repl;
            }
        };
    swap_board_card(&mut base.board, &mut res, dare_hex_1, g0_mask);
    swap_board_card(&mut base.board, &mut res, dare_hex_2, g1_mask);
    base.unseen_reserve = Arc::from(res);
    // Keep Explorer valid after card swaps.
    base.explorer =
        best_connected_explorer_on(&base.board, &base.cards, base.explorer.pos.coord, None)
            .expect("explorer");
    assert_eq!(assert_solo_invariants(&base), Vec::<String>::new());

    // Simulate entering BOTH Dare hexes during Move phase (`turn_played_card == false`).
    assert!(!base.turn_played_card);
    lablife_solo::modes::on_hex_entered(&mut base, SoloActor::Primary, dare_hex_1);
    lablife_solo::modes::on_hex_entered(&mut base, SoloActor::Primary, dare_hex_2);

    if let ArchetypeState::ShadowHunt(sh) = &base.mode {
        assert_eq!(
            sh.pending_dares.len(),
            2,
            "both MoveThenPlay dares must be queued"
        );
        assert!(sh.dared_this_turn);
        assert!(sh.dared_bounty_this_turn);
        assert_eq!(
            sh.points, 2,
            "only base non-dare hits committed before PlayCard"
        );
        assert!(
            sh.banked_goals.is_empty(),
            "Dare-triggered bank must wait for !Command"
        );
    }

    // Advance into ChoosePower (as after Move -> PlayCard).
    base.turn_moved = true;
    base.turn_played_card = true;
    base.phase = SoloPhase::ChoosePower {
        played_card_id: base.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };

    // Branch A: Invoke Power::Command -> MUST cancel ALL dares, bounties, and dare-triggered banks!
    let mut with_cmd = apply_action(
        &base,
        SoloAction::ChoosePower {
            power: Power::Command,
        },
    )
    .expect("choose Command");
    assert_eq!(assert_solo_invariants(&with_cmd), Vec::<String>::new());
    if let ArchetypeState::ShadowHunt(sh) = &with_cmd.mode {
        assert_eq!(sh.pending_dares.len(), 0);
        assert!(!sh.dared_this_turn);
        assert!(!sh.dared_bounty_this_turn);
        assert_eq!(
            sh.points, 2,
            "Command must leave strictly the 2 base hits (0 dare pts, 0 bounty)"
        );
        assert!(
            sh.banked_goals.is_empty(),
            "Command must prevent dare-triggered Goal bank"
        );
        assert_eq!(sh.dares_scored, 0);
        assert_eq!(sh.bounties_scored, 0);
    }
    let _ = apply_end_of_turn_archetype(&mut with_cmd);
    assert_eq!(assert_solo_invariants(&with_cmd), Vec::<String>::new());
    if let ArchetypeState::ShadowHunt(sh) = &with_cmd.mode {
        assert_eq!(sh.dares_scored, 0);
        assert_eq!(sh.bounties_scored, 0);
        assert_eq!(sh.banked_goals.len(), 0);
    }

    // Branch B: DeclinePower (no Command) -> end-of-turn resolves deferred Dare + Goal bank + DareOnly bounty!
    let mut no_cmd = base.clone();
    let _ = apply_end_of_turn_archetype(&mut no_cmd);
    assert_eq!(assert_solo_invariants(&no_cmd), Vec::<String>::new());
    if let ArchetypeState::ShadowHunt(sh) = &no_cmd.mode {
        assert_eq!(sh.pending_dares.len(), 0);
        assert_eq!(
            sh.banked_goals.len(),
            1,
            "without Command, Dare #1 must bank Goal 0"
        );
        assert!(sh.dares_scored >= 1);
        assert_eq!(
            sh.bounties_scored, 1,
            "without Command, DareOnly bounty must pay"
        );
        assert_eq!(
            sh.points, 4,
            "2 base hits + 1 Dare hit (Goal 0 banks, capping Goal 1 under 1-bank/turn) + 1 DareOnly bounty = 4"
        );
    }

    // Branch C: After PlayCard (non-Command), scoring Goal 0 again on a Dare hex banks Goal 0 and
    // pays DareOnly bounty immediately; end-of-turn flush MUST NOT double-pay DareOnly bounty!
    let mut post_play_dare = base.clone();
    post_play_dare.turn_played_card = true;
    post_play_dare.turn_scored_coords.clear();
    let _ = on_hex_entered(&mut post_play_dare, SoloActor::Primary, adj_hexes[0]);
    let _ = apply_end_of_turn_archetype(&mut post_play_dare);
    assert_eq!(
        assert_solo_invariants(&post_play_dare),
        Vec::<String>::new()
    );
    if let ArchetypeState::ShadowHunt(sh) = &post_play_dare.mode {
        assert_eq!(
            sh.bounties_scored, 1,
            "DareOnly bounty for Goal 0 must be paid at most once across entry + deferred flush"
        );
    }
}

#[test]
fn bug3_wake_collapse_retains_shared_hex_until_final_pawn_leaves() {
    let cards = test_deck();
    let mut cfg = SoloConfig::other_you_baseline();
    cfg.common.erosion = ErosionRule::WakeCollapse;
    if let SoloArchetypeConfig::TheOtherYou { collision_rule, .. } = &mut cfg.archetype {
        *collision_rule = TwinCollisionRule::SwapGoals;
    }
    let mut st = create_solo_game("bug3-wake-shared", cfg, cards).expect("game");
    assert_eq!(assert_solo_invariants(&st), Vec::<String>::new());

    // Find a board hex `shared` with an outer portal connecting to an adjacent occupied hex `exit_a`.
    let shared = HexCoord::ORIGIN;
    let mut exit_step = None;
    for edge in ALL_EDGES {
        let placed = st.board.get(&shared).expect("origin");
        if !get_world_tile_type(placed, &st.cards, edge).has_outer_portal() {
            continue;
        }
        let exp = ExplorerState {
            pos: TilePos {
                coord: shared,
                world_edge: edge,
                portal: Portal::Outer,
            },
            facing: Facing::Out,
        };
        if let StepOutcome::Move {
            entered_coord: Some(ec),
            ..
        } = step_explorer(&st.board, &st.cards, exp, None)
        {
            exit_step = Some((exp, ec));
            break;
        }
    }
    let (shared_exit_exp, dest_coord) = exit_step.expect("connected outer portal from origin");
    assert_ne!(dest_coord, shared);

    // Co-locate BOTH Primary and Partner on `shared`, with `primary_triggered_hex = Some(shared)`.
    st.explorer = shared_exit_exp;
    if let ArchetypeState::OtherYou(oy) = &mut st.mode {
        oy.partner = shared_exit_exp;
    }
    st.primary_triggered_hex = Some(shared);
    st.phase = SoloPhase::Move {
        actor: SoloActor::Primary,
        steps_remaining: 1,
        kind: MoveKind::Command {
            ignore_hazards: true,
        },
        after: AfterSoloMove::PlayCard,
        start_coord: shared,
        hit_hazard_this_move: false,
        entered_other_hex_this_move: false,
    };

    // 1. Primary leaves `shared` while Partner is STILL standing on `shared`.
    let after_a = apply_action(&st, SoloAction::StepMove { branch: None }).expect("primary exits");
    assert_eq!(after_a.explorer.pos.coord, dest_coord);
    assert!(
        after_a.board.contains_key(&shared),
        "shared hex must NOT collapse while Partner still stands on it"
    );
    assert!(
        after_a.pending_collapse_coords.contains(&shared),
        "shared hex must be retained in pending_collapse_coords instead of dropped"
    );
    assert_eq!(assert_solo_invariants(&after_a), Vec::<String>::new());

    // 2. Partner leaves `shared` via StepMove -> `shared` MUST now collapse!
    let mut b_move = after_a.clone();
    b_move.phase = SoloPhase::Move {
        actor: SoloActor::Partner,
        steps_remaining: 1,
        kind: MoveKind::Command {
            ignore_hazards: true,
        },
        after: AfterSoloMove::PlayCard,
        start_coord: shared,
        hit_hazard_this_move: false,
        entered_other_hex_this_move: false,
    };
    let after_b =
        apply_action(&b_move, SoloAction::StepMove { branch: None }).expect("partner exits");
    assert!(
        !after_b.board.contains_key(&shared),
        "shared hex MUST collapse the moment the second (final) pawn leaves it"
    );
    assert_eq!(after_b.pending_collapse_coords.len(), 0);
    assert_eq!(assert_solo_invariants(&after_b), Vec::<String>::new());

    // 3. Also verify Partner vacating via `PowerStealth` collapses the retained shared hex!
    let mut b_stealth = after_a;
    if let ArchetypeState::OtherYou(oy) = &mut b_stealth.mode {
        oy.lead_is_a = false;
    }
    let (partner_pos, stealth_dest) = (0..6u8)
        .find_map(|edge| {
            let pos = TilePos {
                coord: shared,
                world_edge: edge,
                portal: Portal::Outer,
            };
            let sc = lablife_rules::graph::get_stealth_shortcuts(
                &b_stealth.board,
                &b_stealth.cards,
                pos,
                true,
            );
            sc.into_iter()
                .find(|s| s.dest.coord != shared)
                .map(|s| (pos, s.dest))
        })
        .expect("stealth shortcut off shared hex");
    if let ArchetypeState::OtherYou(oy) = &mut b_stealth.mode {
        oy.partner.pos = partner_pos;
    }
    b_stealth.phase = SoloPhase::ResolvePower {
        power: Power::Stealth,
        source_card_id: b_stealth.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let after_stealth = apply_action(
        &b_stealth,
        SoloAction::PowerStealth {
            dest: stealth_dest,
            facing: Facing::In,
        },
    )
    .expect("partner stealth");
    assert!(
        !after_stealth.board.contains_key(&shared),
        "shared hex MUST also collapse when final pawn vacates via Stealth"
    );
    assert_eq!(after_stealth.pending_collapse_coords.len(), 0);
    assert_eq!(assert_solo_invariants(&after_stealth), Vec::<String>::new());
}

#[test]
fn bug4_is_power_live_brawn_agrees_with_get_all_legal_actions_past_index_6() {
    let cards = test_deck();
    let wall_tiles = [TileType::Wall; 6];
    let one_outer_tiles = [
        TileType::Fork,
        TileType::Wall,
        TileType::Wall,
        TileType::Wall,
        TileType::Wall,
        TileType::Wall,
    ];
    let mut two_ns = wall_tiles;
    two_ns[0] = TileType::Fork;
    two_ns[3] = TileType::Fork;

    // Build a 5-card vertical chain `(0,-1) -- (0,0)[Exp & Patron] -- (0,1) -- (0,2) -- (0,3)`
    // where `(0,-1)` is the sole uninhabited movable leaf and `(0,4)` (at index >= 6 in
    // `prioritized_placement_coords`) is the ONLY empty coordinate bordering an open Outer portal!
    let mut st = create_solo_game(
        "bug4-brawn-frontier",
        SoloConfig::patron_tour_baseline(),
        cards,
    )
    .expect("game");
    let mut all_board_cids: Vec<CardId> = st.board.values().map(|p| p.card_id).collect();
    all_board_cids.sort_unstable();
    st.board.clear();
    assert!(all_board_cids.len() >= 5);
    let c0 = all_board_cids[0];
    let cm1 = all_board_cids[1];
    let c1 = all_board_cids[2];
    let c2 = all_board_cids[3];
    let c3 = all_board_cids[4];
    for &extra in &all_board_cids[5..] {
        st.discard_pile.push(extra);
    }

    let mut custom_cards = st.cards.to_vec();
    custom_cards[(c0 as usize) - 1].tiles = two_ns;
    custom_cards[(cm1 as usize) - 1].tiles = one_outer_tiles;
    custom_cards[(c1 as usize) - 1].tiles = two_ns;
    custom_cards[(c2 as usize) - 1].tiles = two_ns;
    custom_cards[(c3 as usize) - 1].tiles = two_ns;
    st.cards = Arc::from(custom_cards);

    st.board.insert(
        HexCoord::new(0, 0),
        PlacedCard::new(c0, HexCoord::new(0, 0), 0),
    );
    st.board.insert(
        HexCoord::new(0, -1),
        PlacedCard::new(cm1, HexCoord::new(0, -1), 3),
    );
    st.board.insert(
        HexCoord::new(0, 1),
        PlacedCard::new(c1, HexCoord::new(0, 1), 0),
    );
    st.board.insert(
        HexCoord::new(0, 2),
        PlacedCard::new(c2, HexCoord::new(0, 2), 0),
    );
    st.board.insert(
        HexCoord::new(0, 3),
        PlacedCard::new(c3, HexCoord::new(0, 3), 0),
    );

    let origin_exp = ExplorerState {
        pos: TilePos {
            coord: HexCoord::ORIGIN,
            world_edge: 0,
            portal: Portal::Outer,
        },
        facing: Facing::In,
    };
    st.explorer = origin_exp;
    if let ArchetypeState::PatronTour(pt) = &mut st.mode {
        pt.patron = origin_exp;
        pt.patron_edge = 1; // Aim into empty space so `objective_anchors` only adds ring-1 `(1,-1)`!
    }
    assert_eq!(assert_solo_invariants(&st), Vec::<String>::new());

    let protected = lablife_solo::board::occupied_or_pinned_coords(&st);
    let anchors = lablife_solo::modes::objective_anchors(&st);
    let tos = prioritized_placement_coords(
        &st.board,
        protected.as_slice(),
        st.config.common.board,
        anchors.as_slice(),
    );
    let target_idx = tos
        .iter()
        .position(|&c| c == HexCoord::new(0, 4))
        .expect("(0,4) must be in candidate placement coords");
    assert!(
        target_idx >= 6,
        "expected sole valid Brawn target (0,4) past index 6, got idx={target_idx} in {tos:?}"
    );

    // Core regression assertion: `is_power_live(Power::Brawn)` MUST agree with `get_all_legal_actions`
    // AND capped `get_legal_actions(64)` must NOT fizzle!
    assert!(
        is_power_live(&st, Power::Brawn),
        "is_power_live(Power::Brawn) must scan past tos[..6] and return true"
    );
    st.phase = SoloPhase::ResolvePower {
        power: Power::Brawn,
        source_card_id: st.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let all_actions = get_all_legal_actions(&st);
    assert!(
        all_actions.iter().any(|a| matches!(
            a,
            SoloAction::PowerBrawn {
                from,
                to,
                ..
            } if *from == HexCoord::new(0, -1) && *to == HexCoord::new(0, 4)
        )),
        "expected uncapped Brawn action to (0,4), got {all_actions:?}"
    );
    let capped_actions = get_legal_actions(&st, 64);
    assert!(
        capped_actions.iter().any(|a| matches!(
            a,
            SoloAction::PowerBrawn {
                from,
                to,
                ..
            } if *from == HexCoord::new(0, -1) && *to == HexCoord::new(0, 4)
        )),
        "capped get_legal_actions(64) must NOT fizzle when is_power_live(Brawn) is true, got {capped_actions:?}"
    );
}

#[test]
fn bug5_other_you_cross_twin_spent_no_fallback_and_mentor_eye_contact_independent() {
    let cards = test_deck();

    // 5a: CrossTwinResonance + spent_reunion: when matched sibling is spent, unmatched Twin MUST NOT get a hit!
    let mut cfg_ct = SoloConfig::other_you_baseline();
    if let SoloArchetypeConfig::TheOtherYou {
        synergy,
        spent_reunion,
        mentor_persona,
        ..
    } = &mut cfg_ct.archetype
    {
        *synergy = OtherYouSynergy::CrossTwinResonance;
        *spent_reunion = true;
        *mentor_persona = false;
    }
    let mut st_ct = create_solo_game("bug5a-cross-twin", cfg_ct, cards.clone()).expect("ct");
    // Place Twins at distance 2 (Harmonic Orbit): (0,-1) and (0,1).
    st_ct.explorer =
        best_connected_explorer_on(&st_ct.board, &st_ct.cards, HexCoord::new(0, -1), None)
            .expect("exp a");
    let power_on_b = if let ArchetypeState::OtherYou(oy) = &mut st_ct.mode {
        oy.partner =
            best_connected_explorer_on(&st_ct.board, &st_ct.cards, HexCoord::new(0, 1), None)
                .expect("exp b");
        oy.lead_is_a = true;
        oy.spent_a = false;
        oy.spent_b = true; // Matched Twin B is SPENT!
        let gb = oy.goal_b.expect("goal b");
        let ga = oy.goal_a.expect("goal a");
        let ga_mask = st_ct.cards[(ga as usize) - 1].power_mask();
        // Pick a power on goal_b (disjoint from goal_a) that is live.
        st_ct.cards[(gb as usize) - 1]
            .powers
            .into_iter()
            .find(|&p| (p.bit() & ga_mask) == 0 && is_power_live(&st_ct, p))
            .unwrap_or(st_ct.cards[(gb as usize) - 1].powers[0])
    } else {
        panic!("expected OtherYou");
    };
    let played_card_id = st_ct
        .cards
        .iter()
        .find(|c| c.powers.contains(&power_on_b))
        .expect("card with power_on_b")
        .id;
    st_ct.phase = SoloPhase::ChoosePower {
        played_card_id,
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let after_ct = apply_action(&st_ct, SoloAction::ChoosePower { power: power_on_b })
        .expect("activate power matching spent Twin B goal");
    if let ArchetypeState::OtherYou(oy) = &after_ct.mode {
        assert_eq!(
            oy.hits_a, 0,
            "CrossTwinResonance must NEVER award fallback hit to unmatched Twin A when Twin B is spent"
        );
        assert_eq!(oy.hits_b, 0, "spent Twin B cannot receive hit");
        assert!(!oy.mentor_triggered_this_turn);
    }

    // 5b: mentor_persona: true + synergy: TwinSightline MUST NOT block or conflate each other!
    let mut cfg_mt = SoloConfig::other_you_baseline();
    if let SoloArchetypeConfig::TheOtherYou {
        synergy,
        mentor_persona,
        goal_entries_to_bank,
        ..
    } = &mut cfg_mt.archetype
    {
        *synergy = OtherYouSynergy::TwinSightline;
        *mentor_persona = true;
        *goal_entries_to_bank = 3;
    }
    let mut st_mt = create_solo_game("bug5b-mentor-eye", cfg_mt, cards.clone()).expect("mt");
    // Place Twins at (0,-1) facing edge 3 (ss -> (0,0) -> (0,1)) and (0,1) facing edge 0 (nn -> (0,0) -> (0,-1))
    // for mutual Eye Contact at distance 2 (also Harmonic Orbit 2..=3)!
    let mk_facing_edge = |coord: HexCoord, sight_edge: EdgeIdx| ExplorerState {
        pos: TilePos {
            coord,
            world_edge: sight_edge,
            portal: Portal::Outer,
        },
        facing: Facing::Out,
    };
    st_mt.explorer = mk_facing_edge(HexCoord::new(0, -1), 3);
    let (mentor_power, ga_mask) = if let ArchetypeState::OtherYou(oy) = &mut st_mt.mode {
        oy.partner = mk_facing_edge(HexCoord::new(0, 1), 0);
        oy.lead_is_a = true;
        let mp = oy.mentor_persona.expect("mentor persona");
        let ga = oy.goal_a.expect("goal a");
        let mp_p = st_mt.cards[(mp as usize) - 1]
            .powers
            .into_iter()
            .find(|&p| is_power_live(&st_mt, p))
            .unwrap_or(st_mt.cards[(mp as usize) - 1].powers[0]);
        (mp_p, st_mt.cards[(ga as usize) - 1].power_mask())
    } else {
        panic!("expected OtherYou");
    };

    // Ensure hex (0,-1) matches goal_a for Eye Contact test right after Mentor triggers.
    let mut res = st_mt.unseen_reserve.to_vec();
    let cur_cid = st_mt.board.get(&HexCoord::new(0, -1)).expect("hex").card_id;
    if (st_mt.card(cur_cid).power_mask() & ga_mask) == 0 {
        let pos = res
            .iter()
            .position(|&c| (st_mt.card(c).power_mask() & ga_mask) != 0)
            .expect("matching card");
        let repl = res[pos];
        res[pos] = cur_cid;
        st_mt
            .board
            .get_mut(&HexCoord::new(0, -1))
            .expect("hex")
            .card_id = repl;
    }
    st_mt.unseen_reserve = Arc::from(res);

    // 1. Trigger Mentor via ChoosePower -> sets mentor_triggered_this_turn ONLY!
    let mentor_played_card = st_mt
        .cards
        .iter()
        .find(|c| c.powers.contains(&mentor_power))
        .expect("card with mentor_power")
        .id;
    st_mt.phase = SoloPhase::ChoosePower {
        played_card_id: mentor_played_card,
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let mut after_mentor = apply_action(
        &st_mt,
        SoloAction::ChoosePower {
            power: mentor_power,
        },
    )
    .expect("mentor");
    if let ArchetypeState::OtherYou(oy) = &after_mentor.mode {
        assert!(oy.mentor_triggered_this_turn);
        assert_eq!(oy.mentor_triggers, 1);
        assert!(!oy.eye_contact_triggered_this_turn);
        assert_eq!(oy.eye_contact_triggers, 0);
        assert_eq!(oy.hits_a, 1);
    }

    // 2. Now score in mutual Eye Contact on the SAME turn -> MUST still grant +2 hits (1 -> 3)!
    lablife_solo::modes::on_hex_entered(
        &mut after_mentor,
        SoloActor::Primary,
        HexCoord::new(0, -1),
    );
    if let ArchetypeState::OtherYou(oy) = &after_mentor.mode {
        assert!(
            oy.eye_contact_triggered_this_turn,
            "Mentor trigger must NOT block TwinSightline Eye Contact"
        );
        assert_eq!(oy.eye_contact_triggers, 1);
        assert_eq!(
            oy.mentor_triggers, 1,
            "Eye Contact must NOT inflate mentor_triggers"
        );
        assert_eq!(
            oy.hits_a, 3,
            "Mentor (+1) + Eye Contact (+2) must total 3 hits"
        );
    }

    // 3. Reverse order: Eye Contact first MUST NOT block Mentor on the same turn!
    let mut rev = st_mt;
    lablife_solo::modes::on_hex_entered(&mut rev, SoloActor::Primary, HexCoord::new(0, -1));
    if let ArchetypeState::OtherYou(oy) = &rev.mode {
        assert!(oy.eye_contact_triggered_this_turn);
        assert!(!oy.mentor_triggered_this_turn);
        assert_eq!(oy.hits_a, 2);
    }
    let after_rev_mentor = apply_action(
        &rev,
        SoloAction::ChoosePower {
            power: mentor_power,
        },
    )
    .expect("rev mentor");
    if let ArchetypeState::OtherYou(oy) = &after_rev_mentor.mode {
        assert!(
            oy.mentor_triggered_this_turn,
            "Eye Contact trigger must NOT block Mentor Persona on the same turn"
        );
        assert_eq!(oy.mentor_triggers, 1);
        assert_eq!(oy.eye_contact_triggers, 1);
        assert_eq!(oy.hits_a, 3);
    }
}

#[test]
fn bug6_playmat_r3_pm9_wraparound_connectivity_sightline_and_npc_steps() {
    let cards = test_deck();
    let pm9 = BoardGeometry::PlaymatR3Pm9
        .playmat_spec()
        .expect("pm9 spec");
    let pm18 = BoardGeometry::PlaymatR3Pm18
        .playmat_spec()
        .expect("pm18 spec");

    // Locate an active rim U-turn loop `(rim_a, rim_edge) -> (rim_b, entry_edge)` on PlaymatR3Pm9.
    let mut found = None;
    for q in -3i16..=3 {
        for r in -3i16..=3 {
            let c = HexCoord::new(q, r);
            if hex_distance(HexCoord::ORIGIN, c) != 3 {
                continue;
            }
            for e in ALL_EDGES {
                if let Some(exit) = get_playmat_rim_exit_with_spec(c, e, pm9) {
                    let cont_edge = opposite_edge(exit.target_edge);
                    let inward = neighbor_coord(exit.target_coord, cont_edge);
                    if hex_distance(HexCoord::ORIGIN, inward) <= 3 && inward != c {
                        found = Some((c, e, exit.target_coord, cont_edge, inward));
                        break;
                    }
                }
            }
            if found.is_some() {
                break;
            }
        }
        if found.is_some() {
            break;
        }
    }
    let (rim_a, rim_edge, rim_b, cont_edge, inward_c) = found.expect("active Pm9 rim loop");

    // 1. Wrapped Sightline on PlaymatR3Pm9 vs OpenTable (`None` bit-identical)!
    let mut board = BoardMap::new();
    board.insert(rim_a, PlacedCard::new(cards[0].id, rim_a, 0));
    board.insert(rim_b, PlacedCard::new(cards[1].id, rim_b, 0));
    board.insert(inward_c, PlacedCard::new(cards[2].id, inward_c, 0));

    // OpenTable: aiming out of the rim hits empty off-rim coord -> None!
    assert_eq!(is_on_sightline(&board, rim_a, rim_edge, rim_b, None), None);
    assert_eq!(sightline_ray(&board, rim_a, rim_edge, None).0.len(), 0);

    // PlaymatR3Pm9: wraps across rim U-turn onto `rim_b` (dist 1) and bends inward onto `inward_c` (dist 2)!
    assert_eq!(
        is_on_sightline(&board, rim_a, rim_edge, rim_b, Some(pm9)),
        Some(1)
    );
    assert_eq!(
        is_on_sightline(&board, rim_a, rim_edge, inward_c, Some(pm9)),
        Some(2)
    );
    let (ray, _ext) = sightline_ray(&board, rim_a, rim_edge, Some(pm9));
    assert_eq!(ray.as_slice(), &[rim_b, inward_c]);
    assert_eq!(
        step_sightline_hex(rim_a, rim_edge, Some(pm9)),
        (rim_b, cont_edge)
    );

    // Cycle-guard check on a fully occupied R=3 PlaymatR3Pm18 board: NO ray can infinite-loop or duplicate coords!
    let mut full_r3 = BoardMap::new();
    let mut cid_idx = 0usize;
    for q in -3i16..=3 {
        for r in -3i16..=3 {
            let c = HexCoord::new(q, r);
            if hex_distance(HexCoord::ORIGIN, c) <= 3 {
                full_r3.insert(c, PlacedCard::new(cards[cid_idx].id, c, 0));
                cid_idx += 1;
            }
        }
    }
    let (comp, comp_len) = connected_occupied_component(&full_r3, rim_a, Some(pm9));
    assert_eq!(comp_len, full_r3.len());
    assert!(comp[..comp_len].contains(&rim_b));
    for e in ALL_EDGES {
        let (r_pm18, _) = sightline_ray(&full_r3, rim_a, e, Some(pm18));
        assert!(
            !r_pm18.contains(&rim_a),
            "sightline ray must never cycle back onto origin"
        );
        let _ = is_on_sightline(&full_r3, rim_a, e, HexCoord::new(9, 9), Some(pm18));
    }

    // 2. NPC 1-hex wraparound step: Patron `WanderingCelebrity` wraps across rim U-turn onto `rim_b`!
    let mut cfg_pt = SoloConfig::patron_tour_baseline();
    cfg_pt.common.board = BoardGeometry::PlaymatR3Pm9;
    if let SoloArchetypeConfig::PatronTour { motion, .. } = &mut cfg_pt.archetype {
        *motion = PatronMotion::WanderingCelebrity;
    }
    let mut st_pt = create_solo_game("bug6-pm9-patron", cfg_pt, cards.clone()).expect("pt pm9");
    // Place `rim_a`, `rim_b`, `inward_c` onto the board by relocating 3 cards from `unseen_reserve` (or existing board).
    let mut extra_from_res = st_pt.unseen_reserve.to_vec();
    for target_c in [rim_a, rim_b, inward_c] {
        if !st_pt.board.contains_key(&target_c) {
            let cid = extra_from_res.pop().expect("card from reserve");
            st_pt
                .board
                .insert(target_c, PlacedCard::new(cid, target_c, 0));
        }
    }
    st_pt.unseen_reserve = Arc::from(extra_from_res);
    if let ArchetypeState::PatronTour(pt) = &mut st_pt.mode {
        pt.patron = best_connected_explorer_on(&st_pt.board, &st_pt.cards, rim_a, Some(pm9))
            .expect("patron on rim_a");
        pt.patron_edge = rim_edge;
    }
    // Keep Explorer at ORIGIN (distinct from `rim_b`).
    st_pt.explorer =
        best_connected_explorer_on(&st_pt.board, &st_pt.cards, HexCoord::ORIGIN, Some(pm9))
            .expect("exp");
    assert_eq!(assert_solo_invariants(&st_pt), Vec::<String>::new());

    let _ = apply_end_of_turn_archetype(&mut st_pt);
    if let ArchetypeState::PatronTour(pt) = &st_pt.mode {
        assert_eq!(
            pt.patron.pos.coord, rim_b,
            "Patron WanderingCelebrity on PlaymatR3Pm9 must step around rim U-turn onto rim_b"
        );
        assert_eq!(
            pt.patron_edge, cont_edge,
            "Patron camera must bend cleanly inward along opposite_edge(entry_edge) after rim wrap"
        );
    }

    // 3. NPC 1-hex wraparound step: On-Maze Rival `ClockworkAdvance` wraps across rim U-turn onto `rim_b`!
    let mut cfg_uw = SoloConfig::usurpers_wake_baseline();
    cfg_uw.common.board = BoardGeometry::PlaymatR3Pm9;
    if let SoloArchetypeConfig::UsurpersWake {
        rival_board_mode, ..
    } = &mut cfg_uw.archetype
    {
        *rival_board_mode = RivalBoardMode::ClockworkAdvance;
    }
    let mut st_uw = create_solo_game("bug6-pm9-rival", cfg_uw, cards.clone()).expect("uw pm9");
    let mut res_uw = st_uw.unseen_reserve.to_vec();
    for target_c in [rim_a, rim_b, inward_c] {
        if !st_uw.board.contains_key(&target_c) {
            let cid = res_uw.pop().expect("card");
            st_uw
                .board
                .insert(target_c, PlacedCard::new(cid, target_c, 0));
        }
    }
    // Connect `rim_a`/`inward_c` to ORIGIN via intermediate ring-2 hex so Rival is not marooned!
    let step_to_origin = (0..6u8)
        .map(|e| neighbor_coord(inward_c, e))
        .min_by_key(|&c| hex_distance(c, HexCoord::ORIGIN))
        .expect("bridge");
    if !st_uw.board.contains_key(&step_to_origin) {
        let cid = res_uw.pop().expect("bridge card");
        st_uw
            .board
            .insert(step_to_origin, PlacedCard::new(cid, step_to_origin, 0));
    }
    st_uw.unseen_reserve = Arc::from(res_uw);
    st_uw.explorer =
        best_connected_explorer_on(&st_uw.board, &st_uw.cards, HexCoord::ORIGIN, Some(pm9))
            .expect("exp");
    if let ArchetypeState::UsurpersWake(uw) = &mut st_uw.mode {
        uw.rival_pawn = Some(
            best_connected_explorer_on(&st_uw.board, &st_uw.cards, rim_a, Some(pm9)).expect("rp"),
        );
        uw.rival_edge = rim_edge;
    }
    let _ = apply_end_of_turn_archetype(&mut st_uw);
    if let ArchetypeState::UsurpersWake(uw) = &st_uw.mode {
        assert_eq!(
            uw.rival_pawn.expect("rp").pos.coord,
            rim_b,
            "Rival ClockworkAdvance on PlaymatR3Pm9 must wrap across rim U-turn onto rim_b"
        );
        assert_eq!(uw.rival_edge, cont_edge);
    }

    // 4. NPC 1-hex wraparound step: ShadowHunt `ClockworkPursue` Hunter wraps across rim U-turn onto `rim_b`!
    let mut cfg_sh = SoloConfig::shadow_hunt_baseline();
    cfg_sh.common.board = BoardGeometry::PlaymatR3Pm9;
    cfg_sh.common.defense_slot = DefenseSlot::Sanctuary;
    if let SoloArchetypeConfig::ShadowHunt {
        hunter_motion,
        predator_mode,
        ..
    } = &mut cfg_sh.archetype
    {
        *hunter_motion = HunterMotion::ClockworkPursue;
        *predator_mode = ShadowPredatorMode::TheGaze;
    }
    let mut st_sh = create_solo_game("bug6-pm9-hunter", cfg_sh, cards).expect("sh pm9");
    let mut res_sh = st_sh.unseen_reserve.to_vec();
    for target_c in [rim_a, rim_b, inward_c] {
        if !st_sh.board.contains_key(&target_c) {
            let cid = res_sh.pop().expect("card");
            st_sh
                .board
                .insert(target_c, PlacedCard::new(cid, target_c, 0));
        }
    }
    st_sh.unseen_reserve = Arc::from(res_sh);
    st_sh.explorer =
        best_connected_explorer_on(&st_sh.board, &st_sh.cards, HexCoord::ORIGIN, Some(pm9))
            .expect("exp");
    if let ArchetypeState::ShadowHunt(sh) = &mut st_sh.mode {
        sh.hunters[0].pos =
            best_connected_explorer_on(&st_sh.board, &st_sh.cards, rim_a, Some(pm9)).expect("h0");
        sh.hunters[0].gaze_edge = rim_edge;
    }
    let _ = apply_end_of_turn_archetype(&mut st_sh);
    if let ArchetypeState::ShadowHunt(sh) = &st_sh.mode {
        assert_eq!(
            sh.hunters[0].pos.pos.coord, rim_b,
            "Hunter ClockworkPursue on PlaymatR3Pm9 must wrap across rim U-turn onto rim_b"
        );
        assert_eq!(resolve_outer_neighbor(rim_a, rim_edge, Some(pm9)).0, rim_b);
        assert_eq!(sh.hunters[0].gaze_edge, cont_edge);
    }
}

#[test]
fn solo_kernel_rejects_mismatched_resolve_power_and_occupied_targets_directly() {
    use lablife_solo::engine::{apply_action, apply_action_mut, get_all_legal_actions};
    use lablife_solo::session::SoloSession;
    use lablife_solo::types::{SoloAction, SoloPhase};

    let cards = test_deck();
    let cfg = SoloConfig::shadow_hunt_baseline();
    let mut state =
        create_solo_game("kernel-guard-test", cfg.clone(), cards.clone()).expect("game");

    // Enter ResolvePower for Curiosity, then attempt an illegal PowerKnowHow on the explorer's hex.
    let exp_coord = state.explorer.pos.coord;
    state.phase = SoloPhase::ResolvePower {
        power: lablife_rules::types::Power::Curiosity,
        source_card_id: state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let wrong_power = SoloAction::PowerKnowHow { coord: exp_coord };
    assert!(
        apply_action(&state, wrong_power).is_err(),
        "apply_action must reject mismatched power variant in ResolvePower"
    );
    assert!(
        apply_action_mut(&mut state.clone(), wrong_power).is_err(),
        "apply_action_mut must reject mismatched power variant in ResolvePower"
    );

    // Even when KnowHow is the expected power, targeting the occupied explorer hex must fail.
    let mut kh_cfg = SoloConfig::shadow_hunt_baseline();
    kh_cfg.common.defense_slot = DefenseSlot::KnowHow;
    let mut kh_state = create_solo_game("kernel-kh-occ", kh_cfg, cards.clone()).expect("kh game");
    let kh_exp = kh_state.explorer.pos.coord;
    kh_state.phase = SoloPhase::ResolvePower {
        power: lablife_rules::types::Power::KnowHow,
        source_card_id: kh_state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    assert!(
        apply_action_mut(
            &mut kh_state.clone(),
            SoloAction::PowerKnowHow { coord: kh_exp }
        )
        .is_err(),
        "PowerKnowHow must reject deleting the Explorer's own hex"
    );

    // Verify single-action SoloSession::apply accepts every legal action cleanly across 4 modes.
    for (seed, mode_cfg) in [
        ("val-oy", SoloConfig::other_you_baseline()),
        ("val-sh", SoloConfig::shadow_hunt_baseline()),
        ("val-uw", SoloConfig::usurpers_wake_baseline()),
        ("val-pt", SoloConfig::patron_tour_baseline()),
    ] {
        let mut sess = SoloSession::new(seed, mode_cfg, cards.clone()).expect("session");
        for step in 0..40usize {
            if sess.is_game_over() {
                break;
            }
            let legal = get_all_legal_actions(sess.state());
            assert!(!legal.is_empty(), "{seed} step {step} had no legal actions");
            let chosen = legal[step % legal.len()];
            sess.apply(chosen)
                .expect("every get_all_legal_actions entry must pass SoloSession::apply");
        }
    }
}

#[test]
fn solo_single_action_validator_handles_extreme_coords_deviance_order_and_brawn_rim() {
    use lablife_rules::types::{PlacedCard, Power};
    use lablife_solo::config::BoardGeometry;
    use lablife_solo::engine::{apply_action, get_all_legal_actions};

    let cards = test_deck();

    // 1. Extreme i16 coords must return Err(IllegalAction), never overflow neighbor arithmetic.
    let mut open_cfg = SoloConfig::shadow_hunt_baseline();
    open_cfg.common.board = BoardGeometry::OpenTable;
    let mut open_state = create_solo_game("extreme-coord", open_cfg, cards.clone()).expect("open");
    open_state.phase = SoloPhase::PlayCard {
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let extreme_play = SoloAction::PlayCard {
        card_id: open_state.hand[0],
        coord: HexCoord::new(i16::MAX, i16::MIN),
        rotation: 0,
    };
    assert!(apply_action(&open_state, extreme_play).is_err());

    // 2. Reversed Deviance pairs must be rejected so validate_single_action matches enumeration.
    let mut dev_state = create_solo_game(
        "deviance-order",
        SoloConfig::patron_tour_baseline(),
        cards.clone(),
    )
    .expect("dev");
    dev_state.phase = SoloPhase::ResolvePower {
        power: Power::Deviance,
        source_card_id: dev_state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let dev_legal = get_all_legal_actions(&dev_state);
    if let Some(SoloAction::PowerDeviance {
        coord_a,
        coord_b,
        rotation_a,
        rotation_b,
    }) = dev_legal.first().copied()
    {
        assert!(
            apply_action(
                &dev_state,
                SoloAction::PowerDeviance {
                    coord_a,
                    coord_b,
                    rotation_a,
                    rotation_b,
                }
            )
            .is_ok()
        );
        assert!(
            apply_action(
                &dev_state,
                SoloAction::PowerDeviance {
                    coord_a: coord_b,
                    coord_b: coord_a,
                    rotation_a: rotation_b,
                    rotation_b: rotation_a,
                }
            )
            .is_err(),
            "reversed Deviance pair must be rejected by strict validator"
        );
    }

    // 3. Playmat rim Brawn: place uninhabited rim cards on PlaymatR3Pm18 so rim-loop portal
    // connections are exercised, and assert every enumerated Brawn move passes `apply_action`.
    let mut pm_cfg = SoloConfig::shadow_hunt_baseline();
    pm_cfg.common.board = BoardGeometry::PlaymatR3Pm18;
    let mut pm_state = create_solo_game("brawn-rim-test", pm_cfg, cards).expect("pm");
    let playmat = pm_state.config.common.board.playmat_spec();
    let rim_from = HexCoord::new(3, 0);
    let rim_to = HexCoord::new(3, -1);
    let rim_partner = lablife_rules::hex::ALL_EDGES
        .iter()
        .map(|&e| lablife_rules::graph::resolve_outer_neighbor(rim_to, e, playmat).0)
        .find(|&nc| nc != rim_from && nc != rim_to && !pm_state.board.contains_key(&nc))
        .expect("Playmat18 rim loop partner for (3,-1)");
    let mut open_cards: Vec<_> = pm_state
        .draw_pile
        .iter()
        .copied()
        .filter(|&cid| {
            pm_state
                .card(cid)
                .tiles
                .iter()
                .all(|t| !matches!(t, TileType::Wall))
        })
        .collect();
    if open_cards.len() < 2 {
        open_cards = pm_state.draw_pile.clone();
        open_cards.sort_by_key(|&cid| {
            std::cmp::Reverse(
                pm_state
                    .card(cid)
                    .tiles
                    .iter()
                    .filter(|t| !matches!(t, TileType::Wall))
                    .count(),
            )
        });
    }
    let best_card = open_cards[0];
    let partner_card = open_cards[1];
    pm_state
        .draw_pile
        .retain(|&c| c != best_card && c != partner_card);
    pm_state
        .board
        .insert(rim_from, PlacedCard::new(best_card, rim_from, 0));
    pm_state
        .board
        .insert(rim_partner, PlacedCard::new(partner_card, rim_partner, 0));
    pm_state.phase = SoloPhase::ResolvePower {
        power: Power::Brawn,
        source_card_id: pm_state.hand[0],
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let brawn_legal = get_all_legal_actions(&pm_state);
    assert!(
        brawn_legal.iter().any(|act| matches!(
            act,
            SoloAction::PowerBrawn { from, to, .. } if *from == rim_from && *to == rim_to
        )),
        "expected legal Playmat18 rim Brawn move from {rim_from:?} to {rim_to:?}"
    );
    for act in brawn_legal {
        assert!(
            apply_action(&pm_state, act).is_ok(),
            "every enumerated Playmat18 Brawn action must pass apply_action: {act:?}"
        );
    }
}
