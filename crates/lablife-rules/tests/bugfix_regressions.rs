#![allow(clippy::expect_used, clippy::panic)]

use lablife_core::{DeckGenerationConfig, Portal, TileType};
use lablife_rules::GameSession;
use lablife_rules::engine::{apply_action, create_game, get_legal_actions, validate_invariants};
use lablife_rules::graph::{card_exit_mask, is_valid_tile_pos};
use lablife_rules::hex::get_coords_within_radius;
use lablife_rules::types::{
    ActiveMoveContext, AfterMove, AvatarAbility, CommandMode, DeckExhaustionMode, DevianceMode,
    EngineError, ExhaustionResume, ExplorerState, Facing, GameAction, GameOverReason, GamePhase,
    GameState, GoalSwapMode, HexCoord, KnowHowMode, MarketMode, OverdriveMode, PendingPowerContext,
    PlacedCard, PlacementOverflowMode, Power, PowerSourceKey, RulesetConfig, SanctuaryMode,
    TilePos, TurnOrderMode, VoidBehavior, default_canonical_deck,
};
use std::collections::HashMap;
use std::sync::Arc;

fn advance_past_setup(mut state: GameState) -> GameState {
    for _ in 0..64 {
        if !matches!(
            state.phase,
            GamePhase::SetupGoal { .. }
                | GamePhase::SetupPlace { .. }
                | GamePhase::SetupExplorer { .. }
        ) {
            break;
        }
        let act = get_legal_actions(&state, 1)[0];
        state = apply_action(&state, act).expect("setup action");
    }
    state
}

#[test]
fn hand_cap_scales_with_initial_hand_size_6_and_7() {
    for initial_hand in [6u8, 7u8] {
        let mut rs = RulesetConfig::canonical();
        rs.initial_hand_size = initial_hand;
        rs.optional_power = true;
        rs.luck_mode = lablife_rules::types::LuckMode::Draw3Keep3;
        let expected_cap = initial_hand - 2;
        let mut state = create_game(&format!("handcap-{initial_hand}"), 2, 12, rs, None)
            .expect("valid hand size");
        assert_eq!(state.max_hand_size(), expected_cap);
        assert_eq!(validate_invariants(&state), Vec::<String>::new());

        state = advance_past_setup(state);
        assert_eq!(state.players[0].hand.len(), expected_cap as usize);
        assert_eq!(state.players[1].hand.len(), expected_cap as usize);
        assert_eq!(validate_invariants(&state), Vec::<String>::new());

        // Play a card and decline its power -> normal refill keeps full `expected_cap` hand without trimming to 3.
        while !matches!(state.phase, GamePhase::PlayCard { .. }) {
            let act = get_legal_actions(&state, 1)[0];
            state = apply_action(&state, act).expect("advance to PlayCard");
            assert_eq!(validate_invariants(&state), Vec::<String>::new());
        }
        let play_act = get_legal_actions(&state, 1)[0];
        state = apply_action(&state, play_act).expect("play card");
        state = apply_action(&state, GameAction::DeclinePower).expect("decline power");
        assert_eq!(validate_invariants(&state), Vec::<String>::new());
        assert_eq!(
            state.players[0].hand.len(),
            expected_cap as usize,
            "normal turn refill must preserve {expected_cap}-card hand cap"
        );

        // Over-drawing via Luck::Draw3Keep3 must enter TrimHand with `max_hand == expected_cap`, NOT 3!
        let played = state.players[1].hand.remove(0);
        state.discard_pile.push(played);
        state.turn_moved = true;
        state.turn_played_card = true;
        state.phase = GamePhase::ResolvePower {
            pending: PendingPowerContext {
                power: Power::Luck,
                source_key: PowerSourceKey::Played(played),
                chain_sources: vec![PowerSourceKey::Played(played)],
                chain_powers_mask: Power::Luck.bit(),
                greed_depth: 0,
            },
            is_greed_bonus: false,
        };
        state = apply_action(&state, GameAction::PowerLuck).expect("Draw3Keep3");
        assert!(
            matches!(state.phase, GamePhase::TrimHand { max_hand, .. } if max_hand == expected_cap),
            "expected TrimHand with max_hand={expected_cap}, got {:?}",
            state.phase
        );
        while matches!(state.phase, GamePhase::TrimHand { .. }) {
            let act = get_legal_actions(&state, 1)[0];
            state = apply_action(&state, act).expect("trim");
            assert_eq!(validate_invariants(&state), Vec::<String>::new());
        }
        assert_eq!(state.players[1].hand.len(), expected_cap as usize);
    }
}

#[test]
fn create_game_rejects_invalid_ruleset_and_undersized_deck() {
    let mut bad_hand = RulesetConfig::canonical();
    bad_hand.initial_hand_size = 2;
    assert!(matches!(
        create_game("bad-hand-low", 2, 7, bad_hand, None),
        Err(EngineError::InvalidConfig(_))
    ));

    let mut bad_hand_hi = RulesetConfig::canonical();
    bad_hand_hi.initial_hand_size = 8;
    assert!(matches!(
        create_game("bad-hand-hi", 2, 7, bad_hand_hi, None),
        Err(EngineError::InvalidConfig(_))
    ));

    let mut dual_sanc = RulesetConfig::canonical();
    dual_sanc.deviance_mode = DevianceMode::Sanctuary;
    dual_sanc.know_how_mode = KnowHowMode::Sanctuary;
    assert!(matches!(
        create_game("dual-sanc", 2, 7, dual_sanc, None),
        Err(EngineError::InvalidConfig(_))
    ));

    let mut mkt_cross = RulesetConfig::canonical();
    mkt_cross.market_mode = MarketMode::Open2;
    mkt_cross.goal_swap_mode = GoalSwapMode::Crossroads3;
    assert!(matches!(
        create_game("mkt-cross", 2, 7, mkt_cross, None),
        Err(EngineError::InvalidConfig(_))
    ));

    // Deck too small for 6 seats x 5 cards = 30 cards -> must fail cleanly without panicking!
    let (full_deck, _) =
        default_canonical_deck("tiny-deck-src", DeckGenerationConfig::default()).expect("deck");
    let tiny: Arc<[_]> = Arc::from(&full_deck[..12]);
    assert!(matches!(
        create_game("tiny-deck", 6, 7, RulesetConfig::canonical(), Some(tiny)),
        Err(EngineError::InvalidConfig(_))
    ));
}

#[test]
fn cycle_hand_during_post_play_move_trims_before_end_turn() {
    let mut rs = RulesetConfig::canonical();
    rs.turn_order_mode = TurnOrderMode::PlayThenMove;
    rs.avatar_ability_charges = 1;
    let mut state = advance_past_setup(
        create_game("cycle-hand-endturn", 2, 18, rs, None).expect("create_game"),
    );

    // Put Player 0 at start of post-play Move (AfterMove::EndTurn) with CycleHand available.
    state.turn_played_card = true;
    state.players[0].avatar_ability = AvatarAbility::CycleHand;
    state.players[0].avatar_charges = 1;
    state.phase = GamePhase::Move(ActiveMoveContext {
        target_player_id: 0,
        controller_player_id: 0,
        steps_remaining: lablife_rules::types::STEPS_PER_MOVE,
        after_move: AfterMove::EndTurn,
    });
    assert_eq!(state.players[0].hand.len(), 3);

    state = apply_action(&state, GameAction::UseAvatarAbility).expect("activate CycleHand");
    assert_eq!(state.players[0].hand.len(), 5);
    assert!(state.pending_hand_trim);
    assert_eq!(validate_invariants(&state), Vec::<String>::new());

    // Finish the Move phase; it must enter TrimHand (NOT leak 5 cards to Player 1's turn!).
    let mut saw_trim = false;
    for _ in 0..16 {
        if matches!(state.phase, GamePhase::TrimHand { .. }) {
            saw_trim = true;
            break;
        }
        if matches!(state.phase, GamePhase::GameOver { .. }) {
            break;
        }
        let act = get_legal_actions(&state, 1)[0];
        state = apply_action(&state, act).expect("step move");
        assert_eq!(validate_invariants(&state), Vec::<String>::new());
    }
    assert!(
        saw_trim,
        "CycleHand in post-play Move must enter TrimHand before advancing turn"
    );
    while matches!(state.phase, GamePhase::TrimHand { .. }) {
        let act = get_legal_actions(&state, 1)[0];
        state = apply_action(&state, act).expect("trim card");
        assert_eq!(validate_invariants(&state), Vec::<String>::new());
    }
    assert_eq!(state.players[0].hand.len(), 3);
    assert_eq!(state.active_player_index, 1);
}

#[test]
fn invalid_rotations_and_world_edges_are_rejected_without_panic() {
    let mut state =
        create_game("invalid-edges", 2, 12, RulesetConfig::canonical(), None).expect("create_game");
    // Advance through SetupGoal and SetupPlace so board has 2 cards and phase is SetupExplorer.
    for _ in 0..4 {
        let act = get_legal_actions(&state, 1)[0];
        state = apply_action(&state, act).expect("setup step");
    }
    assert!(matches!(state.phase, GamePhase::SetupExplorer { .. }));
    let any_coord = *state.board.keys().next().expect("board card");
    for bad_edge in [6u8, 7u8, 255u8] {
        let bad_pos = TilePos {
            coord: any_coord,
            world_edge: bad_edge,
            portal: Portal::Outer,
        };
        assert!(!is_valid_tile_pos(&state.board, &state.cards, bad_pos));
        assert!(
            apply_action(
                &state,
                GameAction::SetupExplorer {
                    pos: bad_pos,
                    facing: Facing::In,
                },
            )
            .is_err()
        );
    }

    // card_exit_mask must never underflow or panic even with unnormalized rotation / entry_edge.
    let mut unnorm = state.board.get(&any_coord).expect("placed").clone();
    unnorm.rotation = 7;
    let _ = card_exit_mask(&unnorm, &state.cards, 7);

    // Finish setup and test Power::{Logic, Brawn, Deviance, Creativity} reject rotation >= 6.
    state = advance_past_setup(state);
    // Add an uninhabited card at (2, 0) and (2, -1) for power targets.
    let c1 = state.draw_pile.remove(0);
    let c2 = state.draw_pile.remove(0);
    let ca = HexCoord::new(2, 0);
    let cb = HexCoord::new(2, -1);
    state.board.insert(ca, PlacedCard::new(c1, ca, 0));
    state.board.insert(cb, PlacedCard::new(c2, cb, 0));

    let mk_pending = |power: Power| PendingPowerContext {
        power,
        source_key: PowerSourceKey::Played(1),
        chain_sources: vec![PowerSourceKey::Played(1)],
        chain_powers_mask: power.bit(),
        greed_depth: 0,
    };

    for bad_rot in [6u8, 7u8] {
        // Logic rotation: 6 used to be a no-op bypass, rotation: 7 underflowed u8!
        let mut s = state.clone();
        s.phase = GamePhase::ResolvePower {
            pending: mk_pending(Power::Logic),
            is_greed_bonus: false,
        };
        assert!(
            apply_action(
                &s,
                GameAction::PowerLogic {
                    coord: ca,
                    rotation: bad_rot
                }
            )
            .is_err()
        );

        // Brawn
        let mut s = state.clone();
        s.phase = GamePhase::ResolvePower {
            pending: mk_pending(Power::Brawn),
            is_greed_bonus: false,
        };
        assert!(
            apply_action(
                &s,
                GameAction::PowerBrawn {
                    from: ca,
                    to: HexCoord::new(3, 0),
                    rotation: bad_rot,
                },
            )
            .is_err()
        );

        // Deviance
        let mut s = state.clone();
        s.phase = GamePhase::ResolvePower {
            pending: mk_pending(Power::Deviance),
            is_greed_bonus: false,
        };
        assert!(
            apply_action(
                &s,
                GameAction::PowerDeviance {
                    coord_a: ca,
                    coord_b: cb,
                    rotation_a: bad_rot,
                    rotation_b: 0,
                },
            )
            .is_err()
        );
        assert!(
            apply_action(
                &s,
                GameAction::PowerDeviance {
                    coord_a: ca,
                    coord_b: cb,
                    rotation_a: 0,
                    rotation_b: bad_rot,
                },
            )
            .is_err()
        );

        // Creativity
        let mut s = state.clone();
        let hcard = s.players[0].hand[0];
        s.phase = GamePhase::ResolvePower {
            pending: mk_pending(Power::Creativity),
            is_greed_bonus: false,
        };
        assert!(
            apply_action(
                &s,
                GameAction::PowerCreativity {
                    hand_card_id: hcard,
                    target: ca,
                    rotation: bad_rot,
                },
            )
            .is_err()
        );
    }
}

#[test]
fn sanctuary_perimeter_shield_blocks_skyscraper_play_card_and_brawn() {
    let mut rs = RulesetConfig::canonical();
    rs.board_radius_limit = Some(1); // 7 hexes total -> easy to fill completely for skyscraper mode
    rs.placement_overflow_mode = PlacementOverflowMode::Stack;
    rs.deviance_mode = DevianceMode::Sanctuary;
    rs.sanctuary_mode = SanctuaryMode::PerimeterOnly;

    let mut state =
        advance_past_setup(create_game("sanctuary-sky", 2, 18, rs, None).expect("create_game"));

    // Fill all 7 hexes within radius 1, moving existing cards cleanly without breaking conservation.
    let all_r1 = get_coords_within_radius(1);
    for &c in &all_r1 {
        if !state.board.contains_key(&c) {
            let cid = state.draw_pile.remove(0);
            state.board.insert(c, PlacedCard::new(cid, c, 0));
        }
    }
    // Place explorers on opposite rim hexes: P0 at (1, -1), P1 at (-1, 1).
    let p0_coord = HexCoord::new(1, -1);
    let p1_coord = HexCoord::new(-1, 1);
    let pick_tile = |s: &GameState, coord: HexCoord| -> TilePos {
        let placed = s.board.get(&coord).expect("coord on board");
        lablife_rules::graph::get_card_tiles(placed, &s.cards)[0]
    };
    state.players[0].explorer = Some(ExplorerState {
        pos: pick_tile(&state, p0_coord),
        facing: Facing::In,
    });
    state.players[1].explorer = Some(ExplorerState {
        pos: pick_tile(&state, p1_coord),
        facing: Facing::In,
    });

    // Activate P1's Sanctuary perimeter shield centered at (-1, 1): shields (-1, 1), (-1, 0), (0, 1), (0, 0).
    let shielded_uninhabited = HexCoord::new(0, 1);
    state.players[1].perimeter_shield_coord = Some(p1_coord);
    state.players[1].perimeter_shield_until_turn = state.turn + 2;
    assert!(lablife_rules::engine::is_coord_perimeter_shielded(
        &state,
        shielded_uninhabited
    ));

    // 1. Skyscraper PlayCard must NEVER offer or accept the shielded hex.
    state.active_player_index = 0;
    state.phase = GamePhase::PlayCard {
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let legal_play = get_legal_actions(&state, usize::MAX);
    assert!(
        !legal_play.iter().any(|a| matches!(
            a,
            GameAction::PlayCard { coord, .. } if *coord == shielded_uninhabited
        )),
        "skyscraper PlayCard must exclude perimeter-shielded coord"
    );
    let hcard = state.players[0].hand[0];
    for rot in 0..6 {
        assert!(
            apply_action(
                &state,
                GameAction::PlayCard {
                    card_id: hcard,
                    coord: shielded_uninhabited,
                    rotation: rot,
                },
            )
            .is_err(),
            "skyscraper PlayCard onto shielded coord must be rejected"
        );
    }

    // 2. Power::Brawn with an under-stack at an unshielded hex (1, 0) keeps board full -> is_sky == true!
    // Destination onto shielded_uninhabited must be excluded & rejected!
    let unshielded_from = HexCoord::new(1, 0);
    assert!(!lablife_rules::engine::is_coord_perimeter_shielded(
        &state,
        unshielded_from
    ));
    let under_cid = state.draw_pile.remove(0);
    state
        .board
        .get_mut(&unshielded_from)
        .expect("from on board")
        .push_under_front(under_cid);
    state.phase = GamePhase::ResolvePower {
        pending: PendingPowerContext {
            power: Power::Brawn,
            source_key: PowerSourceKey::Played(1),
            chain_sources: vec![PowerSourceKey::Played(1)],
            chain_powers_mask: Power::Brawn.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };
    let legal_brawn = get_legal_actions(&state, usize::MAX);
    assert!(
        !legal_brawn.iter().any(|a| matches!(
            a,
            GameAction::PowerBrawn { to, .. } if *to == shielded_uninhabited
        )),
        "skyscraper Power::Brawn must exclude perimeter-shielded destination"
    );
    for rot in 0..6 {
        assert!(
            apply_action(
                &state,
                GameAction::PowerBrawn {
                    from: unshielded_from,
                    to: shielded_uninhabited,
                    rotation: rot,
                },
            )
            .is_err(),
            "skyscraper Power::Brawn onto shielded destination must be rejected"
        );
    }
}

#[test]
fn power_greed_empty_draw_pile_routes_first_draw_through_market_and_armageddon() {
    // Part A: OpenMarket with empty draw_pile & 2 market cards must yield 2 sequential drafts (+2 cards).
    let mut rs = RulesetConfig::canonical();
    rs.market_mode = MarketMode::Open2;
    rs.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
    let mut state =
        advance_past_setup(create_game("greed-open-market", 2, 18, rs, None).expect("create_game"));
    // Drain draw_pile into discard_pile while keeping 2 open market cards.
    let drained = std::mem::take(&mut state.draw_pile);
    state.discard_pile.extend(drained);
    assert_eq!(state.draw_pile, [] as [u16; 0]);
    assert_eq!(state.market_cards.len(), 2);

    // Simulate having just played a card (2 cards in hand) and resolving Power::Greed.
    let played = state.players[0].hand.remove(0);
    state.discard_pile.push(played);
    let hand_before = state.players[0].hand.len();
    state.phase = GamePhase::ResolvePower {
        pending: PendingPowerContext {
            power: Power::Greed,
            source_key: PowerSourceKey::Played(played),
            chain_sources: vec![PowerSourceKey::Played(played)],
            chain_powers_mask: Power::Greed.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };

    state = apply_action(&state, GameAction::PowerGreed).expect("apply PowerGreed");
    assert_eq!(
        state.phase,
        GamePhase::DraftMarket {
            resume: ExhaustionResume::GreedFirstDraw { greed_depth: 1 },
        }
    );
    assert_eq!(validate_invariants(&state), Vec::<String>::new());

    let draft1 = state.market_cards[0];
    state = apply_action(
        &state,
        GameAction::DraftMarketCard {
            card_id: Some(draft1),
        },
    )
    .expect("draft 1st card");
    assert_eq!(
        state.phase,
        GamePhase::DraftMarket {
            resume: ExhaustionResume::GreedBonus { greed_depth: 1 },
        }
    );
    assert_eq!(validate_invariants(&state), Vec::<String>::new());

    let draft2 = state.market_cards[0];
    state = apply_action(
        &state,
        GameAction::DraftMarketCard {
            card_id: Some(draft2),
        },
    )
    .expect("draft 2nd card");
    assert_eq!(state.players[0].hand.len(), hand_before + 2);
    assert_eq!(
        state.phase,
        GamePhase::PlayCard {
            is_greed_bonus: true,
            greed_depth: 1,
        }
    );
    assert_eq!(validate_invariants(&state), Vec::<String>::new());

    // Part B: ArmageddonOnly with empty draw_pile & discard cards must trigger Armageddon and draw 2 cards.
    let mut rs_arm = RulesetConfig::canonical();
    rs_arm.deck_exhaustion_mode = DeckExhaustionMode::ArmageddonOnly;
    let mut s_arm = advance_past_setup(
        create_game("greed-armageddon", 2, 18, rs_arm, None).expect("create_game"),
    );
    let drained_arm = std::mem::take(&mut s_arm.draw_pile);
    s_arm.discard_pile.extend(drained_arm);
    let played_arm = s_arm.players[0].hand.remove(0);
    s_arm.discard_pile.push(played_arm);
    let hand_before_arm = s_arm.players[0].hand.len();
    s_arm.phase = GamePhase::ResolvePower {
        pending: PendingPowerContext {
            power: Power::Greed,
            source_key: PowerSourceKey::Played(played_arm),
            chain_sources: vec![PowerSourceKey::Played(played_arm)],
            chain_powers_mask: Power::Greed.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };

    s_arm = apply_action(&s_arm, GameAction::PowerGreed).expect("apply PowerGreed armageddon");
    assert_eq!(s_arm.telemetry.armageddons, 1);
    assert_eq!(s_arm.players[0].hand.len(), hand_before_arm + 2);
    assert_eq!(
        s_arm.phase,
        GamePhase::PlayCard {
            is_greed_bonus: true,
            greed_depth: 1,
        }
    );
    assert_eq!(validate_invariants(&s_arm), Vec::<String>::new());
}

#[test]
fn overdrive_lower_target_by_two_triggers_victory_on_reshuffle() {
    let mut rs = RulesetConfig::canonical();
    rs.overdrive_mode = OverdriveMode::LowerTargetByTwo;
    rs.deck_exhaustion_mode = DeckExhaustionMode::ReshuffleDiscard;
    rs.optional_power = true;

    let mut state = advance_past_setup(
        create_game("overdrive-reshuffle-win", 2, 9, rs, None).expect("create_game"),
    );
    // Player 0 is at 7/9; draining draw_pile into discard_pile means next reshuffle drops target 9 -> 7!
    let drained = std::mem::take(&mut state.draw_pile);
    state.discard_pile.extend(drained);
    state.players[0].score = 7;
    state.turn_moved = true;
    state.turn_played_card = true;
    let played = state.players[0].hand.remove(0);
    state.discard_pile.push(played);
    state.phase = GamePhase::ChoosePower {
        played_card_id: played,
        is_greed_bonus: false,
        greed_depth: 0,
        luck_chain: None,
    };

    state =
        apply_action(&state, GameAction::DeclinePower).expect("decline triggers draw/reshuffle");
    assert_eq!(state.telemetry.reshuffles, 1);
    assert_eq!(state.effective_target_points(), 7);
    assert_eq!(
        state.phase,
        GamePhase::GameOver {
            winner_ids: vec![0],
            reason: GameOverReason::TargetReached,
        }
    );
    assert_eq!(validate_invariants(&state), Vec::<String>::new());
}

#[test]
fn command_no_win_on_other_turn_wins_on_zero_penalty_dead_end_and_void() {
    let mut rs = RulesetConfig::canonical();
    rs.command_can_win_on_other_turn = false;
    rs.dead_end_penalty = 0;
    rs.void_points = 0;
    rs.void_behavior = VoidBehavior::KeepGoal;

    let base = advance_past_setup(
        create_game("cmd-zero-hazard-win", 2, 7, rs, None).expect("create_game"),
    );

    // Find a card on board with an outer portal facing an empty hex (Void), and synthesize a Wall card for DeadEnd.
    let mut void_case = base.clone();
    void_case.players[0].score = 7;
    let mut found_void_pos = None;
    'find_void: for placed in void_case.board.values() {
        for edge in 0..6u8 {
            let t = lablife_rules::graph::get_world_tile_type(placed, &void_case.cards, edge);
            let n = lablife_rules::hex::neighbor_coord(placed.coord, edge);
            if t.has_outer_portal() && !void_case.board.contains_key(&n) {
                found_void_pos = Some(TilePos {
                    coord: placed.coord,
                    world_edge: edge,
                    portal: Portal::Outer,
                });
                break 'find_void;
            }
        }
    }
    let void_pos = found_void_pos.expect("found outer portal facing void");
    void_case.players[0].explorer = Some(ExplorerState {
        pos: void_pos,
        facing: Facing::Out,
    });
    void_case.phase = GamePhase::Move(ActiveMoveContext {
        target_player_id: 0,
        controller_player_id: 0,
        steps_remaining: 3,
        after_move: AfterMove::PlayCard,
    });
    let after_void =
        apply_action(&void_case, GameAction::StepMove { branch: None }).expect("step into void");
    assert_eq!(
        after_void.phase,
        GamePhase::GameOver {
            winner_ids: vec![0],
            reason: GameOverReason::TargetReached,
        }
    );

    // DeadEnd case: place a neighbor card whose facing edge is a Wall!
    let mut dead_case = void_case.clone();
    let wall_coord = lablife_rules::hex::neighbor_coord(void_pos.coord, void_pos.world_edge);
    let opp_edge = lablife_rules::hex::opposite_edge(void_pos.world_edge);
    let mut wall_card_rot = None;
    'find_wall: for (idx, &cid) in dead_case.draw_pile.iter().enumerate() {
        let card = dead_case.card(cid);
        for rot in 0..6u8 {
            let local = lablife_rules::hex::world_to_local_edge(opp_edge, rot);
            if card.tiles[local as usize] == TileType::Wall {
                wall_card_rot = Some((idx, cid, rot));
                break 'find_wall;
            }
        }
    }
    let (dp_idx, wall_cid, wall_rot) = wall_card_rot.expect("found wall-facing card");
    dead_case.draw_pile.remove(dp_idx);
    dead_case
        .board
        .insert(wall_coord, PlacedCard::new(wall_cid, wall_coord, wall_rot));
    let after_dead = apply_action(&dead_case, GameAction::StepMove { branch: None })
        .expect("step into dead end");
    assert_eq!(
        after_dead.phase,
        GamePhase::GameOver {
            winner_ids: vec![0],
            reason: GameOverReason::TargetReached,
        }
    );
}

#[test]
fn session_step_move_attributes_hijack_score_to_commander() {
    let mut rs = RulesetConfig::canonical();
    rs.command_mode = CommandMode::HijackScore;
    rs.command_steps = 3;
    rs.match_points = 3;
    rs.mismatch_points = -1;
    rs.allow_negative_scores = true;

    let mut session = GameSession::new(
        "hijack-event-attr",
        vec!["Commander".to_owned(), "Victim".to_owned()],
        18,
        rs,
        None,
        HashMap::new(),
    )
    .expect("create session");

    // Advance past setup using legal actions.
    while !matches!(session.state().phase, GamePhase::Move(_)) {
        let act = session.legal_actions(1)[0];
        session.apply(act).expect("setup");
    }

    // Play a card or directly step via Command by checking `synthesize_turn_events` on a HijackScore Move!
    let mut prev = session.state().clone();
    // Ensure P1's explorer sits on an outer portal facing an adjacent card so StepMove crosses into it.
    let mut crossing = None;
    'find_cross: for placed in prev.board.values() {
        for edge in 0..6u8 {
            let t = lablife_rules::graph::get_world_tile_type(placed, &prev.cards, edge);
            if !t.has_outer_portal() {
                continue;
            }
            let n_coord = lablife_rules::hex::neighbor_coord(placed.coord, edge);
            if let Some(n_placed) = prev.board.get(&n_coord) {
                let opp = lablife_rules::hex::opposite_edge(edge);
                if lablife_rules::graph::get_world_tile_type(n_placed, &prev.cards, opp)
                    .has_outer_portal()
                {
                    crossing = Some(TilePos {
                        coord: placed.coord,
                        world_edge: edge,
                        portal: Portal::Outer,
                    });
                    break 'find_cross;
                }
            }
        }
    }
    let pos = crossing.expect("adjacent connected cards on board");
    prev.active_player_index = 0;
    prev.players[0].score = 5;
    prev.players[1].score = 5;
    prev.players[1].explorer = Some(ExplorerState {
        pos,
        facing: Facing::Out,
    });
    prev.phase = GamePhase::Move(ActiveMoveContext {
        target_player_id: 1,
        controller_player_id: 0,
        steps_remaining: 3,
        after_move: AfterMove::FinishPower {
            is_greed_bonus: false,
        },
    });

    let next = apply_action(&prev, GameAction::StepMove { branch: None }).expect("hijack step");
    let expected_delta = next.players[0].score - prev.players[0].score;
    assert_ne!(
        expected_delta, 0,
        "commander score must change on card entry"
    );
    assert_eq!(
        next.players[1].score, prev.players[1].score,
        "victim score must stay unchanged"
    );

    let mut seq = 1u32;
    let events = lablife_rules::synthesize_turn_events(
        &prev,
        &next,
        GameAction::StepMove { branch: None },
        &["Commander".to_owned(), "Victim".to_owned()],
        &HashMap::new(),
        &mut seq,
    );
    let enter_ev = events
        .iter()
        .find(|e| e.kind == "enter-card")
        .expect("enter-card event emitted");
    assert_eq!(
        enter_ev.player_id, 0,
        "HijackScore event must attribute to commander (seat 0)"
    );
    assert_eq!(enter_ev.points_delta, Some(expected_delta));
    assert!(enter_ev.summary.contains("Commander"));
}

#[test]
fn disabled_powers_never_stash_side_hustle_or_trigger_luck_reshuffle_overdrive() {
    use lablife_rules::types::{EngineError, LuckMode, OverdriveMode, SideHustleMode};

    // 1. Disabled Luck / KnowHow / Greed must NOT be offered in ChoosePower, must be rejected
    //    if submitted directly, and must never enter ResolvePower or stash side_hustle_followup!
    for (power, sh_mode) in [
        (Power::Luck, SideHustleMode::LuckOnly),
        (Power::KnowHow, SideHustleMode::KnowHowOnly),
        (Power::Greed, SideHustleMode::GreedOnly),
    ] {
        let mut rs = RulesetConfig::canonical();
        rs.side_hustle_mode = sh_mode;
        rs.disabled_powers_mask = power.bit();
        let mut st = create_game("disabled-sh-guard", 2, 10, rs, None).expect("game");
        while !matches!(st.phase, GamePhase::Move(_)) {
            let act = get_legal_actions(&st, 1)[0];
            st = apply_action(&st, act).expect("setup");
        }
        // Pick a card carrying `(power, Power::Curiosity)` (Curiosity is always live on board).
        let target_cid = st
            .cards
            .iter()
            .find(|c| c.has_power(power) && c.has_power(Power::Curiosity))
            .expect("card with target power + Curiosity")
            .id;
        st.phase = GamePhase::ChoosePower {
            played_card_id: target_cid,
            is_greed_bonus: false,
            greed_depth: 0,
            luck_chain: None,
        };
        let legal = get_legal_actions(&st, 8);
        assert_eq!(
            legal,
            vec![GameAction::ChoosePower {
                power: Power::Curiosity
            }],
            "ChoosePower must omit disabled {power:?} and offer only enabled Curiosity"
        );
        let err = apply_action(&st, GameAction::ChoosePower { power })
            .expect_err("direct ChoosePower on disabled power must fail");
        assert_eq!(err, EngineError::IllegalTarget("power disabled"));
        assert_eq!(st.side_hustle_followup, None);
        assert_eq!(st.telemetry.side_hustle_triggers, 0);
        assert_eq!(validate_invariants(&st), Vec::<String>::new());
    }

    // 2. Disabled Luck must NOT be offered or trigger discard reshuffle / premature Overdrive win!
    let mut rs_od = RulesetConfig::canonical();
    rs_od.luck_mode = LuckMode::Draw3Keep3;
    rs_od.overdrive_mode = OverdriveMode::LowerTargetByTwo;
    rs_od.disabled_powers_mask = Power::Luck.bit();
    let mut st_od = create_game("disabled-luck-overdrive", 2, 10, rs_od, None).expect("game");
    while !matches!(st_od.phase, GamePhase::Move(_)) {
        let act = get_legal_actions(&st_od, 1)[0];
        st_od = apply_action(&st_od, act).expect("setup");
    }
    let luck_cid = st_od
        .cards
        .iter()
        .find(|c| c.has_power(Power::Luck))
        .expect("luck card")
        .id;
    let rest: Vec<_> = st_od.draw_pile.drain(1..).collect();
    st_od.discard_pile.extend(rest);
    st_od.players[0].score = 8;
    st_od.phase = GamePhase::ChoosePower {
        played_card_id: luck_cid,
        is_greed_bonus: false,
        greed_depth: 0,
        luck_chain: None,
    };
    let err = apply_action(&st_od, GameAction::ChoosePower { power: Power::Luck })
        .expect_err("choosing disabled Luck must be rejected");
    assert_eq!(err, EngineError::IllegalTarget("power disabled"));
    assert_eq!(st_od.telemetry.reshuffles, 0);

    // 3. Playing a card when ALL powers are disabled skips ChoosePower cleanly without deadlock!
    let mut rs_all_off = RulesetConfig::canonical();
    rs_all_off.disabled_powers_mask = u16::MAX;
    let mut st_off = create_game("all-powers-disabled", 2, 10, rs_all_off, None).expect("game");
    for _ in 0..40 {
        if matches!(st_off.phase, GamePhase::GameOver { .. }) {
            break;
        }
        let legal = get_legal_actions(&st_off, 16);
        assert!(!legal.is_empty(), "all-disabled ruleset must not deadlock");
        st_off = apply_action(&st_off, legal[0]).expect("apply legal action");
        assert_eq!(validate_invariants(&st_off), Vec::<String>::new());
    }
}

#[test]
fn stealth_no_revisit_finds_alternative_path_avoiding_split_card() {
    use lablife_rules::BoardMap;
    use lablife_rules::graph::get_stealth_shortcuts;
    use lablife_rules::types::CardDef;

    // Concrete diamond graph where short route S -> X -> C -> B visits split card X first,
    // blocking entry into X's separate Fork outer portal on edge 1, while longer route
    // S -> A1 -> A2 -> A3 -> A4 -> B avoids X and legally reaches (X, 1, Outer)!
    let cards = vec![
        // 1: S = (0,0) — Walls on edges 0 (NN->A1) and 2 (SE->X) plus bridging edge 1
        CardDef {
            id: 1,
            powers: [Power::Stealth, Power::Curiosity],
            tiles: [
                TileType::Wall,
                TileType::Wall,
                TileType::Wall,
                TileType::Fork,
                TileType::Fork,
                TileType::Fork,
            ],
        },
        // 2: X = (1,0) — Split card: white region on edges 5 (NW->S) & 0 (NN->C),
        //    and separate Fork outer portal on edge 1 (NE->B)!
        CardDef {
            id: 2,
            powers: [Power::Stealth, Power::Gusto],
            tiles: [
                TileType::Wall,
                TileType::Fork,
                TileType::Fork,
                TileType::Fork,
                TileType::Fork,
                TileType::Wall,
            ],
        },
        // 3: all-Wall connector card (used by C, A2, A4, B)
        CardDef {
            id: 3,
            powers: [Power::Stealth, Power::Faith],
            tiles: [TileType::Wall; 6],
        },
        // 4: A1 = (0,-1) — Wall on edges 3 (SS->S), 4, 5, 0 (NN->A2), Fork on edge 2 (SE->C)
        CardDef {
            id: 4,
            powers: [Power::Stealth, Power::Logic],
            tiles: [
                TileType::Wall,
                TileType::Fork,
                TileType::Fork,
                TileType::Wall,
                TileType::Wall,
                TileType::Wall,
            ],
        },
        // 5: A3 = (1,-2) — Wall on edges 5 (NW->A2), 0, 1, 2 (SE->A4), Fork on edge 3 (SS->C)
        CardDef {
            id: 5,
            powers: [Power::Stealth, Power::Brawn],
            tiles: [
                TileType::Wall,
                TileType::Wall,
                TileType::Wall,
                TileType::Fork,
                TileType::Fork,
                TileType::Wall,
            ],
        },
    ];

    let mut board = BoardMap::new();
    let s = HexCoord::new(0, 0);
    let x = HexCoord::new(1, 0);
    let c = HexCoord::new(1, -1);
    let b = HexCoord::new(2, -1);
    let a1 = HexCoord::new(0, -1);
    let a2 = HexCoord::new(0, -2);
    let a3 = HexCoord::new(1, -2);
    let a4 = HexCoord::new(2, -2);
    board.insert(s, PlacedCard::new(1, s, 0));
    board.insert(x, PlacedCard::new(2, x, 0));
    board.insert(c, PlacedCard::new(3, c, 0));
    board.insert(b, PlacedCard::new(3, b, 0));
    board.insert(a1, PlacedCard::new(4, a1, 0));
    board.insert(a2, PlacedCard::new(3, a2, 0));
    board.insert(a3, PlacedCard::new(5, a3, 0));
    board.insert(a4, PlacedCard::new(3, a4, 0));

    let start = TilePos {
        coord: s,
        world_edge: 2,
        portal: Portal::Outer,
    };
    let shortcuts = get_stealth_shortcuts(&board, &cards, start, false);
    let target_dest = TilePos {
        coord: x,
        world_edge: 1,
        portal: Portal::Outer,
    };
    let found = shortcuts
        .iter()
        .find(|sc| sc.dest == target_dest)
        .expect("no-revisit Stealth BFS must find X's Fork portal via X-avoiding path A1..A4->B");
    assert!(
        !found.entered_coords.contains(&s),
        "no-revisit Stealth must never revisit start card"
    );
    assert_eq!(
        found
            .entered_coords
            .iter()
            .filter(|&&coord| coord == x)
            .count(),
        1,
        "target card X must be entered only once at the end of the bypass path"
    );
}

#[test]
fn draw_exhausted_respects_limit_and_overdrive_abort_skips_power_usage_telemetry() {
    use lablife_rules::types::{
        DeckExhaustionMode, ExhaustionResume, LuckMode, OverdriveMode, PendingPowerContext,
        PowerSourceKey,
    };

    // 1. DrawExhausted must respect `limit == 1` even when Armageddon is available.
    let mut rs = RulesetConfig::canonical();
    rs.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOrArmageddon;
    let mut st = create_game("exhaust-limit", 2, 10, rs, None).expect("game");
    while !matches!(st.phase, GamePhase::Move(_)) {
        let act = get_legal_actions(&st, 1)[0];
        st = apply_action(&st, act).expect("setup");
    }
    let moved_card = st.draw_pile.remove(0);
    st.discard_pile.push(moved_card);
    st.phase = GamePhase::DrawExhausted {
        decider_player_id: 0,
        resume: ExhaustionResume::EndTurn,
    };
    assert_eq!(get_legal_actions(&st, 2).len(), 2);
    assert_eq!(get_legal_actions(&st, 1).len(), 1);
    assert_eq!(get_legal_actions(&st, 0).len(), 0);

    // 2. Overdrive win triggered inside ensure_draw_pile_for_luck during chained Faith->Luck
    //    must NOT increment Faith's power_usage or total_powers!
    let mut rs_od = RulesetConfig::canonical();
    rs_od.luck_mode = LuckMode::Draw3Keep3;
    rs_od.overdrive_mode = OverdriveMode::LowerTargetByTwo;
    let mut st_od = create_game("faith-luck-overdrive-telem", 2, 10, rs_od, None).expect("game");
    while !matches!(st_od.phase, GamePhase::Move(_)) {
        let act = get_legal_actions(&st_od, 1)[0];
        st_od = apply_action(&st_od, act).expect("setup");
    }
    // Give active seat 0 a Goal card with Luck, score = 8 (target - 2), 1 card in draw_pile + discard.
    let luck_goal = st_od
        .cards
        .iter()
        .find(|c| c.has_power(Power::Luck))
        .expect("luck card")
        .id;
    st_od.players[0].goal_card_id = Some(luck_goal);
    st_od.players[0].score = 8;
    let rest: Vec<_> = st_od.draw_pile.drain(1..).collect();
    st_od.discard_pile.extend(rest);
    let src = PowerSourceKey::Played(luck_goal);
    st_od.phase = GamePhase::ResolvePower {
        pending: PendingPowerContext {
            power: Power::Faith,
            source_key: src,
            chain_sources: vec![src],
            chain_powers_mask: Power::Faith.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };
    let usage_before = st_od.telemetry.power_usage[Power::Faith.index()];
    let total_before = st_od.telemetry.total_powers;
    let after = apply_action(&st_od, GameAction::PowerFaith { power: Power::Luck })
        .expect("faith->luck triggers overdrive win");
    assert!(matches!(after.phase, GamePhase::GameOver { .. }));
    assert_eq!(
        after.telemetry.power_usage[Power::Faith.index()],
        usage_before
    );
    assert_eq!(after.telemetry.total_powers, total_before);

    // 3. Saturating/checked arithmetic on radii and extreme scores never panics.
    assert_eq!(
        lablife_rules::hex::get_coords_within_radius(-5),
        Vec::<HexCoord>::new()
    );
    assert_eq!(
        lablife_rules::hex::get_coords_within_radius(110).len(),
        36_631
    );
}

#[test]
fn luck_discard_and_draw_fizzles_when_empty_draw_pile_cannot_draw() {
    use lablife_rules::types::{DeckExhaustionMode, LuckMode, PendingPowerContext, PowerSourceKey};

    let make_luck_state = |mode: DeckExhaustionMode, sudden_death: bool| {
        let mut rs = RulesetConfig::canonical();
        rs.luck_mode = LuckMode::DiscardAndDraw;
        rs.deck_exhaustion_mode = mode;
        let mut st = advance_past_setup(
            create_game("luck-dd-empty-draw", 2, 12, rs, None).expect("create_game"),
        );
        let drained = std::mem::take(&mut st.draw_pile);
        st.discard_pile.extend(drained);
        st.sudden_death = sudden_death;
        st.turn_moved = true;
        st.turn_played_card = true;
        let played = st.players[0].hand.remove(0);
        st.discard_pile.push(played);
        let src = PowerSourceKey::Played(played);
        st.phase = GamePhase::ResolvePower {
            pending: PendingPowerContext {
                power: Power::Luck,
                source_key: src,
                chain_sources: vec![src],
                chain_powers_mask: Power::Luck.bit(),
                greed_depth: 0,
            },
            is_greed_bonus: false,
        };
        st
    };

    // Modes where discarding hand on an empty draw pile cannot guarantee a draw must fizzle
    // and reject direct PowerLuck submissions so the active hand is never wiped for 0 draws.
    for (label, mode, sd) in [
        (
            "NoReshuffleDraw",
            DeckExhaustionMode::NoReshuffleDraw,
            false,
        ),
        (
            "SuddenDeath active",
            DeckExhaustionMode::ReshuffleThenSuddenDeath,
            true,
        ),
        (
            "SuddenDeathOnly",
            DeckExhaustionMode::SuddenDeathOnly,
            false,
        ),
        (
            "SuddenDeathOrArmageddon",
            DeckExhaustionMode::SuddenDeathOrArmageddon,
            false,
        ),
    ] {
        let st = make_luck_state(mode, sd);
        let hand_before = st.players[0].hand.clone();
        assert_eq!(hand_before.len(), 2, "{label}: expected 2 cards in hand");
        assert_eq!(
            get_legal_actions(&st, 16),
            vec![GameAction::PowerFizzle],
            "{label}: DiscardAndDraw must not offer PowerLuck when 0 cards can be drawn"
        );
        assert!(
            apply_action(&st, GameAction::PowerLuck).is_err(),
            "{label}: direct PowerLuck submission must be rejected"
        );
        let after_fizzle = apply_action(&st, GameAction::PowerFizzle).expect("fizzle succeeds");
        assert_eq!(
            after_fizzle.players[0].hand, hand_before,
            "{label}: fizzling Luck must preserve the player's entire hand"
        );
        assert_eq!(validate_invariants(&after_fizzle), Vec::<String>::new());
    }

    // Positive controls: ReshuffleDiscard / ReshuffleThenSuddenDeath (not in sudden death) and
    // ArmageddonOnly (when reclaimable cards exist) CAN draw and still offer PowerLuck.
    for mode in [
        DeckExhaustionMode::ReshuffleDiscard,
        DeckExhaustionMode::ReshuffleThenSuddenDeath,
        DeckExhaustionMode::ArmageddonOnly,
    ] {
        let st = make_luck_state(mode, false);
        assert_eq!(
            get_legal_actions(&st, 16),
            vec![GameAction::PowerLuck],
            "{mode:?}: DiscardAndDraw should offer PowerLuck when reshuffle/armageddon can draw"
        );
        let after = apply_action(&st, GameAction::PowerLuck).expect("PowerLuck succeeds");
        assert_eq!(after.players[0].hand.len(), 3);
        assert_eq!(validate_invariants(&after), Vec::<String>::new());
    }
}

#[test]
fn overdrive_turn_start_victory_and_last_lap_latch_for_command_no_win_on_other_turn() {
    use lablife_rules::types::{DeckExhaustionMode, OverdriveMode};

    let build_overdrive_handoff_state = |last_lap_finale: bool| {
        let mut rs = RulesetConfig::canonical();
        rs.overdrive_mode = OverdriveMode::LowerTargetByTwo;
        rs.deck_exhaustion_mode = DeckExhaustionMode::ReshuffleDiscard;
        rs.command_can_win_on_other_turn = false;
        rs.last_lap_finale = last_lap_finale;
        rs.optional_power = true;
        rs.dead_end_penalty = -1;
        rs.void_points = -1;

        let mut st = advance_past_setup(
            create_game("od-turn-start-win", 2, 9, rs, None).expect("create_game"),
        );
        // Seat 0 sits at 5/9; Seat 1 sits at 7/9 (meets lowered Overdrive target 7!).
        st.players[0].score = 5;
        st.players[1].score = 7;

        // Point Seat 1's explorer straight into a -1 Void hazard so any forced move before
        // checking turn-start victory would drop Seat 1 to 6 points.
        let mut void_pos = None;
        'find_void: for placed in st.board.values() {
            for edge in 0..6u8 {
                let t = lablife_rules::graph::get_world_tile_type(placed, &st.cards, edge);
                let n = lablife_rules::hex::neighbor_coord(placed.coord, edge);
                if t.has_outer_portal() && !st.board.contains_key(&n) {
                    void_pos = Some(TilePos {
                        coord: placed.coord,
                        world_edge: edge,
                        portal: Portal::Outer,
                    });
                    break 'find_void;
                }
            }
        }
        st.players[1].explorer = Some(ExplorerState {
            pos: void_pos.expect("outer portal facing void"),
            facing: Facing::Out,
        });

        // Drain draw_pile into discard_pile so Seat 0's end-of-turn draw triggers reshuffle + Overdrive.
        let drained = std::mem::take(&mut st.draw_pile);
        st.discard_pile.extend(drained);
        st.turn_moved = true;
        st.turn_played_card = true;
        let played = st.players[0].hand.remove(0);
        st.discard_pile.push(played);
        st.phase = GamePhase::ChoosePower {
            played_card_id: played,
            is_greed_bonus: false,
            greed_depth: 0,
            luck_chain: None,
        };
        st
    };

    // 1. Standard mode: Seat 1 wins immediately at the start of Seat 1's turn before moving into
    //    the -1 hazard, without double-counting completed turn telemetry or hand_turns_held.
    let st_normal = build_overdrive_handoff_state(false);
    let turns_before = st_normal.telemetry.total_player_turns;
    let held_before = st_normal.telemetry.hand_turns_held;
    let after_normal =
        apply_action(&st_normal, GameAction::DeclinePower).expect("decline triggers handoff");
    assert_eq!(after_normal.telemetry.reshuffles, 1);
    assert_eq!(after_normal.effective_target_points(), 7);
    assert_eq!(after_normal.players[1].score, 7);
    assert_eq!(
        after_normal.phase,
        GamePhase::GameOver {
            winner_ids: vec![1],
            reason: GameOverReason::TargetReached,
        }
    );
    assert_eq!(
        after_normal.telemetry.total_player_turns,
        turns_before + 1,
        "turn-start victory must not double-record completed turn telemetry"
    );
    assert_eq!(
        after_normal.telemetry.hand_turns_held, held_before,
        "turn-start victory must return before recording hand_turns_held for the unstarted turn"
    );
    assert_eq!(validate_invariants(&after_normal), Vec::<String>::new());

    // 2. Last Lap Finale: entering Seat 1's turn latches final_round_triggered cleanly instead
    //    of ending prematurely, allowing Seat 1 to complete the equal-turns final round.
    let st_ll = build_overdrive_handoff_state(true);
    let after_ll =
        apply_action(&st_ll, GameAction::DeclinePower).expect("decline triggers last-lap handoff");
    assert_eq!(after_ll.telemetry.reshuffles, 1);
    assert_eq!(after_ll.effective_target_points(), 7);
    assert_eq!(after_ll.active_player_index, 1);
    assert!(
        after_ll.final_round_triggered,
        "turn-start victory check must latch final_round_triggered under last_lap_finale"
    );
    assert!(
        !matches!(after_ll.phase, GamePhase::GameOver { .. }),
        "last_lap_finale must let Seat 1 play out the final round before ending"
    );
    assert_eq!(validate_invariants(&after_ll), Vec::<String>::new());
}

#[test]
fn create_game_validates_and_trims_seed() {
    let rs = RulesetConfig::canonical();
    assert!(create_game("", 2, 7, rs.clone(), None).is_err());
    assert!(create_game("   \t\n  ", 2, 7, rs.clone(), None).is_err());
    let oversized = "s".repeat(lablife_core::MAX_SEED_LEN + 1);
    assert!(create_game(&oversized, 2, 7, rs.clone(), None).is_err());

    let trimmed = create_game("seed-trim-parity", 2, 7, rs.clone(), None).expect("trimmed seed");
    let padded = create_game("  seed-trim-parity  ", 2, 7, rs, None).expect("padded seed");
    assert_eq!(padded.cards.as_ref(), trimmed.cards.as_ref());
    assert_eq!(padded.draw_pile, trimmed.draw_pile);
    assert_eq!(padded.players[0].hand, trimmed.players[0].hand);
}
