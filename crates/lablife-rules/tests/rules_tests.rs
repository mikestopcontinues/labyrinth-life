use lablife_core::DeckGenerationConfig;
use lablife_rules::engine::{
    apply_action, apply_action_mut, create_game, get_legal_actions, validate_invariants,
};
use lablife_rules::graph::{
    BoardOverlay2, BoardOverlayEntry, get_candidate_placement_coords_unsorted_excluding,
    get_stealth_shortcuts, get_world_tile_type, is_board_connectivity_valid,
    is_board_connectivity_valid_with_overlay2,
};
use lablife_rules::hex::{ALL_EDGES, get_playmat_rim_exit, neighbor_coord};
use lablife_rules::types::{
    BoardMap, BoardTopology, ChaptersMode, CommandMode, EngineError, Facing, FreshHexMode,
    GameAction, GamePhase, GameState, HazardMoveMode, HexCoord, PendingPowerContext, PlacedCard,
    PlaymatRimMode, PlaymatSpec, Portal, Power, PowerSourceKey, RulesetSpec, SanctuaryScope,
    SanctuaryTarget, SideHustleMode, TilePos, TileType, default_canonical_deck, resolve_deck_cards,
};
use std::collections::BTreeMap;

fn advance_past_setup(mut state: GameState) -> GameState {
    while matches!(
        state.phase,
        GamePhase::SetupGoal { .. }
            | GamePhase::SetupPlace { .. }
            | GamePhase::SetupExplorer { .. }
    ) {
        let a = get_legal_actions(&state, 4)[0];
        let res = apply_action_mut(&mut state, a);
        assert!(res.is_ok(), "setup action failed: {res:?}");
    }
    state
}

fn pending_ctx(power: Power, source_card: u16) -> PendingPowerContext {
    let src = PowerSourceKey::Played(source_card);
    PendingPowerContext {
        power,
        source_key: src,
        chain_sources: vec![src],
        chain_powers_mask: power.bit(),
        greed_depth: 0,
    }
}

#[test]
fn power_specs_cover_all_16_powers_with_round_trip_ids() {
    assert_eq!(Power::ALL.len(), 16);
    for (idx, p) in Power::ALL.iter().enumerate() {
        assert_eq!(p.index(), idx);
        assert_eq!(Power::from_id(p.id()), Some(*p));
    }
}

#[test]
fn resolve_deck_cards_supports_12_power_subset_and_rejects_unknown_power() {
    let powers: Vec<String> = Power::ALL
        .iter()
        .take(12)
        .map(|p| p.id().to_string())
        .collect();
    let mut role_pool = Vec::new();
    for i in 0..powers.len() {
        for j in (i + 1)..powers.len() {
            role_pool.push(lablife_core::RoleCandidate {
                id: format!("sub-{i}-{j}"),
                powers: [powers[i].clone(), powers[j].clone()],
                name: format!("{}/{}", powers[i], powers[j]),
                canon: true,
            });
        }
    }
    let mut gen_deck = lablife_core::generate_deck(&lablife_core::DeckSpec {
        seed: "subset-test".to_string(),
        powers,
        role_pool,
        config: DeckGenerationConfig::default(),
    })
    .expect("12-power deck");
    let resolved = resolve_deck_cards(&gen_deck).expect("valid subset");
    assert_eq!(resolved.len(), 66);

    gen_deck.cards[0].powers[0] = "not-a-power".to_string();
    assert!(resolve_deck_cards(&gen_deck).is_err());
}

#[test]
fn create_game_validates_seed_player_count_and_undersized_deck() {
    assert!(create_game("   ", 2, 7, RulesetSpec::canonical(), None).is_err());
    assert!(create_game("ok", 1, 7, RulesetSpec::canonical(), None).is_err());
    assert!(create_game("ok", 7, 7, RulesetSpec::canonical(), None).is_err());
    let (full, _) =
        default_canonical_deck("small-deck", DeckGenerationConfig::default()).expect("deck");
    let tiny: std::sync::Arc<[_]> = full.iter().take(4).copied().collect();
    assert!(create_game("ok", 2, 7, RulesetSpec::canonical(), Some(tiny)).is_err());
}

#[test]
fn board_map_matches_btreemap_oracle_and_compact_placed_card() {
    let mut bmap = BoardMap::new();
    let mut oracle: BTreeMap<HexCoord, PlacedCard> = BTreeMap::new();
    let mut rng = 0x1234_5678u32;
    for step in 0..250u32 {
        rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let q = ((rng >> 16) % 31) as i16 - 15;
        let r = ((rng >> 8) % 31) as i16 - 15;
        let coord = HexCoord::new(q, r);
        if step % 3 == 0 {
            assert_eq!(bmap.remove(&coord), oracle.remove(&coord));
        } else {
            let mut card = PlacedCard::new(((step % 120) + 1) as u16, coord, (step % 6) as u8);
            if step % 7 == 0 {
                card.push_under_front(((step + 5) % 120 + 1) as u16);
            }
            assert_eq!(bmap.insert(coord, card.clone()), oracle.insert(coord, card));
        }
        assert_eq!(bmap.len(), oracle.len());
        let b_keys: Vec<_> = bmap.keys().copied().collect();
        let o_keys: Vec<_> = oracle.keys().copied().collect();
        assert_eq!(b_keys, o_keys);
    }
}

#[test]
fn playmat18_rim_geometry_and_skyscraper_respect_card_shield() {
    let mut rim_count = 0;
    let mut corner_voids = 0;
    for q in -3i16..=3 {
        for r in -3i16..=3 {
            let c = HexCoord::new(q, r);
            if lablife_rules::hex::hex_distance(HexCoord::ORIGIN, c) == 3 {
                for e in ALL_EDGES {
                    let n = neighbor_coord(c, e);
                    if lablife_rules::hex::hex_distance(HexCoord::ORIGIN, n) > 3 {
                        if get_playmat_rim_exit(c, e, 3).is_some() {
                            rim_count += 1;
                        } else {
                            corner_voids += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(rim_count, 36);
    assert_eq!(corner_voids, 6);

    let mut rs = RulesetSpec::playmat18();
    rs.defense = lablife_rules::types::DefenseSlot::KnowHow {
        sanctuary: SanctuaryScope::CardOnly,
        luck: lablife_rules::types::LuckMode::Draw3Keep3,
        philosophy: lablife_rules::types::PhilosophyMode::DiscardBlindTop,
    };
    let mut state = advance_past_setup(create_game("pm18-shield", 2, 12, rs, None).expect("game"));
    // Fill radius 3 completely so PlayCard must use skyscraper overwrite.
    for q in -3i16..=3 {
        for r in -3i16..=3 {
            let c = HexCoord::new(q, r);
            if lablife_rules::hex::hex_distance(HexCoord::ORIGIN, c) <= 3
                && !state.board.contains_key(&c)
            {
                let cid = state.draw_pile.remove(0);
                state.board.insert(c, PlacedCard::new(cid, c, 0));
            }
        }
    }
    assert_eq!(state.board.len(), 37);
    let target_coord = state
        .board
        .keys()
        .copied()
        .find(|c| {
            state
                .players
                .iter()
                .all(|p| p.explorer.map(|e| e.pos.coord) != Some(*c))
        })
        .expect("uninhabited hex");
    let shielded_cid = state.board.get(&target_coord).expect("card").card_id;
    state.players[1].shielded_card_id = Some(shielded_cid);
    state.players[1].card_shield_until_turn = state.turn + 2;
    state.phase = GamePhase::PlayCard {
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let hc = state.players[0].hand[0];
    let err = apply_action(
        &state,
        GameAction::PlayCard {
            card_id: hc,
            coord: target_coord,
            rotation: 0,
        },
    )
    .expect_err("shielded card cannot be overwritten");
    assert!(matches!(err, EngineError::IllegalPlacement(_)));
}

#[test]
fn invalid_rotations_and_world_edges_rejected_without_panic() {
    let state = advance_past_setup(
        create_game("bad-rot", 2, 10, RulesetSpec::canonical(), None).expect("game"),
    );
    let mut s = state.clone();
    s.phase = GamePhase::PlayCard {
        is_greed_bonus: false,
        greed_depth: 0,
    };
    let hc = s.players[0].hand[0];
    assert!(
        apply_action(
            &s,
            GameAction::PlayCard {
                card_id: hc,
                coord: HexCoord::new(1, 0),
                rotation: 6,
            }
        )
        .is_err()
    );

    s.phase = GamePhase::SetupExplorer { player_index: 0 };
    assert!(
        apply_action(
            &s,
            GameAction::SetupExplorer {
                pos: TilePos {
                    coord: HexCoord::ORIGIN,
                    world_edge: 6,
                    portal: Portal::Outer,
                },
                facing: Facing::In,
            }
        )
        .is_err()
    );
}

#[test]
fn command_modes_steps_and_hijack_scoring() {
    for (cmd, expected_steps) in [
        (CommandMode::Canon5, 5u8),
        (CommandMode::Canon3, 3u8),
        (CommandMode::Hijack3, 3u8),
    ] {
        let mut rs = RulesetSpec::canonical();
        rs.command = cmd;
        let mut state = advance_past_setup(create_game("cmd-mode", 2, 15, rs, None).expect("game"));
        state.phase = GamePhase::ResolvePower {
            pending: pending_ctx(Power::Command, 1),
            is_greed_bonus: false,
        };
        apply_action_mut(
            &mut state,
            GameAction::PowerCommand {
                target_player_id: 1,
            },
        )
        .expect("command legal");
        let GamePhase::Move(mv) = state.phase else {
            panic!("expected Move");
        };
        assert_eq!(mv.steps_remaining, expected_steps);
        let scorer = lablife_rules::engine::move_scorer_id(&state, mv);
        if cmd == CommandMode::Hijack3 {
            assert_eq!(scorer, 0);
        } else {
            assert_eq!(scorer, 1);
        }
    }
}

#[test]
fn chapters_pivot_returns_unchosen_card_to_discard_pile() {
    let mut rs = RulesetSpec::canonical();
    rs.chapters = ChaptersMode::Midlife50;
    let mut state =
        advance_past_setup(create_game("chapter-discard", 2, 10, rs, None).expect("game"));
    state.players[0].score = 5;
    state.pending_chapter_pivots = 1;
    let draw_before = state.draw_pile.len();
    let discard_before = state.discard_pile.len();
    // Finish active turn directly via TrimHand or DeclinePower.
    let played = state.board.values().next().expect("board card").card_id;
    state.phase = GamePhase::ChoosePower {
        played_card_id: played,
        is_greed_bonus: true,
        greed_depth: 0,
        side_hustle_chain: None,
    };
    state.turn_moved = true;
    apply_action_mut(&mut state, GameAction::DeclinePower).expect("decline -> chapter pivot");
    let GamePhase::SelectSwappedGoal {
        candidates, resume, ..
    } = state.phase.clone()
    else {
        panic!("expected SelectSwappedGoal, got {:?}", state.phase);
    };
    assert_eq!(resume, lablife_rules::types::GoalSwapResume::ChapterPivot);
    assert_eq!(candidates.len(), 2);
    let chosen = candidates[0];
    let unchosen = candidates[1];
    let old_goal = state.players[0].goal_card_id.expect("old goal");
    apply_action_mut(
        &mut state,
        GameAction::SelectSwappedGoal { card_id: chosen },
    )
    .expect("select pivot");
    assert_eq!(state.draw_pile.len(), draw_before - 2);
    assert_eq!(state.discard_pile.len(), discard_before + 2);
    assert!(state.discard_pile.contains(&unchosen));
    assert!(state.discard_pile.contains(&old_goal));
    assert_eq!(validate_invariants(&state), Vec::<String>::new());
}

#[test]
fn stealth_no_revisit_finds_alternative_path_avoiding_split_card() {
    let (canonical, _) =
        default_canonical_deck("stealth-split", DeckGenerationConfig::default()).expect("deck");
    let mut cards: Vec<_> = canonical.iter().copied().collect();
    cards[0].tiles = [
        TileType::Wall,
        TileType::Loop,
        TileType::Wall,
        TileType::Loop,
        TileType::Wall,
        TileType::Loop,
    ];
    let mut board = BoardMap::new();
    board.insert(HexCoord::ORIGIN, PlacedCard::new(1, HexCoord::ORIGIN, 0));
    board.insert(
        HexCoord::new(1, 0),
        PlacedCard::new(1, HexCoord::new(1, 0), 0),
    );
    let start = TilePos {
        coord: HexCoord::ORIGIN,
        world_edge: 1,
        portal: Portal::Ccw,
    };
    let sc = get_stealth_shortcuts(&board, &cards, start, false);
    assert_ne!(sc, []);
}

#[test]
fn overlay2_connectivity_matches_cloned_board_oracle() {
    let rs = RulesetSpec::playmat18();
    let mut state = advance_past_setup(create_game("ov2-oracle", 3, 14, rs, None).expect("game"));
    for step in 0..20usize {
        let la = get_legal_actions(&state, 16);
        if la.is_empty() || matches!(state.phase, GamePhase::GameOver { .. }) {
            break;
        }
        apply_action_mut(&mut state, la[step % la.len()]).expect("step");
    }
    let playmat = state.effective_playmat_spec();
    let coords: Vec<HexCoord> = state.board.keys().copied().collect();
    for &c in &coords {
        let mut cloned = state.board.clone();
        cloned.remove(&c);
        let oracle = is_board_connectivity_valid(&cloned, &state.cards, &[c], playmat);
        let ov2 = is_board_connectivity_valid_with_overlay2(
            &state.board,
            &state.cards,
            &[c],
            playmat,
            BoardOverlay2::One(BoardOverlayEntry::Removed { coord: c }),
        );
        assert_eq!(ov2, oracle);
        let (cands, _) =
            get_candidate_placement_coords_unsorted_excluding(&state.board, &[], Some(c), Some(3));
        assert!(!cands.is_empty() || state.board.len() >= 37);
        let _ = get_world_tile_type(state.board.get(&c).expect("c"), &state.cards, 0);
    }
    let _ = PlaymatSpec {
        radius: 3,
        rim_mode: PlaymatRimMode::Full18Loops,
    };
}

#[test]
fn side_hustle_and_hazard_ricochet_and_fresh_hex_work() {
    let rs = RulesetSpec {
        hazard_move: HazardMoveMode::Ricochet,
        fresh_hex: FreshHexMode::OncePerTurn,
        side_hustle: SideHustleMode::LuckOnly,
        greed_reinvention: true,
        ..RulesetSpec::canonical()
    };
    let mut state = advance_past_setup(create_game("v13-mix", 2, 16, rs, None).expect("game"));
    for step in 0..80usize {
        if matches!(state.phase, GamePhase::GameOver { .. }) {
            break;
        }
        let la = get_legal_actions(&state, 32);
        assert_ne!(la, []);
        apply_action_mut(&mut state, la[step % la.len()]).expect("legal");
        assert_eq!(validate_invariants(&state), Vec::<String>::new());
    }
    let _ = (SanctuaryTarget::None, BoardTopology::Open);
}

#[test]
fn power_fizzle_clears_side_hustle_followup() {
    let rs = RulesetSpec {
        side_hustle: SideHustleMode::LuckOnly,
        ..RulesetSpec::canonical()
    };
    let mut state =
        advance_past_setup(create_game("v13-fizzle-sh", 2, 16, rs, None).expect("game"));
    // Empty both draw and discard piles so Luck has no legal actions and must fizzle.
    let active = usize::from(state.active_player_index);
    let luck_card = state
        .cards
        .iter()
        .find(|c| c.powers.contains(&Power::Luck))
        .expect("luck card")
        .id;
    if !state.players[active].hand.contains(&luck_card) {
        let old = state.players[active].hand[0];
        state.players[active].hand[0] = luck_card;
        let _ = old;
    }
    state.draw_pile.clear();
    state.discard_pile.clear();
    let other_power = {
        let ps = state.card(luck_card).powers;
        if ps[0] == Power::Luck { ps[1] } else { ps[0] }
    };
    state.side_hustle_followup = Some((luck_card, other_power, Power::Luck.bit()));
    let src = lablife_rules::types::PowerSourceKey::Played(luck_card);
    state.phase = GamePhase::ResolvePower {
        pending: lablife_rules::types::PendingPowerContext {
            power: Power::Luck,
            source_key: src,
            chain_sources: vec![src],
            chain_powers_mask: Power::Luck.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };

    apply_action_mut(&mut state, GameAction::PowerFizzle).expect("fizzle legal when piles empty");
    assert_eq!(
        state.side_hustle_followup, None,
        "PowerFizzle must clear side_hustle_followup so fizzled powers never grant a free follow-up"
    );
    assert_eq!(state.telemetry.side_hustle_triggers, 0);
}
