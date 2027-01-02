use crate::engine::{apply_action, create_game, get_legal_actions, validate_invariants};
use crate::session::GameSession;
use crate::types::{
    BoardTopology, CardDef, ChaptersMode, CharmMode, CommandMode, DefenseSlot, ExplorerState,
    Facing, FreshHexMode, GamePhase, GameState, GoalSwapMode, HazardMoveMode, HexCoord, LuckMode,
    PhilosophyMode, PlacedCard, PlayerState, Portal, Power, RulesetSpec, SanctuaryScope,
    SideHustleMode, StealthMode, TilePos, default_canonical_deck,
};
use lablife_core::DeckGenerationConfig;
use proptest::prelude::*;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

fn shared_test_deck() -> Arc<[CardDef]> {
    static DECK: OnceLock<Arc<[CardDef]>> = OnceLock::new();
    DECK.get_or_init(|| {
        default_canonical_deck("proptest-canonical", DeckGenerationConfig::default())
            .expect("canonical deck")
            .0
    })
    .clone()
}

fn assert_player_state_eq(got: &PlayerState, expected: &PlayerState, ctx: &str) {
    let PlayerState {
        id,
        score,
        goal_card_id,
        hand,
        hand_known_by,
        explorer,
        last_score_change_turn,
        sabotage_immune_until_turn,
        perimeter_shield_coord,
        perimeter_shield_until_turn,
        shielded_card_id,
        card_shield_until_turn,
        chapters_completed,
    } = expected;
    assert_eq!(got.id, *id, "{ctx}: id");
    assert_eq!(got.score, *score, "{ctx}: score");
    assert_eq!(got.goal_card_id, *goal_card_id, "{ctx}: goal_card_id");
    assert_eq!(got.hand, *hand, "{ctx}: hand");
    assert_eq!(got.hand_known_by, *hand_known_by, "{ctx}: hand_known_by");
    assert_eq!(got.explorer, *explorer, "{ctx}: explorer");
    assert_eq!(
        got.last_score_change_turn, *last_score_change_turn,
        "{ctx}: last_score_change_turn"
    );
    assert_eq!(
        got.sabotage_immune_until_turn, *sabotage_immune_until_turn,
        "{ctx}: sabotage_immune_until_turn"
    );
    assert_eq!(
        got.perimeter_shield_coord, *perimeter_shield_coord,
        "{ctx}: perimeter_shield_coord"
    );
    assert_eq!(
        got.perimeter_shield_until_turn, *perimeter_shield_until_turn,
        "{ctx}: perimeter_shield_until_turn"
    );
    assert_eq!(
        got.shielded_card_id, *shielded_card_id,
        "{ctx}: shielded_card_id"
    );
    assert_eq!(
        got.card_shield_until_turn, *card_shield_until_turn,
        "{ctx}: card_shield_until_turn"
    );
    assert_eq!(
        got.chapters_completed, *chapters_completed,
        "{ctx}: chapters_completed"
    );
}

fn assert_game_state_eq(
    got: &GameState,
    expected: &GameState,
    extra_coords: &[HexCoord],
    ctx: &str,
) {
    let GameState {
        rng_state,
        ruleset,
        target_points,
        cards,
        deck_power_counts,
        draw_pile,
        discard_pile,
        board,
        players,
        active_player_index,
        turn,
        turn_moved,
        turn_played_card,
        pending_hand_trim,
        bonus_move_steps,
        turn_start_score,
        turn_raw_score_delta,
        turn_scored_positive,
        move_start_had_safe_path,
        move_start_had_safe_neg_path,
        turn_scored_coords,
        pending_chapter_pivots,
        side_hustle_followup,
        phase,
        telemetry,
    } = expected;

    assert_eq!(got.rng_state, *rng_state, "{ctx}: rng_state");
    assert_eq!(*got.ruleset, **ruleset, "{ctx}: ruleset");
    assert_eq!(got.target_points, *target_points, "{ctx}: target_points");
    assert_eq!(*got.cards, **cards, "{ctx}: cards");
    assert_eq!(
        got.deck_power_counts, *deck_power_counts,
        "{ctx}: deck_power_counts"
    );
    assert_eq!(got.draw_pile, *draw_pile, "{ctx}: draw_pile");
    assert_eq!(got.discard_pile, *discard_pile, "{ctx}: discard_pile");
    assert_eq!(got.board, *board, "{ctx}: board");
    for q in -12i16..=12 {
        for r in -12i16..=12 {
            let c = HexCoord::new(q, r);
            assert_eq!(got.board.get(&c), board.get(&c), "{ctx}: board.get({c:?})");
            assert_eq!(
                got.board.contains_key(&c),
                board.contains_key(&c),
                "{ctx}: board.contains_key({c:?})"
            );
        }
    }
    for &c in extra_coords {
        assert_eq!(
            got.board.get(&c),
            board.get(&c),
            "{ctx}: extra board.get({c:?})"
        );
    }
    assert_eq!(got.players.len(), players.len(), "{ctx}: players.len");
    for (i, (gp, ep)) in got.players.iter().zip(players.iter()).enumerate() {
        assert_player_state_eq(gp, ep, &format!("{ctx}: player[{i}]"));
    }
    assert_eq!(
        got.active_player_index, *active_player_index,
        "{ctx}: active_player_index"
    );
    assert_eq!(got.turn, *turn, "{ctx}: turn");
    assert_eq!(got.turn_moved, *turn_moved, "{ctx}: turn_moved");
    assert_eq!(
        got.turn_played_card, *turn_played_card,
        "{ctx}: turn_played_card"
    );
    assert_eq!(
        got.pending_hand_trim, *pending_hand_trim,
        "{ctx}: pending_hand_trim"
    );
    assert_eq!(
        got.bonus_move_steps, *bonus_move_steps,
        "{ctx}: bonus_move_steps"
    );
    assert_eq!(
        got.turn_start_score, *turn_start_score,
        "{ctx}: turn_start_score"
    );
    assert_eq!(
        got.turn_raw_score_delta, *turn_raw_score_delta,
        "{ctx}: turn_raw_score_delta"
    );
    assert_eq!(
        got.turn_scored_positive, *turn_scored_positive,
        "{ctx}: turn_scored_positive"
    );
    assert_eq!(
        got.move_start_had_safe_path, *move_start_had_safe_path,
        "{ctx}: move_start_had_safe_path"
    );
    assert_eq!(
        got.move_start_had_safe_neg_path, *move_start_had_safe_neg_path,
        "{ctx}: move_start_had_safe_neg_path"
    );
    assert_eq!(
        got.turn_scored_coords, *turn_scored_coords,
        "{ctx}: turn_scored_coords"
    );
    assert_eq!(
        got.pending_chapter_pivots, *pending_chapter_pivots,
        "{ctx}: pending_chapter_pivots"
    );
    assert_eq!(
        got.side_hustle_followup, *side_hustle_followup,
        "{ctx}: side_hustle_followup"
    );
    assert_eq!(got.phase, *phase, "{ctx}: phase");
    assert_eq!(got.telemetry, *telemetry, "{ctx}: telemetry");
}

fn arb_sanctuary_scope() -> impl Strategy<Value = SanctuaryScope> {
    prop_oneof![
        Just(SanctuaryScope::SelfOrPerimeter),
        Just(SanctuaryScope::SelfAndPerimeter),
        Just(SanctuaryScope::CardOnly),
        Just(SanctuaryScope::SelfOrCard),
        Just(SanctuaryScope::SelfAndCard),
    ]
}

fn arb_luck_mode() -> impl Strategy<Value = LuckMode> {
    prop_oneof![
        Just(LuckMode::Draw3Keep3),
        Just(LuckMode::Draw2Keep3),
        Just(LuckMode::ReplaceHand),
    ]
}

fn arb_philosophy_mode() -> impl Strategy<Value = PhilosophyMode> {
    prop_oneof![
        Just(PhilosophyMode::DiscardBlindTop),
        Just(PhilosophyMode::DiscardDraw2Pick1),
        Just(PhilosophyMode::DiscardDraw1Hand),
        Just(PhilosophyMode::KeepGoalHand),
    ]
}

fn arb_defense_slot() -> impl Strategy<Value = DefenseSlot> {
    prop_oneof![
        (arb_luck_mode(), arb_philosophy_mode())
            .prop_map(|(luck, philosophy)| DefenseSlot::None { luck, philosophy }),
        (
            arb_sanctuary_scope(),
            arb_luck_mode(),
            arb_philosophy_mode()
        )
            .prop_map(|(sanctuary, luck, philosophy)| DefenseSlot::KnowHow {
                sanctuary,
                luck,
                philosophy,
            }),
        (arb_sanctuary_scope(), arb_philosophy_mode()).prop_map(|(sanctuary, philosophy)| {
            DefenseSlot::Luck {
                sanctuary,
                philosophy,
            }
        }),
        (arb_sanctuary_scope(), arb_luck_mode())
            .prop_map(|(sanctuary, luck)| { DefenseSlot::Philosophy { sanctuary, luck } }),
    ]
}

fn arb_ruleset() -> impl Strategy<Value = RulesetSpec> {
    let p1 = (
        prop_oneof![Just(BoardTopology::Open), Just(BoardTopology::Playmat18)],
        prop_oneof![Just(HazardMoveMode::Stop), Just(HazardMoveMode::Ricochet)],
        prop_oneof![Just(FreshHexMode::Off), Just(FreshHexMode::OncePerTurn)],
        prop_oneof![
            Just(GoalSwapMode::BlindTop),
            Just(GoalSwapMode::Draw2Pick1),
            Just(GoalSwapMode::Draw1PickHand),
            Just(GoalSwapMode::KeepGoalHand),
        ],
        arb_defense_slot(),
    );
    let p2 = (
        prop_oneof![
            Just(CommandMode::Canon5),
            Just(CommandMode::Canon3),
            Just(CommandMode::Hijack3),
        ],
        prop_oneof![
            Just(StealthMode::WhiteOnly),
            Just(StealthMode::WhiteOrSameCard),
            Just(StealthMode::SameCardOnly),
            Just(StealthMode::LocalTeleport),
        ],
        prop_oneof![
            Just(CharmMode::FlipOnly),
            Just(CharmMode::PeekAndSwap),
            Just(CharmMode::FlipAndPeek),
        ],
        prop_oneof![
            Just(ChaptersMode::Off),
            Just(ChaptersMode::Midlife50),
            Just(ChaptersMode::LateTwist66),
            Just(ChaptersMode::ThreeAct3366),
        ],
        prop_oneof![
            Just(SideHustleMode::Off),
            Just(SideHustleMode::LuckOnly),
            Just(SideHustleMode::KnowHowOnly),
            Just(SideHustleMode::GreedOnly),
        ],
        any::<bool>(),
    );
    (p1, p2).prop_map(
        |(
            (board, hazard_move, fresh_hex, goal_swap, defense),
            (command, stealth, charm, chapters, side_hustle, greed_reinvention),
        )| RulesetSpec {
            board,
            hazard_move,
            fresh_hex,
            goal_swap,
            defense,
            command,
            stealth,
            charm,
            chapters,
            side_hustle,
            greed_reinvention,
        },
    )
}

#[test]
fn game_state_and_player_state_copy_from_dirty_buffer_oracle() {
    let deck_a = shared_test_deck();
    let deck_b = default_canonical_deck("copy-oracle-deck-b", DeckGenerationConfig::default())
        .expect("deck b")
        .0;

    let rs1 = RulesetSpec {
        chapters: ChaptersMode::ThreeAct3366,
        side_hustle: SideHustleMode::LuckOnly,
        stealth: StealthMode::LocalTeleport,
        charm: CharmMode::PeekAndSwap,
        defense: DefenseSlot::Philosophy {
            sanctuary: SanctuaryScope::SelfAndCard,
            luck: LuckMode::ReplaceHand,
        },
        ..RulesetSpec::canonical()
    };
    let rs2 = RulesetSpec {
        board: BoardTopology::Playmat18,
        goal_swap: GoalSwapMode::Draw1PickHand,
        charm: CharmMode::FlipAndPeek,
        ..RulesetSpec::canonical()
    };

    let mut s1 = create_game("copy-s1", 3, 18, rs1, Some(deck_a.clone())).expect("s1");
    let mut s2 = create_game("copy-s2", 4, 16, rs2, Some(deck_b)).expect("s2");
    let s3 = create_game("copy-s3", 3, 12, RulesetSpec::canonical(), Some(deck_a)).expect("s3");

    let c_over = HexCoord::new(15, -14);
    let c_neg = HexCoord::new(-12, -12);
    let c_pos = HexCoord::new(11, 11);
    let shielded_id = s1.draw_pile.remove(0);
    s1.board.insert(
        HexCoord::new(0, 0),
        PlacedCard::new(shielded_id, HexCoord::ORIGIN, 3),
    );
    s1.board
        .insert(c_neg, PlacedCard::new(s1.draw_pile.remove(0), c_neg, 5));
    s1.board
        .insert(c_over, PlacedCard::new(s1.draw_pile.remove(0), c_over, 2));
    s1.discard_pile.push(s1.draw_pile.remove(0));
    s1.pending_chapter_pivots = 0b0101;
    s1.side_hustle_followup = Some((12, Power::Curiosity, Power::Luck.bit()));
    s1.turn_scored_coords = vec![(0, HexCoord::ORIGIN), (1, c_neg)];
    s1.turn_moved = true;
    s1.turn_played_card = true;
    s1.pending_hand_trim = true;
    s1.bonus_move_steps = 2;
    s1.turn_start_score = 4;
    s1.turn_raw_score_delta = -2;
    s1.turn_scored_positive = true;
    s1.move_start_had_safe_path = true;
    s1.turn = 17;
    s1.active_player_index = 2;
    s1.telemetry.reshuffles = 3;
    s1.telemetry.sanctuary_card_uses = 2;
    s1.telemetry.charm_peeks = 1;
    s1.telemetry.charm_swaps = 1;
    s1.players[0].score = 11;
    s1.players[0].goal_card_id = Some(s1.draw_pile.remove(0));
    s1.players[0].hand_known_by = vec![0b010; s1.players[0].hand.len()];
    s1.players[0].explorer = Some(ExplorerState {
        pos: TilePos {
            coord: HexCoord::ORIGIN,
            world_edge: 2,
            portal: Portal::Outer,
        },
        facing: Facing::Out,
    });
    s1.players[0].last_score_change_turn = 15;
    s1.players[0].sabotage_immune_until_turn = 22;
    s1.players[0].perimeter_shield_coord = Some(c_neg);
    s1.players[0].perimeter_shield_until_turn = 21;
    s1.players[0].shielded_card_id = Some(shielded_id);
    s1.players[0].card_shield_until_turn = 20;
    s1.players[0].chapters_completed = 2;

    s2.board
        .insert(c_pos, PlacedCard::new(s2.draw_pile.remove(0), c_pos, 4));
    s2.players[2].chapters_completed = 1;

    let extra_coords = [c_over, HexCoord::new(-15, 14), c_neg, c_pos];
    let mut dst = s1.clone();
    for (label, src) in [
        ("s1->s2 (3->4 seats, different deck Arc)", &s2),
        ("s2->s1 (4->3 seats, heavy shields + known_by)", &s1),
        ("s1->s3 (3->3 seats SAME-LEN dirty clear)", &s3),
        ("s3->s1 (3->3 seats SAME-LEN dirty repopulate)", &s1),
    ] {
        dst.copy_from(src);
        assert_game_state_eq(&dst, src, &extra_coords, label);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn random_legal_games_preserve_all_invariants_unconditionally(
        ruleset in arb_ruleset(),
        players in 2usize..=6usize,
        target in 10i16..=24i16,
        seed_val in any::<u64>(),
        action_seed in any::<u64>(),
    ) {
        let deck = shared_test_deck();
        let seed_str = format!("prop-{seed_val:x}");
        let mut state = create_game(&seed_str, players, target, ruleset, Some(deck))
            .expect("create_game");
        prop_assert!(validate_invariants(&state).is_empty());

        let mut rng = action_seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        for step in 0..320usize {
            if matches!(state.phase, GamePhase::GameOver { .. }) {
                break;
            }
            let legal = get_legal_actions(&state, 64);
            prop_assert!(
                !legal.is_empty(),
                "non-terminal state at step {step} (phase {:?}) had zero legal actions",
                state.phase
            );
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let act = legal[(rng as usize) % legal.len()];
            match apply_action(&state, act) {
                Ok(next) => state = next,
                Err(err) => prop_assert!(false, "legal action {act:?} failed at step {step}: {err:?}"),
            }
            let violations = validate_invariants(&state);
            prop_assert!(
                violations.is_empty(),
                "invariant violation at step {step} after {act:?}: {violations:?}"
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn game_session_replay_from_round_trips_randomly(
        ruleset in arb_ruleset(),
        players in 2usize..=6usize,
        target in 10i16..=20i16,
        seed_val in any::<u64>(),
        action_seed in any::<u64>(),
    ) {
        let deck = shared_test_deck();
        let names: Vec<String> = (0..players).map(|i| format!("P{}", i + 1)).collect();
        let mut session = GameSession::new(
            format!("prop-sess-{seed_val:x}"),
            names.clone(),
            target,
            ruleset,
            Some(deck.clone()),
            HashMap::new(),
        )
        .expect("create session");

        let mut rng = action_seed.wrapping_add(0x517c_c1b7_2722_0a95);
        for _ in 0..90usize {
            if session.is_game_over() {
                break;
            }
            let legal = session.legal_actions(64);
            prop_assert!(!legal.is_empty());
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let act = legal[(rng as usize) % legal.len()];
            session.apply(act).expect("apply legal");
        }

        let replay = session.to_replay();
        let replayed = GameSession::replay_from(&replay, Some(names), Some(deck))
            .expect("replay_from");
        assert_game_state_eq(replayed.state(), session.state(), &[], "proptest replay");
        prop_assert_eq!(replayed.action_log(), session.action_log());
        prop_assert_eq!(replayed.events(), session.events());
    }
}
