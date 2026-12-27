use lablife_core::{DeckGenerationConfig, Portal, TileType};
use lablife_rules::engine::{
    apply_action, create_game, get_legal_actions, validate_invariants,
};
use lablife_rules::graph::{card_exit_mask, is_valid_tile_pos};
use lablife_rules::hex::get_coords_within_radius;
use lablife_rules::types::{
    ActiveMoveContext, AfterMove, AvatarAbility, CommandMode, DeckExhaustionMode, DevianceMode,
    EngineError, ExhaustionResume, ExplorerState, Facing, GameAction, GameOverReason, GamePhase,
    GameState, GoalSwapMode, HexCoord, KnowHowMode, MarketMode, OverdriveMode, PendingPowerContext,
    PlacedCard, PlacementOverflowMode, Power, PowerSourceKey, RulesetConfig, SanctuaryMode,
    TilePos, TurnOrderMode, VoidBehavior, default_canonical_deck,
};
use lablife_rules::GameSession;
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
    assert!(saw_trim, "CycleHand in post-play Move must enter TrimHand before advancing turn");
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
    let mut state = create_game("invalid-edges", 2, 12, RulesetConfig::canonical(), None)
        .expect("create_game");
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
        assert!(apply_action(
            &state,
            GameAction::SetupExplorer {
                pos: bad_pos,
                facing: Facing::In,
            },
        )
        .is_err());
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
        assert!(apply_action(&s, GameAction::PowerLogic { coord: ca, rotation: bad_rot }).is_err());

        // Brawn
        let mut s = state.clone();
        s.phase = GamePhase::ResolvePower {
            pending: mk_pending(Power::Brawn),
            is_greed_bonus: false,
        };
        assert!(apply_action(
            &s,
            GameAction::PowerBrawn {
                from: ca,
                to: HexCoord::new(3, 0),
                rotation: bad_rot,
            },
        )
        .is_err());

        // Deviance
        let mut s = state.clone();
        s.phase = GamePhase::ResolvePower {
            pending: mk_pending(Power::Deviance),
            is_greed_bonus: false,
        };
        assert!(apply_action(
            &s,
            GameAction::PowerDeviance {
                coord_a: ca,
                coord_b: cb,
                rotation_a: bad_rot,
                rotation_b: 0,
            },
        )
        .is_err());
        assert!(apply_action(
            &s,
            GameAction::PowerDeviance {
                coord_a: ca,
                coord_b: cb,
                rotation_a: 0,
                rotation_b: bad_rot,
            },
        )
        .is_err());

        // Creativity
        let mut s = state.clone();
        let hcard = s.players[0].hand[0];
        s.phase = GamePhase::ResolvePower {
            pending: mk_pending(Power::Creativity),
            is_greed_bonus: false,
        };
        assert!(apply_action(
            &s,
            GameAction::PowerCreativity {
                hand_card_id: hcard,
                target: ca,
                rotation: bad_rot,
            },
        )
        .is_err());
    }
}

#[test]
fn sanctuary_perimeter_shield_blocks_skyscraper_play_card_and_brawn() {
    let mut rs = RulesetConfig::canonical();
    rs.board_radius_limit = Some(1); // 7 hexes total -> easy to fill completely for skyscraper mode
    rs.placement_overflow_mode = PlacementOverflowMode::Stack;
    rs.deviance_mode = DevianceMode::Sanctuary;
    rs.sanctuary_mode = SanctuaryMode::PerimeterOnly;

    let mut state = advance_past_setup(
        create_game("sanctuary-sky", 2, 18, rs, None).expect("create_game"),
    );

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
    assert!(lablife_rules::engine::is_coord_perimeter_shielded(&state, shielded_uninhabited));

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
    assert!(!lablife_rules::engine::is_coord_perimeter_shielded(&state, unshielded_from));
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
    let mut state = advance_past_setup(
        create_game("greed-open-market", 2, 18, rs, None).expect("create_game"),
    );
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
    state = apply_action(&state, GameAction::DraftMarketCard { card_id: Some(draft1) })
        .expect("draft 1st card");
    assert_eq!(
        state.phase,
        GamePhase::DraftMarket {
            resume: ExhaustionResume::GreedBonus { greed_depth: 1 },
        }
    );
    assert_eq!(validate_invariants(&state), Vec::<String>::new());

    let draft2 = state.market_cards[0];
    state = apply_action(&state, GameAction::DraftMarketCard { card_id: Some(draft2) })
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

    state = apply_action(&state, GameAction::DeclinePower).expect("decline triggers draw/reshuffle");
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
    assert_ne!(expected_delta, 0, "commander score must change on card entry");
    assert_eq!(next.players[1].score, prev.players[1].score, "victim score must stay unchanged");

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
    assert_eq!(enter_ev.player_id, 0, "HijackScore event must attribute to commander (seat 0)");
    assert_eq!(enter_ev.points_delta, Some(expected_delta));
    assert!(enter_ev.summary.contains("Commander"));
}
