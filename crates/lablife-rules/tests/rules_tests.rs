use lablife_core::{DeckGenerationConfig, DeckSpec, RoleCandidate, generate_deck, next_rng};
use lablife_rules::engine::{
    apply_action_mut, create_game, get_legal_actions, validate_invariants,
};
use lablife_rules::hex::{
    ALL_EDGES, get_coords_within_radius, get_playmat_rim_exit, hex_distance, neighbor_coord,
};
use lablife_rules::types::{BoardModifyScope, GamePhase, TurnOrderMode};
use lablife_rules::{HexCoord, Power, RulesetConfig, default_canonical_deck, resolve_deck_cards};
use std::collections::HashSet;

#[test]
fn power_specs_cover_all_16_powers_with_round_trip_ids() {
    let specs = Power::all_specs();
    assert_eq!(specs.len(), 16);
    for (p, spec) in Power::ALL.iter().zip(specs.iter()) {
        assert_eq!(Power::from_id(spec.id), Some(*p));
        assert_ne!(spec.blurb, "");
        assert_ne!(spec.description, "");
    }
    assert_eq!(Power::from_id("unknown-power"), None);
}

#[test]
fn resolve_deck_cards_supports_12_power_subset_and_rejects_unknown_power() {
    let subset: Vec<String> = Power::ALL
        .iter()
        .take(12)
        .map(|p| p.id().to_string())
        .collect();
    let mut pool = Vec::new();
    for i in 0..subset.len() {
        for j in (i + 1)..subset.len() {
            pool.push(RoleCandidate {
                id: format!("r-{i}-{j}"),
                powers: [subset[i].clone(), subset[j].clone()],
                name: format!("role {i}-{j}"),
                canon: true,
            });
        }
    }
    let deck = generate_deck(&DeckSpec {
        seed: "rules-subset-12".to_string(),
        powers: subset,
        role_pool: pool,
        config: DeckGenerationConfig::default(),
    })
    .expect("valid 12-power deck");
    assert_eq!(deck.cards.len(), 66);

    let cards = resolve_deck_cards(&deck).expect("12-power subset resolves cleanly");
    assert_eq!(cards.len(), 66);
    let state = create_game(
        "rules-subset-12",
        3,
        7,
        RulesetConfig::canonical(),
        Some(cards),
    )
    .expect("create_game succeeds");
    assert_eq!(state.cards.len(), 66);
    assert_eq!(validate_invariants(&state), Vec::<String>::new());

    // Unknown power fails fast!
    let bad_deck = generate_deck(&DeckSpec {
        seed: "bad".to_string(),
        powers: vec!["brawn".to_string(), "telepathy".to_string()],
        role_pool: vec![RoleCandidate {
            id: "r1".to_string(),
            powers: ["brawn".to_string(), "telepathy".to_string()],
            name: "mind lifter".to_string(),
            canon: true,
        }],
        config: DeckGenerationConfig::default(),
    })
    .expect("bad deck generates");
    let err = resolve_deck_cards(&bad_deck).expect_err("unknown power should fail");
    assert!(
        err.to_string().contains("telepathy"),
        "expected unknown power error, got: {err}"
    );
}

#[test]
fn canonical_deck_and_infinite_playmat_geometry() {
    let (cards, delta) = default_canonical_deck("parity-seed-1", DeckGenerationConfig::default())
        .expect("canonical deck");
    assert_eq!(cards.len(), 120);
    assert!(delta <= 1.0, "expected delta <= 1.0, got {delta}");

    let radius = 3;
    let mut loop_out_coords = HashSet::new();
    let mut void_exits = 0usize;

    for coord in get_coords_within_radius(radius) {
        if hex_distance(HexCoord::ORIGIN, coord) != radius {
            continue;
        }
        for edge in ALL_EDGES {
            let out = neighbor_coord(coord, edge);
            if hex_distance(HexCoord::ORIGIN, out) <= radius {
                continue;
            }
            if let Some(exit) = get_playmat_rim_exit(coord, edge, radius) {
                loop_out_coords.insert(exit.out_coord);
            } else {
                void_exits += 1;
            }
        }
    }

    assert_eq!(loop_out_coords.len(), 18, "expected 18 side loops");
    assert_eq!(void_exits, 6, "expected 6 open corner voids");
}

#[test]
fn extended_ruleset_variants_preserve_all_invariants() {
    let variants: Vec<(&str, RulesetConfig)> = vec![
        ("play-then-move", {
            let mut r = RulesetConfig::canonical();
            r.turn_order_mode = TurnOrderMode::PlayThenMove;
            r
        }),
        ("choice-per-turn", {
            let mut r = RulesetConfig::canonical();
            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            r
        }),
        ("adjacent-modify-and-place", {
            let mut r = RulesetConfig::canonical();
            r.board_modify_scope = BoardModifyScope::AdjacentToAnyPlayer;
            r.placement_scope = BoardModifyScope::AdjacentToAnyPlayer;
            r
        }),
        ("adjacent-self-modify", {
            let mut r = RulesetConfig::canonical();
            r.board_modify_scope = BoardModifyScope::AdjacentToSelf;
            r
        }),
        ("avatar-single-power-abilities", {
            let mut r = RulesetConfig::canonical();
            r.avatar_single_power_goal = true;
            r.avatar_ability_charges = 2;
            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            r.sabotage_cooldown_turns = 1;
            r.void_points = -1;
            r.luck_draw_count = 4;
            r
        }),
    ];

    for (name, rs) in variants {
        let mut state =
            create_game(&format!("var-{name}"), 4, 7, rs, None).expect("create_game succeeds");
        let mut rng = 0x1234_5678u32;
        let mut steps = 0usize;
        while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 600 {
            let legal = get_legal_actions(&state, 200);
            assert!(
                !legal.is_empty(),
                "variant {name} hit 0 legal actions at step {steps} in {:?}",
                state.phase
            );
            let (ns, r) = next_rng(rng);
            rng = ns;
            let idx = (r * (legal.len() as f64)).floor() as usize;
            let act = legal[idx.min(legal.len() - 1)];
            apply_action_mut(&mut state, act)
                .unwrap_or_else(|e| panic!("variant {name} rejected legal action {act:?}: {e:?}"));
            let inv = validate_invariants(&state);
            assert!(
                inv.is_empty(),
                "variant {name} invariant violation at step {steps}: {inv:?}"
            );
            steps += 1;
        }
    }
}

#[test]
fn playmat_rim_modes_and_overdrive_behave_cleanly() {
    use lablife_rules::hex::get_playmat_rim_exit_with_spec;
    use lablife_rules::types::{OverdriveMode, PlaymatRimMode, PlaymatSpec};
    use std::collections::BTreeSet;

    let coords = get_coords_within_radius(3);
    for (mode, expected_loops) in [
        (PlaymatRimMode::Full18Loops, 18usize),
        (PlaymatRimMode::Half9Loops, 9usize),
        (PlaymatRimMode::SixLoops, 6usize),
    ] {
        let spec = PlaymatSpec {
            radius: 3,
            rim_mode: mode,
        };
        let mut unique_outs = BTreeSet::new();
        for &c in &coords {
            for e in ALL_EDGES {
                if let Some(ex) = get_playmat_rim_exit_with_spec(c, e, spec) {
                    unique_outs.insert((ex.out_coord.q, ex.out_coord.r));
                    // Bidirectional symmetry check!
                    let back =
                        get_playmat_rim_exit_with_spec(ex.target_coord, ex.target_edge, spec)
                            .expect("rim loop must be bidirectional");
                    assert_eq!(back.target_coord, c);
                    assert_eq!(back.target_edge, e);
                }
            }
        }
        assert_eq!(
            unique_outs.len(),
            expected_loops,
            "rim mode {mode:?} expected {expected_loops} unique loops, got {}",
            unique_outs.len()
        );
    }

    // Overdrive activation checks
    let mut rs = RulesetConfig::canonical();
    rs.overdrive_mode = OverdriveMode::BonusMatchPoint;
    let mut st = create_game("od-test", 2, 9, rs, None).expect("create_game");
    assert!(!st.is_overdrive_active());
    assert_eq!(st.effective_match_points(), 2);
    st.telemetry.reshuffles = 1;
    assert!(st.is_overdrive_active());
    assert_eq!(st.effective_match_points(), 3);

    let mut rs2 = RulesetConfig::canonical();
    rs2.overdrive_mode = OverdriveMode::LowerTargetByTwo;
    let mut st2 = create_game("od-test-2", 2, 9, rs2, None).expect("create_game");
    assert_eq!(st2.effective_target_points(), 9);
    st2.telemetry.reshuffles = 1;
    assert_eq!(st2.effective_target_points(), 7);
}

#[test]
fn v6_sanctuary_modes_and_know_how_3_card_cap_preserve_all_invariants() {
    use lablife_rules::{
        CommandMode, DevianceMode, HazardMoveMode, KnowHowMode, LuckMode, SanctuaryMode,
        VoidBehavior,
    };

    let cases: Vec<(&str, RulesetConfig)> = vec![
        ("sanc-self-or-perim", {
            let mut r = RulesetConfig::canonical();
            r.deviance_mode = DevianceMode::Sanctuary;
            r.sanctuary_mode = SanctuaryMode::SelfOrPerimeter;
            r.match_points = 3;
            r
        }),
        ("sanc-self-and-perim", {
            let mut r = RulesetConfig::canonical();
            r.know_how_mode = KnowHowMode::Sanctuary;
            r.sanctuary_mode = SanctuaryMode::SelfAndPerimeter;
            r.match_points = 3;
            r
        }),
        ("sanc-perim-inhabitants", {
            let mut r = RulesetConfig::canonical();
            r.know_how_mode = KnowHowMode::Sanctuary;
            r.sanctuary_mode = SanctuaryMode::PerimeterAndInhabitants;
            r.match_points = 3;
            r
        }),
        ("sanc-self-only", {
            let mut r = RulesetConfig::canonical();
            r.deviance_mode = DevianceMode::Sanctuary;
            r.sanctuary_mode = SanctuaryMode::SelfOnly;
            r.match_points = 3;
            r
        }),
        ("sanc-perim-only", {
            let mut r = RulesetConfig::canonical();
            r.deviance_mode = DevianceMode::Sanctuary;
            r.sanctuary_mode = SanctuaryMode::PerimeterOnly;
            r.match_points = 3;
            r
        }),
        ("kh-remove-draw-keep3", {
            let mut r = RulesetConfig::canonical();
            r.know_how_mode = KnowHowMode::RemoveAndDraw;
            r.luck_mode = LuckMode::Draw2Keep3;
            r
        }),
        ("luck-draw2-keep3", {
            let mut r = RulesetConfig::canonical();
            r.luck_mode = LuckMode::Draw2Keep3;
            r
        }),
        ("luck-draw3-keep3-play-then-move", {
            let mut r = RulesetConfig::canonical();
            r.turn_order_mode = TurnOrderMode::PlayThenMove;
            r.luck_mode = LuckMode::Draw3Keep3;
            r.match_points = 3;
            r.mismatch_points = 0;
            r.dead_end_penalty = -1;
            r.void_points = -1;
            r.void_behavior = VoidBehavior::OptionalSwap;
            r.hazard_move_mode = HazardMoveMode::Ricochet;
            r
        }),
        ("void-optional-ricochet-full", {
            let mut r = RulesetConfig::canonical();
            r.match_points = 3;
            r.mismatch_points = -1;
            r.dead_end_penalty = -1;
            r.void_points = -1;
            r.void_behavior = VoidBehavior::OptionalSwap;
            r.hazard_move_mode = HazardMoveMode::Ricochet;
            r.board_modify_scope = BoardModifyScope::AdjacentToAnyPlayer;
            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            r.deviance_mode = DevianceMode::Sanctuary;
            r.sanctuary_mode = SanctuaryMode::PerimeterAndInhabitants;
            r.know_how_mode = KnowHowMode::RemoveAndDraw;
            r.luck_mode = LuckMode::Draw2Keep3;
            r.command_mode = CommandMode::PositionalOnly;
            r.command_steps = 3;
            r
        }),
    ];

    for (name, rs) in cases {
        let mut state =
            create_game(&format!("v6-{name}"), 4, 11, rs, None).expect("create_game succeeds");
        let mut rng = 0xBEEF_CAFEu32;
        let mut steps = 0usize;
        while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 700 {
            let legal = get_legal_actions(&state, 200);
            assert!(
                !legal.is_empty(),
                "{name} hit 0 legal actions at step {steps}"
            );
            let (ns, r) = next_rng(rng);
            rng = ns;
            let idx = (r * (legal.len() as f64)).floor() as usize;
            let act = legal[idx.min(legal.len() - 1)];
            apply_action_mut(&mut state, act)
                .unwrap_or_else(|e| panic!("{name} rejected legal action {act:?}: {e:?}"));
            let inv = validate_invariants(&state);
            assert!(
                inv.is_empty(),
                "{name} invariant violation at step {steps}: {inv:?}"
            );
            // Verify EVERY ruleset strictly respects the universal 3-card hand cap once setup completes!
            if state.turn > 0
                && !matches!(
                    state.phase,
                    GamePhase::TrimHand { .. }
                        | GamePhase::ResolvePower { .. }
                        | GamePhase::PlayCard {
                            is_greed_bonus: true,
                            ..
                        }
                )
            {
                for p in &state.players {
                    assert!(
                        p.hand.len() <= 3,
                        "{name} exceeded 3-card hand cap at turn {} phase {:?}: hand.len()={}",
                        state.turn,
                        state.phase,
                        p.hand.len()
                    );
                }
            }
            steps += 1;
        }
    }
}

#[test]
fn luck_discard_and_draw_respects_three_card_hand_cap() {
    use lablife_rules::types::{
        GameAction, GamePhase, KnowHowMode, LuckMode, PendingPowerContext, Power, PowerSourceKey,
        TurnOrderMode,
    };

    for turn_order in [TurnOrderMode::MoveThenPlay, TurnOrderMode::ChoicePerTurn] {
        let mut rs = RulesetConfig::canonical();
        rs.turn_order_mode = turn_order;
        rs.luck_mode = LuckMode::DiscardAndDraw;
        rs.know_how_mode = KnowHowMode::RemoveOnly;
        let mut state = create_game("luck-cap-test", 2, 11, rs, None).expect("create_game");
        // Complete real setup phases cleanly so every card/explorer invariant holds.
        while state.turn == 0 {
            let legal = get_legal_actions(&state, 64);
            apply_action_mut(&mut state, legal[0]).expect("setup action succeeds");
        }
        assert_eq!(state.players[0].hand.len(), 3);
        let active = state.active_player_index as usize;
        state.turn_moved = true;
        let played = state.players[active].hand.pop().expect("active hand card");
        state.discard_pile.push(played);
        assert_eq!(state.players[active].hand.len(), 2);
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
        apply_action_mut(&mut state, GameAction::PowerLuck).expect("PowerLuck succeeds");
        assert_eq!(
            state.players[active].hand.len(),
            3,
            "Luck (DiscardAndDraw) under {turn_order:?} must leave exactly 3 cards, not 4"
        );
        let inv = validate_invariants(&state);
        assert!(inv.is_empty(), "invariants violated: {inv:?}");
    }
}

#[test]
fn max_depth_chain_mode_with_none_never_overflows_and_choose_power_keeps_both_choices() {
    use lablife_rules::types::PowerChainMode;

    let mut rs = RulesetConfig::canonical();
    rs.power_chain_mode = PowerChainMode::MaxDepth;
    rs.max_chain_depth = None;
    let mut state = create_game("maxdepth-none", 2, 11, rs, None).expect("create_game");
    let mut rng = 0x1234_5678u32;
    let mut saw_choose_power = false;
    for _ in 0..400 {
        if matches!(state.phase, GamePhase::GameOver { .. }) {
            break;
        }
        let legal = get_legal_actions(&state, 200);
        assert!(!legal.is_empty(), "expected at least one legal action");
        if matches!(state.phase, GamePhase::ChoosePower { .. }) {
            saw_choose_power = true;
            assert_eq!(
                legal.len(),
                2,
                "ChoosePower must preserve both printed powers so players are never forced into self-harming live powers"
            );
        }
        let (ns, r) = next_rng(rng);
        rng = ns;
        let idx = ((r * (legal.len() as f64)).floor() as usize).min(legal.len() - 1);
        apply_action_mut(&mut state, legal[idx]).expect("legal action succeeds");
    }
    assert!(saw_choose_power, "expected to exercise ChoosePower");
}

#[test]
fn ricochet_walls_stop_void_bounces_dead_ends_and_stops_on_void() {
    use lablife_rules::types::{
        ActiveMoveContext, AfterMove, ExplorerState, Facing, GameAction, HazardMoveMode,
        PlacedCard, Portal, TilePos, VoidBehavior,
    };

    let mut rs = RulesetConfig::canonical();
    rs.hazard_move_mode = HazardMoveMode::RicochetWallsStopVoid;
    rs.void_behavior = VoidBehavior::ReplaceGoal;
    let mut state = create_game("rwsv-test", 2, 11, rs, None).expect("create_game");

    // Build a valid post-setup state: assign goals & 3-card hands cleanly, and place 2 cards
    // so edge 3 of card_b at (0, -1) connects/hits Wall on edge 0 of card_a at ORIGIN!
    let card_a = state
        .draw_pile
        .iter()
        .copied()
        .find(|&cid| {
            let c = state.card(cid);
            c.tiles[0] == lablife_core::TileType::Wall && c.tiles[3] != lablife_core::TileType::Wall
        })
        .expect("draw pile contains card with Wall on edge 0 and open tile on edge 3");
    state.draw_pile.retain(|&c| c != card_a);
    let card_b = state
        .draw_pile
        .iter()
        .copied()
        .find(|&cid| state.card(cid).tiles[3].has_outer_portal())
        .expect("draw pile contains card with outer portal on edge 3");
    state.draw_pile.retain(|&c| c != card_b);

    for p in &mut state.players {
        let g = p.hand.pop().expect("initial hand card for goal");
        p.goal_card_id = Some(g);
        let d = p.hand.pop().expect("initial hand card for discard");
        state.discard_pile.push(d);
    }

    // Place card_a at ORIGIN (edge 0 is Wall, edge 3 is open -> Void) and card_b at neighbor(ORIGIN, 0)
    // so card_b's edge 3 faces card_a's edge 0 (Wall) -> legal DeadEnd step!
    let north = lablife_rules::hex::neighbor_coord(HexCoord::ORIGIN, 0);
    state.board.clear();
    state.board.insert(
        HexCoord::ORIGIN,
        PlacedCard::new(card_a, HexCoord::ORIGIN, 0),
    );
    state.board.insert(north, PlacedCard::new(card_b, north, 0));

    // 1) DeadEnd step: standing on card_b edge 3 facing Out toward card_a's Wall on edge 0 must ricochet!
    state.players[0].explorer = Some(ExplorerState {
        pos: TilePos {
            coord: north,
            world_edge: 3,
            portal: Portal::Outer,
        },
        facing: Facing::Out,
    });
    state.players[1].explorer = Some(ExplorerState {
        pos: TilePos {
            coord: HexCoord::ORIGIN,
            world_edge: 3,
            portal: Portal::Outer,
        },
        facing: Facing::In,
    });
    state.phase = GamePhase::Move(ActiveMoveContext {
        target_player_id: 0,
        controller_player_id: 0,
        steps_remaining: 4,
        after_move: AfterMove::EndTurn,
    });
    apply_action_mut(&mut state, GameAction::StepMove { branch: None }).expect("deadend step");
    let GamePhase::Move(mv) = &state.phase else {
        panic!(
            "expected Move phase after DeadEnd ricochet, got {:?}",
            state.phase
        );
    };
    assert_eq!(
        mv.steps_remaining, 3,
        "DeadEnd must ricochet and continue remaining steps"
    );
    assert_eq!(
        state.players[0].explorer.expect("explorer").facing,
        Facing::In
    );

    // 2) Void step: facing Out on card_a edge 3 into empty neighbor must STOP immediately (end Move phase -> EndTurn)
    state.players[0].explorer = Some(ExplorerState {
        pos: TilePos {
            coord: HexCoord::ORIGIN,
            world_edge: 3,
            portal: Portal::Outer,
        },
        facing: Facing::Out,
    });
    state.phase = GamePhase::Move(ActiveMoveContext {
        target_player_id: 0,
        controller_player_id: 0,
        steps_remaining: 4,
        after_move: AfterMove::EndTurn,
    });
    apply_action_mut(&mut state, GameAction::StepMove { branch: None }).expect("void step");
    assert_eq!(
        state.active_player_index, 1,
        "Void must stop movement and advance turn under RicochetWallsStopVoid, got phase={:?}",
        state.phase
    );
    assert_eq!(
        state.players[0].explorer.expect("explorer").facing,
        Facing::In
    );
}

#[test]
fn board_map_matches_btreemap_oracle_and_compact_placed_card() {
    use lablife_rules::{BoardMap, HexCoord, PlacedCard};
    use std::collections::BTreeMap;

    assert_eq!(
        std::mem::size_of::<PlacedCard>(),
        16,
        "PlacedCard must remain compact 16 bytes on 64-bit"
    );

    let mut bm = BoardMap::new();
    let mut oracle: BTreeMap<HexCoord, PlacedCard> = BTreeMap::new();
    let mut rng = 0x517C_C1B7u32;

    for step in 0..800u32 {
        let (ns1, r1) = lablife_core::next_rng(rng);
        let (ns2, r2) = lablife_core::next_rng(ns1);
        let (ns3, r3) = lablife_core::next_rng(ns2);
        rng = ns3;

        // Mix in-grid (-12..12) and out-of-grid (-20..20) coords
        let q = ((r1 * 40.0) as i16) - 20;
        let r = ((r2 * 40.0) as i16) - 20;
        let c = HexCoord::new(q, r);
        let cid = ((step % 120) + 1) as u16;
        let rot = (step % 6) as u8;

        if r3 < 0.65 {
            let mut card = PlacedCard::new(cid, c, rot);
            if step % 17 == 0 {
                card.push_under_front(((step + 5) % 120 + 1) as u16);
            }
            assert_eq!(bm.insert(c, card.clone()), oracle.insert(c, card));
        } else if r3 < 0.9 {
            assert_eq!(bm.remove(&c), oracle.remove(&c));
        } else {
            if let Some(p) = bm.get_mut(&c) {
                p.rotation = rot;
            }
            if let Some(p) = oracle.get_mut(&c) {
                p.rotation = rot;
            }
        }

        assert_eq!(bm.len(), oracle.len());
        assert_eq!(bm.get(&c), oracle.get(&c));
        assert_eq!(bm.contains_key(&c), oracle.contains_key(&c));
        if step % 25 == 0 {
            let bm_keys: Vec<HexCoord> = bm.keys().copied().collect();
            let or_keys: Vec<HexCoord> = oracle.keys().copied().collect();
            assert_eq!(
                bm_keys, or_keys,
                "iteration order must match BTreeMap exactly"
            );
            let bm_vals: Vec<&PlacedCard> = bm.values().collect();
            let or_vals: Vec<&PlacedCard> = oracle.values().collect();
            assert_eq!(bm_vals, or_vals);
        }
    }

    bm.clear();
    oracle.clear();
    assert!(bm.is_empty());
    assert_eq!(bm.len(), oracle.len());
}

#[test]
fn multi_ruleset_fuzz_preserves_all_invariants_and_rejects_disabled_powers() {
    use lablife_rules::types::{
        BoardModifyScope, CommandMode, DevianceMode, HazardMoveMode, KnowHowMode, LuckMode,
        PlaymatRimMode, Power, RulesetConfig, SanctuaryMode, TurnOrderMode, VoidBehavior,
    };

    let lucks = [
        LuckMode::DiscardAndDraw,
        LuckMode::Draw2Keep3,
        LuckMode::Draw3Keep3,
    ];
    let sanc_modes = [
        SanctuaryMode::PerimeterOnly,
        SanctuaryMode::PerimeterAndInhabitants,
        SanctuaryMode::SelfAndPerimeter,
        SanctuaryMode::SelfOnly,
    ];
    let hazard_moves = [
        HazardMoveMode::StopOnHazard,
        HazardMoveMode::RicochetWallsStopVoid,
        HazardMoveMode::Ricochet,
    ];

    let mut rng = 0x9E37_79B9u32;
    for case in 0..24usize {
        let mut rs = RulesetConfig::canonical();
        rs.match_points = 3;
        rs.mismatch_points = 0;
        rs.dead_end_penalty = -1;
        rs.void_points = -1;
        rs.board_modify_scope = BoardModifyScope::AnyBoard;
        rs.turn_order_mode = match case % 3 {
            0 | 1 => TurnOrderMode::ChoicePerTurn,
            _ => TurnOrderMode::PlayThenMove,
        };
        rs.void_behavior = if case % 2 == 0 {
            VoidBehavior::OptionalSwap
        } else {
            VoidBehavior::ReplaceGoal
        };
        rs.hazard_move_mode = hazard_moves[case % hazard_moves.len()];
        rs.luck_mode = lucks[case % lucks.len()];
        match case % 5 {
            0 => {
                rs.know_how_mode = KnowHowMode::RemoveOnly;
            }
            1 => {
                rs.know_how_mode = KnowHowMode::RemoveAndDraw;
            }
            2 => {
                rs.know_how_mode = KnowHowMode::Sanctuary;
                rs.sanctuary_mode = sanc_modes[case % sanc_modes.len()];
            }
            3 => {
                rs.deviance_mode = DevianceMode::Sanctuary;
                rs.know_how_mode = KnowHowMode::RemoveOnly;
                rs.sanctuary_mode = sanc_modes[case % sanc_modes.len()];
            }
            _ => {
                rs.deviance_mode = DevianceMode::Sanctuary;
                rs.know_how_mode = KnowHowMode::RemoveAndDraw;
                rs.sanctuary_mode = sanc_modes[case % sanc_modes.len()];
            }
        }
        match case % 3 {
            0 => {
                rs.command_mode = CommandMode::HijackScore;
                rs.command_steps = 3;
            }
            1 => {
                rs.command_mode = CommandMode::PositionalOnly;
                rs.command_steps = 5;
            }
            _ => {
                rs.command_steps = 5;
            }
        }
        if case % 4 == 3 {
            rs.infinite_playmat = true;
            rs.board_radius_limit = Some(lablife_rules::hex::INFINITE_PLAYMAT_RADIUS);
            rs.playmat_rim_mode = PlaymatRimMode::Half9Loops;
        }
        let players = 2 + (case % 5);
        let target = match players {
            2 => 14,
            3 => 12,
            _ => 10,
        };
        let mut state = create_game(&format!("fuzz-v9-{case}"), players, target, rs, None)
            .expect("valid fuzz config");
        for _step in 0..180 {
            if matches!(state.phase, GamePhase::GameOver { .. }) {
                break;
            }
            let legal = get_legal_actions(&state, 64);
            assert!(
                !legal.is_empty(),
                "case {case} deadlocked in {:?}",
                state.phase
            );
            let (ns, r) = lablife_core::next_rng(rng);
            rng = ns;
            let idx = ((r * (legal.len() as f64)).floor() as usize).min(legal.len() - 1);
            let act = legal[idx];
            apply_action_mut(&mut state, act)
                .unwrap_or_else(|e| panic!("case {case} legal action {act:?} failed: {e:?}"));
            let violations = validate_invariants(&state);
            assert!(
                violations.is_empty(),
                "case {case} invariant violation: {violations:?}",
            );
        }
    }

    // Verify disabled powers cannot be executed directly via apply_action
    let mut rs_dis = RulesetConfig::canonical();
    rs_dis.disabled_powers_mask = Power::Gusto.bit();
    let mut st = create_game("disabled-power-check", 2, 7, rs_dis, None).expect("valid config");
    for _ in 0..8 {
        let legal = get_legal_actions(&st, 8);
        apply_action_mut(&mut st, legal[0]).expect("apply legal action");
    }
    st.phase = GamePhase::ResolvePower {
        pending: lablife_rules::types::PendingPowerContext {
            power: Power::Gusto,
            source_key: lablife_rules::types::PowerSourceKey::Played(1),
            chain_sources: vec![lablife_rules::types::PowerSourceKey::Played(1)],
            chain_powers_mask: Power::Gusto.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };
    assert!(
        apply_action_mut(&mut st, lablife_rules::GameAction::PowerGusto).is_err(),
        "disabled power must be rejected even if called directly"
    );
}

#[test]
fn v10_new_rules_invariants_and_semantics() {
    use lablife_rules::types::{
        CommandMode, FreshHexMode, GameAction, GamePhase, GoalSwapMode, LuckMode,
        PendingPowerContext, Power, PowerSourceKey, RulesetConfig, TurnOrderMode, VoidBehavior,
    };

    // 1. Fuzz all 5 new v10 rules together + FreshHex/GoalSwap across 2P..6P for 120-card & state invariants!
    let mut rs = RulesetConfig::canonical();
    rs.match_points = 3;
    rs.mismatch_points = 0;
    rs.dead_end_penalty = -1;
    rs.void_points = -1;
    rs.turn_order_mode = TurnOrderMode::PlayThenMove;
    rs.command_mode = CommandMode::HijackScore;
    rs.command_steps = 3;
    rs.luck_mode = LuckMode::TopDeckPower;
    rs.optional_power = true;
    rs.void_behavior = VoidBehavior::OptionalSwap;
    rs.fresh_hex_mode = FreshHexMode::OncePerTurn;
    rs.goal_swap_mode = GoalSwapMode::Draw2Pick1;

    let mut saw_decline = false;
    let mut saw_scoring_turns = false;
    let mut saw_luck_flip = false;
    for (ci, players) in [2usize, 3, 4, 5, 6].into_iter().enumerate() {
        let mut state = create_game(&format!("v10-fuzz-{ci}"), players, 20, rs.clone(), None)
            .expect("valid v10 config");
        let mut rng = lablife_rules::hash_seed(&format!("v10-rng-{ci}"));
        for _ in 0..450 {
            if matches!(state.phase, GamePhase::GameOver { .. }) {
                break;
            }
            if matches!(
                state.phase,
                GamePhase::ChoosePower {
                    luck_chain: Some(_),
                    ..
                }
            ) {
                saw_luck_flip = true;
            }
            let legal = get_legal_actions(&state, 64);
            assert!(!legal.is_empty(), "legal actions must be non-empty");
            let (next_r, u) = lablife_rules::next_rng(rng);
            rng = next_r;
            let act = legal[((u * (legal.len() as f64)).floor() as usize).min(legal.len() - 1)];
            if matches!(act, GameAction::DeclinePower) {
                saw_decline = true;
            }
            apply_action_mut(&mut state, act)
                .unwrap_or_else(|e| panic!("v10 fuzz action {act:?} failed: {e:?}"));
            let violations = validate_invariants(&state);
            assert!(
                violations.is_empty(),
                "v10 fuzz invariant violation after {act:?}: {violations:?}"
            );
        }
        if state.telemetry.scoring_turns > 0 {
            saw_scoring_turns = true;
        }
    }
    assert!(saw_decline, "optional_power must offer DeclinePower");
    assert!(saw_scoring_turns, "scoring_turns telemetry must increment");
    assert!(
        saw_luck_flip,
        "TopDeckPower must transition into ChoosePower with luck_chain"
    );

    // 2. Verify TopDeckPower cannot infinitely loop when flipping another Luck card!
    let mut st = create_game("v10-luck-loop", 2, 18, rs.clone(), None).expect("valid config");
    for _ in 0..8 {
        let legal = get_legal_actions(&st, 8);
        apply_action_mut(&mut st, legal[0]).expect("setup");
    }
    let luck_card_pos = st
        .draw_pile
        .iter()
        .position(|&cid| st.card(cid).has_power(Power::Luck))
        .expect("a Luck card exists in draw_pile");
    let top_luck = st.draw_pile.remove(luck_card_pos);
    st.draw_pile.insert(0, top_luck);
    let src = PowerSourceKey::Played(1);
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
    apply_action_mut(&mut st, GameAction::PowerLuck).expect("top-deck luck fires");
    assert!(
        st.discard_pile.contains(&top_luck),
        "flipped top card must be in discard_pile immediately"
    );
    if let GamePhase::ChoosePower { .. } = st.phase {
        let legal = get_legal_actions(&st, 8);
        assert!(
            !legal
                .iter()
                .any(|a| matches!(a, GameAction::ChoosePower { power: Power::Luck })),
            "flipped card must NOT offer Power::Luck again under NoRepeatPower"
        );
    }
    assert_eq!(validate_invariants(&st), Vec::<String>::new());

    // 3. Verify Philosophy stays strictly hand-to-Goal even when Crossroads3 is enabled!
    let mut rs_cr = rs.clone();
    rs_cr.goal_swap_mode = GoalSwapMode::Crossroads3;
    let mut st_cr = create_game("v10-phil-hand-only", 2, 18, rs_cr, None).expect("valid config");
    for _ in 0..8 {
        let legal = get_legal_actions(&st_cr, 8);
        apply_action_mut(&mut st_cr, legal[0]).expect("setup");
    }
    let cr_card = st_cr.crossroads_cards[0];
    let p_src = PowerSourceKey::Played(1);
    st_cr.phase = GamePhase::ResolvePower {
        pending: PendingPowerContext {
            power: Power::Philosophy,
            source_key: p_src,
            chain_sources: vec![p_src],
            chain_powers_mask: Power::Philosophy.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };
    let legal_phil = get_legal_actions(&st_cr, 16);
    assert!(
        !legal_phil
            .iter()
            .any(|a| matches!(a, GameAction::PowerPhilosophy { new_goal_card_id } if *new_goal_card_id == cr_card)),
        "Philosophy must stay strictly hand-to-Goal"
    );

    // 4. Verify ReplaceGoal + Draw2Pick1/Crossroads3 never enters SelectSwappedGoal or deals crossroads!
    let mut rs_rep = rs.clone();
    rs_rep.void_behavior = VoidBehavior::ReplaceGoal;
    rs_rep.goal_swap_mode = GoalSwapMode::Crossroads3;
    let st_rep = create_game("v10-replace-ignores-gs", 2, 18, rs_rep, None).expect("valid config");
    assert!(
        st_rep.crossroads_cards.is_empty(),
        "ReplaceGoal must NOT deal crossroads cards even if goal_swap_mode=Crossroads3"
    );

    // 5. Verify TopDeckPower works cleanly under PowerChainMode::NoRepeatSource!
    let mut rs_nrs = rs.clone();
    rs_nrs.power_chain_mode = lablife_rules::types::PowerChainMode::NoRepeatSource;
    let mut st_nrs = create_game("v10-luck-nrs", 2, 18, rs_nrs, None).expect("valid config");
    for _ in 0..8 {
        let legal = get_legal_actions(&st_nrs, 8);
        apply_action_mut(&mut st_nrs, legal[0]).expect("setup");
    }
    let gusto_pos = st_nrs
        .draw_pile
        .iter()
        .position(|&cid| st_nrs.card(cid).has_power(Power::Gusto))
        .expect("a Gusto card exists in draw_pile");
    let top_g = st_nrs.draw_pile.remove(gusto_pos);
    st_nrs.draw_pile.insert(0, top_g);
    let src_nrs = PowerSourceKey::Played(1);
    st_nrs.phase = GamePhase::ResolvePower {
        pending: PendingPowerContext {
            power: Power::Luck,
            source_key: src_nrs,
            chain_sources: vec![src_nrs],
            chain_powers_mask: Power::Luck.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };
    apply_action_mut(&mut st_nrs, GameAction::PowerLuck)
        .expect("top-deck luck fires under NoRepeatSource");
    assert!(
        matches!(st_nrs.phase, GamePhase::ChoosePower { played_card_id, .. } if played_card_id == top_g),
        "TopDeckPower under NoRepeatSource must enter ChoosePower for live flipped card"
    );

    // 6. Verify FreshHexMode::OncePerTurn persists across multiple walks within the same turn (not cleared in finish_move_phase)!
    let mut rs_fh = rs;
    rs_fh.fresh_hex_mode = lablife_rules::types::FreshHexMode::OncePerTurn;
    let mut st_fh = create_game("v10-fh-persist", 2, 18, rs_fh, None).expect("valid config");
    for _ in 0..8 {
        let legal = get_legal_actions(&st_fh, 8);
        apply_action_mut(&mut st_fh, legal[0]).expect("setup");
    }
    let test_coord = lablife_rules::types::HexCoord { q: 0, r: 0 };
    st_fh.turn_scored_coords.push((0, test_coord));
    // Simulate completing a Gusto/Command move that returns to FinishPower (same turn!)
    st_fh.phase = GamePhase::Move(lablife_rules::types::ActiveMoveContext {
        target_player_id: 0,
        controller_player_id: 0,
        steps_remaining: 1,
        after_move: lablife_rules::types::AfterMove::FinishPower {
            is_greed_bonus: false,
        },
    });
    let mv_act = get_legal_actions(&st_fh, 8)[0];
    apply_action_mut(&mut st_fh, mv_act).expect("finish sub-walk");
    if st_fh.active_player_index == 0 && !matches!(st_fh.phase, GamePhase::GameOver { .. }) {
        assert!(
            st_fh.turn_scored_coords.contains(&(0, test_coord)),
            "OncePerTurn must NOT clear turn_scored_coords mid-turn after a sub-walk!"
        );
    }
}

#[test]
fn wave_a_six_mechanics_semantics_and_invariants() {
    use lablife_rules::types::{
        ActiveMoveContext, AfterMove, ChaptersMode, GameAction, GamePhase, KnowHowMode, LuckMode,
        PendingPowerContext, Power, PowerSourceKey, RulesetConfig, SideHustleMode, TurnOrderMode,
    };

    // 1. Greed Reinvention: available ONLY on Greed bonus play, ends Greed chain, conserves 120 cards!
    let mut rs_gr = RulesetConfig::canonical();
    rs_gr.greed_reinvention = true;
    let mut st_gr = create_game("wave-a-greed", 2, 18, rs_gr, None).expect("valid");
    for _ in 0..8 {
        let a = get_legal_actions(&st_gr, 8)[0];
        apply_action_mut(&mut st_gr, a).expect("setup");
    }
    st_gr.phase = GamePhase::PlayCard {
        is_greed_bonus: false,
        greed_depth: 0,
    };
    assert!(
        !get_legal_actions(&st_gr, 64)
            .iter()
            .any(|a| matches!(a, GameAction::GreedReinventGoal { .. })),
        "GreedReinventGoal must NOT be legal on normal PlayCard"
    );
    st_gr.phase = GamePhase::PlayCard {
        is_greed_bonus: true,
        greed_depth: 1,
    };
    let old_goal = st_gr.players[0].goal_card_id.expect("has goal");
    let reinv_cid = st_gr.players[0].hand[0];
    let reinv_act = GameAction::GreedReinventGoal { card_id: reinv_cid };
    assert!(get_legal_actions(&st_gr, 64).contains(&reinv_act));
    let hand_before = st_gr.players[0].hand.len();
    apply_action_mut(&mut st_gr, reinv_act).expect("greed reinvention");
    assert_eq!(st_gr.players[0].goal_card_id, Some(reinv_cid));
    assert!(st_gr.discard_pile.contains(&old_goal));
    assert_eq!(st_gr.players[0].hand.len(), hand_before - 1);
    assert_eq!(st_gr.telemetry.greed_reinventions, 1);
    assert_eq!(validate_invariants(&st_gr), Vec::<String>::new());

    // 2. Proportional ChaptersMode ("Midlife Crisis"): verify exact thresholds across 24/20/18/16/15 & one-way ratchet!
    assert_eq!(ChaptersMode::Midlife50.thresholds(24), ([12, 0], 1));
    assert_eq!(ChaptersMode::Midlife50.thresholds(20), ([10, 0], 1));
    assert_eq!(ChaptersMode::Midlife50.thresholds(18), ([9, 0], 1));
    assert_eq!(ChaptersMode::Midlife50.thresholds(16), ([8, 0], 1));
    assert_eq!(ChaptersMode::Midlife50.thresholds(15), ([8, 0], 1));
    assert_eq!(ChaptersMode::LateTwist66.thresholds(24), ([16, 0], 1));
    assert_eq!(ChaptersMode::LateTwist66.thresholds(18), ([12, 0], 1));
    assert_eq!(ChaptersMode::ThreeAct33_66.thresholds(24), ([8, 16], 2));
    assert_eq!(ChaptersMode::ThreeAct33_66.thresholds(20), ([7, 13], 2));
    assert_eq!(ChaptersMode::ThreeAct33_66.thresholds(18), ([6, 12], 2));
    assert_eq!(ChaptersMode::ThreeAct33_66.thresholds(16), ([5, 11], 2));
    assert_eq!(ChaptersMode::ThreeAct33_66.thresholds(15), ([5, 10], 2));

    let mut rs_ch = RulesetConfig::canonical();
    rs_ch.chapters_mode = ChaptersMode::ThreeAct33_66;
    rs_ch.optional_power = true;
    let mut st_ch = create_game("wave-a-chapters", 2, 18, rs_ch, None).expect("valid");
    for _ in 0..8 {
        let a = get_legal_actions(&st_ch, 8)[0];
        apply_action_mut(&mut st_ch, a).expect("setup");
    }
    st_ch.players[0].score = 7; // crosses 1/3 threshold (6) on target=18!
    st_ch.turn_moved = true;
    st_ch.turn_played_card = true;
    st_ch.phase = GamePhase::ChoosePower {
        played_card_id: 1,
        is_greed_bonus: true,
        greed_depth: 0,
        luck_chain: None,
    };
    apply_action_mut(&mut st_ch, GameAction::DeclinePower).expect("end turn triggers chapter");
    assert!(
        matches!(
            st_ch.phase,
            GamePhase::SelectSwappedGoal {
                player_id: 0,
                mv: ActiveMoveContext {
                    after_move: AfterMove::ChapterPivotEndTurn,
                    ..
                },
                ..
            }
        ),
        "crossing 33% milestone (6) must open SelectSwappedGoal with ChapterPivotEndTurn, got {:?}",
        st_ch.phase
    );
    assert_eq!(st_ch.players[0].chapters_completed, 1);
    assert_eq!(st_ch.telemetry.chapter_pivots, 1);
    let pick_goal = get_legal_actions(&st_ch, 8)[0];
    apply_action_mut(&mut st_ch, pick_goal).expect("pick new chapter goal");
    assert_eq!(
        st_ch.active_player_index, 1,
        "turn advances after chapter pivot"
    );
    // Dipping below 6 and returning to 7 must NOT re-trigger chapter 1 (one-way ratchet; next threshold is 12)!
    st_ch.active_player_index = 0;
    st_ch.players[0].score = 7;
    st_ch.turn_moved = true;
    st_ch.turn_played_card = true;
    st_ch.phase = GamePhase::ChoosePower {
        played_card_id: 1,
        is_greed_bonus: true,
        greed_depth: 0,
        luck_chain: None,
    };
    apply_action_mut(&mut st_ch, GameAction::DeclinePower)
        .expect("second turn at 7 skips chapter 1");
    assert_eq!(
        st_ch.telemetry.chapter_pivots, 1,
        "chapter 1 must never re-trigger"
    );
    assert_eq!(validate_invariants(&st_ch), Vec::<String>::new());

    // 4. Side Hustles: single-power LuckOnly offers ONLY the other power without double-drawing!
    let mut rs_sh = RulesetConfig::canonical();
    rs_sh.side_hustle_mode = SideHustleMode::LuckOnly;
    rs_sh.luck_mode = LuckMode::Draw3Keep3;
    rs_sh.know_how_mode = KnowHowMode::RemoveOnly;
    rs_sh.optional_power = true;
    let mut st_sh = create_game("wave-a-side-hustle", 2, 18, rs_sh, None).expect("valid");
    for _ in 0..8 {
        let a = get_legal_actions(&st_sh, 8)[0];
        apply_action_mut(&mut st_sh, a).expect("setup");
    }
    let luck_gusto_cid = (1u16..=st_sh.cards.len() as u16)
        .find(|&cid| {
            let c = st_sh.card(cid);
            c.has_power(Power::Luck) && c.has_power(Power::Gusto)
        })
        .expect("Luck+Gusto card exists");
    st_sh.turn_moved = true;
    st_sh.turn_played_card = true;
    st_sh.phase = GamePhase::ChoosePower {
        played_card_id: luck_gusto_cid,
        is_greed_bonus: false,
        greed_depth: 0,
        luck_chain: None,
    };
    apply_action_mut(&mut st_sh, GameAction::ChoosePower { power: Power::Luck })
        .expect("choose luck");
    assert!(st_sh.side_hustle_followup.is_some());
    apply_action_mut(&mut st_sh, GameAction::PowerLuck).expect("resolve luck");
    while let GamePhase::TrimHand { .. } = st_sh.phase {
        let d = get_legal_actions(&st_sh, 8)[0];
        apply_action_mut(&mut st_sh, d).expect("trim");
    }
    assert_eq!(st_sh.telemetry.side_hustle_triggers, 1);
    let sh_legal = get_legal_actions(&st_sh, 8);
    assert!(
        sh_legal.contains(&GameAction::ChoosePower {
            power: Power::Gusto
        }),
        "Side hustle must offer the card's other power (Gusto), got {sh_legal:?}"
    );
    assert!(
        !sh_legal.contains(&GameAction::ChoosePower { power: Power::Luck }),
        "Side hustle must NEVER re-offer the first power (Luck)"
    );
    let hand_before_sh = st_sh.players[0].hand.len();
    apply_action_mut(&mut st_sh, GameAction::DeclinePower).expect("decline side hustle");
    assert_eq!(
        st_sh.players[0].hand.len(),
        hand_before_sh,
        "Side hustle must NEVER double-draw"
    );
    assert_eq!(validate_invariants(&st_sh), Vec::<String>::new());

    // 5. Last Lap Finale: reverse SetupExplorer, latch on >= target, equal turns, latest seat wins ties!
    let mut rs_ll = RulesetConfig::canonical();
    rs_ll.last_lap_finale = true;
    rs_ll.optional_power = true;
    let mut st_ll = create_game("wave-a-last-lap", 3, 10, rs_ll, None).expect("valid");
    // 3 SetupGoal + 3 SetupPlace -> first SetupExplorer must be player_index = 2 (last seat)!
    for _ in 0..6 {
        let a = get_legal_actions(&st_ll, 8)[0];
        apply_action_mut(&mut st_ll, a).expect("setup goal/place");
    }
    assert!(
        matches!(st_ll.phase, GamePhase::SetupExplorer { player_index: 2 }),
        "LastLap must reverse SetupExplorer order starting at last seat, got {:?}",
        st_ll.phase
    );
    for expected_seat in [2u8, 1u8, 0u8] {
        assert!(matches!(
            st_ll.phase,
            GamePhase::SetupExplorer { player_index } if player_index == expected_seat
        ));
        let a = get_legal_actions(&st_ll, 8)[0];
        apply_action_mut(&mut st_ll, a).expect("setup explorer");
    }
    // Simulate Seat 0 hitting 10, then Seat 2 tying at 10 -> Seat 0 (earliest seat) wins tiebreak!
    st_ll.players[0].score = 10;
    st_ll.players[2].score = 10;
    st_ll.final_round_triggered = true;
    st_ll.active_player_index = 2;
    st_ll.turn_moved = true;
    st_ll.turn_played_card = true;
    st_ll.phase = GamePhase::ChoosePower {
        played_card_id: 1,
        is_greed_bonus: true,
        greed_depth: 0,
        luck_chain: None,
    };
    apply_action_mut(&mut st_ll, GameAction::DeclinePower).expect("finish final round");
    assert!(
        matches!(&st_ll.phase, GamePhase::GameOver { winner_ids, .. } if winner_ids == &[0]),
        "LastLap tiebreak must award victory to earliest seat (0), got {:?}",
        st_ll.phase
    );

    // 6. Mid-Stride Play: pause mid-move, Gusto adds to remaining stride, Greed defers until stride ends!
    let mut rs_ms = RulesetConfig::canonical();
    rs_ms.mid_stride_play = true;
    rs_ms.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    let mut st_ms = create_game("wave-a-mid-stride", 2, 18, rs_ms, None).expect("valid");
    for _ in 0..8 {
        let a = get_legal_actions(&st_ms, 8)[0];
        apply_action_mut(&mut st_ms, a).expect("setup");
    }
    assert!(
        matches!(st_ms.phase, GamePhase::Move(_)),
        "mid_stride_play starts directly in Move phase"
    );
    assert!(get_legal_actions(&st_ms, 16).contains(&GameAction::PauseMoveToPlay));
    apply_action_mut(&mut st_ms, GameAction::PauseMoveToPlay).expect("pause mid-stride");
    assert_eq!(st_ms.telemetry.mid_stride_pauses, 1);
    assert!(st_ms.paused_move.is_some());
    assert!(matches!(
        st_ms.phase,
        GamePhase::PlayCard {
            is_greed_bonus: false,
            ..
        }
    ));
    // Play a card, resolve Power::Greed while paused -> must defer Greed & resume stride with 3 cards!
    let play_act = get_legal_actions(&st_ms, 32)
        .into_iter()
        .find(|a| matches!(a, GameAction::PlayCard { .. }))
        .expect("legal playcard");
    apply_action_mut(&mut st_ms, play_act).expect("play card mid-stride");
    st_ms.phase = GamePhase::ResolvePower {
        pending: PendingPowerContext {
            power: Power::Greed,
            source_key: PowerSourceKey::Played(1),
            chain_sources: vec![PowerSourceKey::Played(1)],
            chain_powers_mask: Power::Greed.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };
    apply_action_mut(&mut st_ms, GameAction::PowerGreed).expect("deferred greed");
    assert_eq!(st_ms.deferred_greed_depth, Some(1));
    assert!(
        matches!(st_ms.phase, GamePhase::Move(_)),
        "after mid-stride deferred Greed, must resume Move phase, got {:?}",
        st_ms.phase
    );
    assert!(
        st_ms.players[0].hand.len() <= 3,
        "hand must stay <= 3 during remaining stride"
    );
    assert_eq!(validate_invariants(&st_ms), Vec::<String>::new());

    // 7. Regression C1: side_hustle_mode + max_chain_depth=Some(1) + !optional_power must NEVER deadlock!
    let mut rs_c1 = RulesetConfig::canonical();
    rs_c1.side_hustle_mode = SideHustleMode::LuckOnly;
    rs_c1.luck_mode = LuckMode::Draw3Keep3;
    rs_c1.max_chain_depth = Some(1);
    rs_c1.optional_power = false;
    let mut st_c1 = create_game("wave-a-c1-regression", 2, 18, rs_c1, None).expect("valid");
    for _ in 0..8 {
        let a = get_legal_actions(&st_c1, 8)[0];
        apply_action_mut(&mut st_c1, a).expect("setup");
    }
    let lg_cid = (1u16..=st_c1.cards.len() as u16)
        .find(|&cid| {
            let c = st_c1.card(cid);
            c.has_power(Power::Luck) && c.has_power(Power::Gusto)
        })
        .expect("Luck+Gusto card");
    st_c1.turn_moved = true;
    st_c1.turn_played_card = true;
    st_c1.phase = GamePhase::ChoosePower {
        played_card_id: lg_cid,
        is_greed_bonus: false,
        greed_depth: 0,
        luck_chain: None,
    };
    apply_action_mut(&mut st_c1, GameAction::ChoosePower { power: Power::Luck })
        .expect("choose luck");
    apply_action_mut(&mut st_c1, GameAction::PowerLuck).expect("resolve luck");
    while let GamePhase::TrimHand { .. } = st_c1.phase {
        let d = get_legal_actions(&st_c1, 8)[0];
        apply_action_mut(&mut st_c1, d).expect("trim");
    }
    let c1_legal = get_legal_actions(&st_c1, 8);
    assert_eq!(
        c1_legal,
        vec![GameAction::ChoosePower {
            power: Power::Gusto
        }],
        "C1 regression: Side Hustle must remain legal even with max_chain_depth=Some(1) and optional_power=false"
    );
    apply_action_mut(&mut st_c1, c1_legal[0]).expect("apply side hustle gusto");
    assert_eq!(validate_invariants(&st_c1), Vec::<String>::new());

    // 8. LuckMode::Sanctuary: Power::Luck applies Sanctuary shield & pairs with KnowHow removal + SideHustle!
    let mut rs_ls = RulesetConfig::canonical();
    rs_ls.luck_mode = LuckMode::Sanctuary;
    rs_ls.know_how_mode = KnowHowMode::RemoveOnly;
    rs_ls.sanctuary_mode = lablife_rules::types::SanctuaryMode::PerimeterOnly;
    rs_ls.side_hustle_mode = SideHustleMode::LuckOnly;
    rs_ls.optional_power = true;
    let mut st_ls = create_game("wave-a-luck-sanctuary", 2, 18, rs_ls, None).expect("valid");
    for _ in 0..8 {
        let a = get_legal_actions(&st_ls, 8)[0];
        apply_action_mut(&mut st_ls, a).expect("setup");
    }
    let lg_cid2 = (1u16..=st_ls.cards.len() as u16)
        .find(|&cid| {
            let c = st_ls.card(cid);
            c.has_power(Power::Luck) && c.has_power(Power::Gusto)
        })
        .expect("Luck+Gusto card");
    st_ls.turn_moved = true;
    st_ls.turn_played_card = true;
    st_ls.phase = GamePhase::ChoosePower {
        played_card_id: lg_cid2,
        is_greed_bonus: false,
        greed_depth: 0,
        luck_chain: None,
    };
    apply_action_mut(&mut st_ls, GameAction::ChoosePower { power: Power::Luck })
        .expect("choose luck sanctuary");
    let sanc_legal = get_legal_actions(&st_ls, 8);
    assert_eq!(
        sanc_legal,
        vec![GameAction::PowerSanctuary {
            protect_perimeter: true
        }],
        "LuckMode::Sanctuary with PerimeterOnly must emit PowerSanctuary(true)"
    );
    apply_action_mut(&mut st_ls, sanc_legal[0]).expect("apply luck sanctuary");
    assert!(
        st_ls.players[0].perimeter_shield_until_turn > st_ls.turn,
        "Luck Sanctuary must activate perimeter shield"
    );
    while let GamePhase::TrimHand { .. } = st_ls.phase {
        let d = get_legal_actions(&st_ls, 8)[0];
        apply_action_mut(&mut st_ls, d).expect("trim");
    }
    let ls_followup = get_legal_actions(&st_ls, 8);
    assert!(
        ls_followup.contains(&GameAction::ChoosePower {
            power: Power::Gusto
        }),
        "Luck Sanctuary with SideHustle(Always) must offer the card's other power"
    );
    assert_eq!(validate_invariants(&st_ls), Vec::<String>::new());

    // 9. SideHustleMode::GreedOnly: Greed bonus play completes, then offers the card's other power cleanly!
    let mut rs_go = RulesetConfig::canonical();
    rs_go.side_hustle_mode = SideHustleMode::GreedOnly;
    rs_go.greed_chain_limit = Some(1);
    rs_go.optional_power = true;
    let mut st_go = create_game("wave-a-greed-only-sh", 2, 18, rs_go, None).expect("valid");
    for _ in 0..8 {
        let a = get_legal_actions(&st_go, 8)[0];
        apply_action_mut(&mut st_go, a).expect("setup");
    }
    let gg_cid = (1u16..=st_go.cards.len() as u16)
        .find(|&cid| {
            let c = st_go.card(cid);
            c.has_power(Power::Greed) && c.has_power(Power::Gusto)
        })
        .expect("Greed+Gusto card");
    st_go.turn_moved = true;
    st_go.turn_played_card = true;
    let hand_drop = st_go.players[0].hand.remove(0);
    st_go.discard_pile.push(hand_drop);
    st_go.phase = GamePhase::ChoosePower {
        played_card_id: gg_cid,
        is_greed_bonus: false,
        greed_depth: 0,
        luck_chain: None,
    };
    apply_action_mut(
        &mut st_go,
        GameAction::ChoosePower {
            power: Power::Greed,
        },
    )
    .expect("choose greed");
    assert!(
        st_go.side_hustle_followup.is_some(),
        "GreedOnly must stash card's other power"
    );
    apply_action_mut(&mut st_go, GameAction::PowerGreed).expect("resolve greed");
    assert!(matches!(
        st_go.phase,
        GamePhase::PlayCard {
            is_greed_bonus: true,
            greed_depth: 1
        }
    ));
    let bonus_play = get_legal_actions(&st_go, 64)
        .into_iter()
        .find(|a| matches!(a, GameAction::PlayCard { .. }))
        .expect("legal bonus play");
    apply_action_mut(&mut st_go, bonus_play).expect("bonus play");
    apply_action_mut(&mut st_go, GameAction::DeclinePower).expect("decline bonus power");
    let go_followup = get_legal_actions(&st_go, 8);
    assert!(
        go_followup.contains(&GameAction::ChoosePower {
            power: Power::Gusto
        }),
        "GreedOnly must offer the original card's other power (Gusto) after bonus play, got {go_followup:?}"
    );
    assert_eq!(
        st_go.players[0].hand.len(),
        3,
        "hand must remain capped at 3"
    );
    assert_eq!(validate_invariants(&st_go), Vec::<String>::new());
}

#[test]
fn overlay2_connectivity_and_excluded_frontier_match_cloned_board_oracle() {
    use lablife_rules::engine::get_inhabited_coords;
    use lablife_rules::graph::{
        BoardOverlay2, BoardOverlayEntry, get_candidate_placement_coords_unsorted,
        get_candidate_placement_coords_unsorted_excluding, is_board_connectivity_valid,
        is_board_connectivity_valid_with_overlay2,
    };
    use lablife_rules::types::{
        ConnectivityMode, GamePhase, PlacementOverflowMode, PlaymatRimMode, RulesetConfig,
    };

    let configs = [
        RulesetConfig::canonical(),
        {
            let mut r = RulesetConfig::infinite_playmat();
            r.playmat_rim_mode = PlaymatRimMode::Half9Loops;
            r.placement_overflow_mode = PlacementOverflowMode::Stack;
            r
        },
        {
            let mut r = RulesetConfig::infinite_playmat();
            r.board_radius_limit = Some(2);
            r.placement_overflow_mode = PlacementOverflowMode::Stack;
            r
        },
    ];
    let modes = [
        ConnectivityMode::TouchedOnly,
        ConnectivityMode::AllCards,
        ConnectivityMode::SingleComponent,
    ];

    let mut checked = 0usize;
    for (ci, rs) in configs.into_iter().enumerate() {
        let mut state =
            create_game(&format!("overlay2-oracle-{ci}"), 4, 15, rs, None).expect("valid config");
        let mut rng = lablife_rules::hash_seed(&format!("overlay2-rng-{ci}"));
        for _ in 0..85 {
            if matches!(state.phase, GamePhase::GameOver { .. }) {
                break;
            }
            let legal = get_legal_actions(&state, 48);
            if legal.is_empty() {
                break;
            }
            let (nr, u) = lablife_rules::next_rng(rng);
            rng = nr;
            let act = legal[((u * (legal.len() as f64)).floor() as usize).min(legal.len() - 1)];
            apply_action_mut(&mut state, act).expect("apply legal");
        }
        assert!(
            state.board.len() >= 4,
            "board must be populated for oracle checks"
        );

        let pm = state.ruleset.effective_playmat_spec();
        let eff_rad = state.ruleset.effective_board_radius();
        let inhabited = get_inhabited_coords(&state);
        let coords: Vec<_> = state.board.keys().copied().collect();
        let sample_card_id = state.draw_pile.first().copied().unwrap_or(1);

        for &coord in coords.iter().take(6) {
            let placed = state.board.get(&coord).expect("present");
            // 1. Single placed (rotation/replacement)
            for rot in 0..6u8 {
                let mut cloned = state.board.clone();
                let e = cloned.get_mut(&coord).expect("present");
                e.card_id = sample_card_id;
                e.rotation = rot;
                let ov = BoardOverlay2::single_placed(coord, sample_card_id, rot);
                for &mode in &modes {
                    let expected =
                        is_board_connectivity_valid(&cloned, &state.cards, &[coord], mode, pm);
                    let got = is_board_connectivity_valid_with_overlay2(
                        &state.board,
                        &state.cards,
                        &[coord],
                        mode,
                        pm,
                        ov,
                    );
                    assert_eq!(
                        got, expected,
                        "single_placed mismatch mode={mode:?} coord={coord:?}"
                    );
                    checked += 1;
                }
            }

            // 2. Single removed + excluded frontier (when no under_stack)
            if !placed.has_under_stack() {
                let mut without = state.board.clone();
                without.remove(&coord);
                let (mut exp_cands, exp_sky) = get_candidate_placement_coords_unsorted(
                    &without,
                    inhabited.as_slice(),
                    eff_rad,
                );
                let (mut got_cands, got_sky) = get_candidate_placement_coords_unsorted_excluding(
                    &state.board,
                    inhabited.as_slice(),
                    Some(coord),
                    eff_rad,
                );
                exp_cands.sort_unstable();
                got_cands.sort_unstable();
                assert_eq!((got_cands, got_sky), (exp_cands, exp_sky));

                let ov_rem = BoardOverlay2::single_removed(coord);
                for &mode in &modes {
                    let expected =
                        is_board_connectivity_valid(&without, &state.cards, &[coord], mode, pm);
                    let got = is_board_connectivity_valid_with_overlay2(
                        &state.board,
                        &state.cards,
                        &[coord],
                        mode,
                        pm,
                        ov_rem,
                    );
                    assert_eq!(got, expected, "single_removed mismatch mode={mode:?}");
                    checked += 1;
                }

                // 3. Brawn Two(Removed, Placed) to an empty neighbor or another card
                let (cand_to, _) = get_candidate_placement_coords_unsorted_excluding(
                    &state.board,
                    inhabited.as_slice(),
                    Some(coord),
                    eff_rad,
                );
                if let Some(&to) = cand_to.iter().find(|&&c| c != coord) {
                    let cid = placed.card_id;
                    let mut moved = without.clone();
                    moved.insert(to, lablife_rules::PlacedCard::new(cid, to, 2));
                    let ov_move = BoardOverlay2::Two(
                        BoardOverlayEntry::Removed { coord },
                        BoardOverlayEntry::Placed {
                            coord: to,
                            card_id: cid,
                            rotation: 2,
                        },
                    );
                    for &mode in &modes {
                        let expected = is_board_connectivity_valid(
                            &moved,
                            &state.cards,
                            &[coord, to],
                            mode,
                            pm,
                        );
                        let got = is_board_connectivity_valid_with_overlay2(
                            &state.board,
                            &state.cards,
                            &[coord, to],
                            mode,
                            pm,
                            ov_move,
                        );
                        assert_eq!(got, expected, "brawn overlay2 mismatch mode={mode:?}");
                        checked += 1;
                    }
                }
            }
        }

        // 4. Deviance Two(Placed, Placed) swap
        if coords.len() >= 2 {
            let ca = coords[0];
            let cb = coords[1];
            let pa = state.board.get(&ca).expect("a").card_id;
            let pb = state.board.get(&cb).expect("b").card_id;
            let mut swapped = state.board.clone();
            swapped.get_mut(&ca).expect("a").card_id = pb;
            swapped.get_mut(&ca).expect("a").rotation = 1;
            swapped.get_mut(&cb).expect("b").card_id = pa;
            swapped.get_mut(&cb).expect("b").rotation = 4;
            let ov_swap = BoardOverlay2::Two(
                BoardOverlayEntry::Placed {
                    coord: ca,
                    card_id: pb,
                    rotation: 1,
                },
                BoardOverlayEntry::Placed {
                    coord: cb,
                    card_id: pa,
                    rotation: 4,
                },
            );
            for &mode in &modes {
                let expected =
                    is_board_connectivity_valid(&swapped, &state.cards, &[ca, cb], mode, pm);
                let got = is_board_connectivity_valid_with_overlay2(
                    &state.board,
                    &state.cards,
                    &[ca, cb],
                    mode,
                    pm,
                    ov_swap,
                );
                assert_eq!(got, expected, "deviance overlay2 mismatch mode={mode:?}");
                checked += 1;
            }
        }
    }
    assert!(
        checked >= 150,
        "expected >= 150 overlay2 oracle checks, got {checked}"
    );
}

#[test]
fn power_brawn_all_cards_excludes_and_rejects_neighbor_isolation() {
    use lablife_rules::engine::apply_action;
    use lablife_rules::graph::{
        get_card_tiles, get_path_connected_neighbors, is_board_connectivity_valid,
    };
    use lablife_rules::hex::world_to_local_edge;
    use lablife_rules::types::{
        ConnectivityMode, EngineError, ExplorerState, Facing, GameAction, PendingPowerContext,
        PlacedCard, PowerSourceKey,
    };

    let mut rs = RulesetConfig::canonical();
    rs.connectivity_mode = ConnectivityMode::AllCards;
    let mut state = create_game("brawn-all-cards-iso", 2, 12, rs, None).expect("create_game");

    // Find 3 distinct cards in draw_pile such that:
    // - Card A at (0,0) has outer portals on BOTH edge 2 (facing B at (1,0)) and edge 5 (facing to=(-1,0))
    // - Card B at (1,0) has outer portals on BOTH edge 5 (facing A) and edge 2 (facing C at (2,0))
    // - Card C at (2,0) has an outer portal on edge 5 (facing B)
    let find_card_with_edges =
        |cards: &[lablife_core::CardDef], pile: &[u16], edges: &[u8]| -> (usize, u16, u8) {
            for (idx, &cid) in pile.iter().enumerate() {
                let card = &cards[(cid as usize) - 1];
                for rot in 0..6u8 {
                    if edges.iter().all(|&e| {
                        card.tiles[world_to_local_edge(e, rot) as usize].has_outer_portal()
                    }) {
                        return (idx, cid, rot);
                    }
                }
            }
            panic!("no card in draw_pile matches required open edges {edges:?}");
        };

    // Set up valid goals so validate_invariants passes cleanly.
    for p_idx in 0..2 {
        let gid = state.players[p_idx].hand.remove(0);
        state.players[p_idx].goal_card_id = Some(gid);
        // Move extra starting card to discard so each player has 3 cards in hand.
        let extra = state.players[p_idx].hand.remove(0);
        state.discard_pile.push(extra);
    }

    let (idx_a, cid_a, rot_a) = find_card_with_edges(&state.cards, &state.draw_pile, &[2, 5]);
    state.draw_pile.remove(idx_a);
    let (idx_b, cid_b, rot_b) = find_card_with_edges(&state.cards, &state.draw_pile, &[2, 5]);
    state.draw_pile.remove(idx_b);
    let (idx_c, cid_c, rot_c) = find_card_with_edges(&state.cards, &state.draw_pile, &[5]);
    state.draw_pile.remove(idx_c);

    let coord_a = HexCoord::new(0, 0);
    let coord_from = HexCoord::new(1, 0);
    let coord_c = HexCoord::new(2, 0);
    let coord_to = HexCoord::new(-1, 0);

    state
        .board
        .insert(coord_a, PlacedCard::new(cid_a, coord_a, rot_a));
    state
        .board
        .insert(coord_from, PlacedCard::new(cid_b, coord_from, rot_b));
    state
        .board
        .insert(coord_c, PlacedCard::new(cid_c, coord_c, rot_c));
    assert!(
        !state
            .board
            .get(&coord_from)
            .expect("from")
            .has_under_stack()
    );

    // Place P0 on A and P1 on C so `coord_from` is uninhabited and C has ONLY `coord_from` as neighbor.
    let tile_a = get_card_tiles(state.board.get(&coord_a).expect("a"), &state.cards)[0];
    let tile_c = get_card_tiles(state.board.get(&coord_c).expect("c"), &state.cards)[0];
    state.players[0].explorer = Some(ExplorerState {
        pos: tile_a,
        facing: Facing::In,
    });
    state.players[1].explorer = Some(ExplorerState {
        pos: tile_c,
        facing: Facing::In,
    });
    state.turn = 1;
    state.active_player_index = 0;

    // Confirm initial board satisfies AllCards and C's sole neighbor is `coord_from`.
    assert!(is_board_connectivity_valid(
        &state.board,
        &state.cards,
        &[coord_a, coord_from, coord_c],
        ConnectivityMode::AllCards,
        None,
    ));
    assert_eq!(
        get_path_connected_neighbors(&state.board, &state.cards, coord_c, None),
        vec![coord_from]
    );

    // Moving B from (1,0) to (-1,0) at `rot_b` connects B's edge 2 to A's edge 5,
    // BUT leaves C at (2,0) completely isolated with 0 path-connected neighbors!
    state.phase = GamePhase::ResolvePower {
        pending: PendingPowerContext {
            power: Power::Brawn,
            source_key: PowerSourceKey::Played(cid_a),
            chain_sources: vec![PowerSourceKey::Played(cid_a)],
            chain_powers_mask: Power::Brawn.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };
    assert_eq!(validate_invariants(&state), Vec::<String>::new());

    let isolating_action = GameAction::PowerBrawn {
        from: coord_from,
        to: coord_to,
        rotation: rot_b,
    };

    // Under AllCards: isolating move MUST be excluded from get_legal_actions AND rejected by apply_action!
    let legal_all_cards = get_legal_actions(&state, usize::MAX);
    assert!(
        !legal_all_cards.iter().any(|a| matches!(
            a,
            GameAction::PowerBrawn { from, to, .. } if *from == coord_from && *to == coord_to
        )),
        "PowerBrawn under AllCards must exclude any destination that isolates former neighbor C"
    );
    assert!(
        matches!(
            apply_action(&state, isolating_action),
            Err(EngineError::IllegalPlacement(_))
        ),
        "PowerBrawn under AllCards must reject isolating move with IllegalPlacement"
    );

    // Positive control: under TouchedOnly the EXACT same move IS legal and succeeds (proving the
    // rejection above comes strictly from the AllCards former-neighbor connectivity check).
    let mut touched_state = state.clone();
    let mut rs_touched = (*touched_state.ruleset).clone();
    rs_touched.connectivity_mode = ConnectivityMode::TouchedOnly;
    touched_state.ruleset = std::sync::Arc::new(rs_touched);
    assert!(
        get_legal_actions(&touched_state, usize::MAX).contains(&isolating_action),
        "positive control: same PowerBrawn move must be legal under TouchedOnly"
    );
    let moved = apply_action(&touched_state, isolating_action)
        .expect("positive control: same PowerBrawn move must succeed under TouchedOnly");
    assert!(!moved.board.contains_key(&coord_from));
    assert!(moved.board.contains_key(&coord_to));
    assert!(
        get_path_connected_neighbors(&moved.board, &moved.cards, coord_c, None).is_empty(),
        "confirm C was indeed isolated by the move"
    );
}
