use crate::engine::{apply_action, create_game, get_legal_actions, validate_invariants};
use crate::session::GameSession;
use crate::types::{
    ActiveMoveContext, AfterMove, AvatarAbility, CardDef, ChaptersMode, CommandMode,
    ConnectivityMode, CreativityMode, DeckExhaustionMode, DevianceMode, ExplorerState, Facing,
    FaithMode, FreshHexMode, GamePhase, GameState, GoalSwapMode, HazardMoveMode, HexCoord,
    KnowHowMode, LuckMode, MarketMode, OverdriveMode, PlacedCard, PlacementOverflowMode,
    PlayerState, PlaymatRimMode, Portal, Power, RulesetConfig, SanctuaryMode, SideHustleMode,
    TilePos, TurnOrderMode, TwoPlayerMode, VoidBehavior, VoidOnEmptyDeck, default_canonical_deck,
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
        explorer,
        last_score_change_turn,
        avatar_ability,
        avatar_charges,
        ward_until_turn,
        sabotage_immune_until_turn,
        perimeter_shield_coord,
        perimeter_shield_until_turn,
        perimeter_protects_inhabitants,
        chapters_completed,
    } = expected;
    assert_eq!(got.id, *id, "{ctx}: id");
    assert_eq!(got.score, *score, "{ctx}: score");
    assert_eq!(got.goal_card_id, *goal_card_id, "{ctx}: goal_card_id");
    assert_eq!(got.hand, *hand, "{ctx}: hand");
    assert_eq!(got.explorer, *explorer, "{ctx}: explorer");
    assert_eq!(
        got.last_score_change_turn, *last_score_change_turn,
        "{ctx}: last_score_change_turn"
    );
    assert_eq!(got.avatar_ability, *avatar_ability, "{ctx}: avatar_ability");
    assert_eq!(got.avatar_charges, *avatar_charges, "{ctx}: avatar_charges");
    assert_eq!(
        got.ward_until_turn, *ward_until_turn,
        "{ctx}: ward_until_turn"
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
        got.perimeter_protects_inhabitants, *perimeter_protects_inhabitants,
        "{ctx}: perimeter_protects_inhabitants"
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
        sudden_death,
        turn_moved,
        turn_played_card,
        turn_used_avatar,
        pending_hand_trim,
        bonus_move_steps,
        turn_start_score,
        turn_raw_score_delta,
        turn_scored_positive,
        move_start_had_safe_path,
        move_start_had_safe_neg_path,
        turn_scored_coords,
        crossroads_cards,
        market_cards,
        market_blind_streak,
        pending_chapter_pivots,
        is_twin_explorers,
        final_round_triggered,
        side_hustle_followup,
        paused_move,
        deferred_greed_depth,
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
    // Explicitly probe BoardMap O(1) grid + overflow lookups across the full grid and extra coords
    // so stale `grid` slots after `BoardMap::copy_from` cannot hide behind `entries` equality.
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
    assert_eq!(got.sudden_death, *sudden_death, "{ctx}: sudden_death");
    assert_eq!(got.turn_moved, *turn_moved, "{ctx}: turn_moved");
    assert_eq!(
        got.turn_played_card, *turn_played_card,
        "{ctx}: turn_played_card"
    );
    assert_eq!(
        got.turn_used_avatar, *turn_used_avatar,
        "{ctx}: turn_used_avatar"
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
        got.crossroads_cards, *crossroads_cards,
        "{ctx}: crossroads_cards"
    );
    assert_eq!(got.market_cards, *market_cards, "{ctx}: market_cards");
    assert_eq!(
        got.market_blind_streak, *market_blind_streak,
        "{ctx}: market_blind_streak"
    );
    assert_eq!(
        got.pending_chapter_pivots, *pending_chapter_pivots,
        "{ctx}: pending_chapter_pivots"
    );
    assert_eq!(
        got.is_twin_explorers, *is_twin_explorers,
        "{ctx}: is_twin_explorers"
    );
    assert_eq!(
        got.final_round_triggered, *final_round_triggered,
        "{ctx}: final_round_triggered"
    );
    assert_eq!(
        got.side_hustle_followup, *side_hustle_followup,
        "{ctx}: side_hustle_followup"
    );
    assert_eq!(got.paused_move, *paused_move, "{ctx}: paused_move");
    assert_eq!(
        got.deferred_greed_depth, *deferred_greed_depth,
        "{ctx}: deferred_greed_depth"
    );
    assert_eq!(got.phase, *phase, "{ctx}: phase");
    assert_eq!(got.telemetry, *telemetry, "{ctx}: telemetry");
}

fn arb_ruleset() -> impl Strategy<Value = RulesetConfig> {
    let part1 = (
        prop_oneof![
            Just(TurnOrderMode::MoveThenPlay),
            Just(TurnOrderMode::PlayThenMove),
            Just(TurnOrderMode::ChoicePerTurn),
        ],
        prop_oneof![
            Just((0i16, -1i16, -1i16)),
            Just((-1, -1, 0)),
            Just((-1, -1, -1)),
            Just((-1, 0, 0)),
        ],
        prop_oneof![
            Just(VoidBehavior::ReplaceGoal),
            Just(VoidBehavior::KeepGoal),
            Just(VoidBehavior::OptionalSwap),
        ],
        prop_oneof![
            Just(GoalSwapMode::BlindTop),
            Just(GoalSwapMode::Draw2Pick1),
            Just(GoalSwapMode::Crossroads3),
        ],
        prop_oneof![
            Just(HazardMoveMode::StopOnHazard),
            Just(HazardMoveMode::RicochetWallsStopVoid),
            Just(HazardMoveMode::Ricochet),
        ],
        prop_oneof![
            Just(LuckMode::DiscardAndDraw),
            Just(LuckMode::Draw2Keep3),
            Just(LuckMode::Draw3Keep3),
            Just(LuckMode::TopDeckPower),
            Just(LuckMode::Sanctuary),
        ],
    );
    let part2 = (
        prop_oneof![
            Just((KnowHowMode::RemoveOnly, DevianceMode::SwapCards)),
            Just((KnowHowMode::RemoveAndDraw, DevianceMode::SwapCards)),
            Just((KnowHowMode::Sanctuary, DevianceMode::SwapCards)),
            Just((KnowHowMode::RemoveOnly, DevianceMode::Sanctuary)),
        ],
        prop_oneof![
            Just(SanctuaryMode::SelfOnly),
            Just(SanctuaryMode::PerimeterOnly),
            Just(SanctuaryMode::SelfAndPerimeter),
            Just(SanctuaryMode::PerimeterAndInhabitants),
            Just(SanctuaryMode::SelfOrPerimeter),
        ],
        prop_oneof![
            Just((CommandMode::Canonical, 5u8)),
            Just((CommandMode::Canonical, 3u8)),
            Just((CommandMode::PositionalOnly, 5u8)),
            Just((CommandMode::PositionalOnly, 3u8)),
            Just((CommandMode::HijackScore, 3u8)),
        ],
        prop_oneof![
            Just(DeckExhaustionMode::ReshuffleDiscard),
            Just(DeckExhaustionMode::ReshuffleThenSuddenDeath),
            Just(DeckExhaustionMode::NoReshuffleDraw),
            Just(DeckExhaustionMode::SuddenDeathOnly),
            Just(DeckExhaustionMode::ArmageddonOnly),
            Just(DeckExhaustionMode::SuddenDeathOrArmageddon),
        ],
        prop_oneof![
            Just(FreshHexMode::Off),
            Just(FreshHexMode::OncePerTurn),
            Just(FreshHexMode::ExcludeTurnStart),
        ],
        (any::<bool>(), any::<bool>()),
    );
    let part3 = (
        any::<bool>(),
        prop_oneof![
            Just(ChaptersMode::Off),
            Just(ChaptersMode::Midlife50),
            Just(ChaptersMode::LateTwist66),
            Just(ChaptersMode::ThreeAct33_66),
        ],
        prop_oneof![
            Just(SideHustleMode::Off),
            Just(SideHustleMode::LuckOnly),
            Just(SideHustleMode::KnowHowOnly),
            Just(SideHustleMode::GreedOnly),
        ],
        any::<bool>(),
        any::<bool>(),
    );
    let part4 = (
        prop_oneof![
            Just(MarketMode::BlindDeck),
            Just(MarketMode::Open2),
            Just(MarketMode::Open3),
        ],
        prop_oneof![
            Just(CreativityMode::BoardOnly),
            Just(CreativityMode::BoardOrMarket),
        ],
        prop_oneof![
            Just(FaithMode::OwnGoalOnly),
            Just(FaithMode::TableGoalFallback),
        ],
        prop_oneof![
            Just(TwoPlayerMode::Standard),
            Just(TwoPlayerMode::TwinExplorersMin),
            Just(TwoPlayerMode::TwinExplorersSum),
        ],
    );
    let part5 = (
        prop_oneof![
            Just(ConnectivityMode::TouchedOnly),
            Just(ConnectivityMode::AllCards),
            Just(ConnectivityMode::SingleComponent),
        ],
        prop_oneof![
            Just(OverdriveMode::None),
            Just(OverdriveMode::BonusMatchPoint),
            Just(OverdriveMode::LowerTargetByTwo),
        ],
        3u8..=6u8,
        prop_oneof![
            Just(PlacementOverflowMode::ReplaceToDiscard),
            Just(PlacementOverflowMode::Stack),
        ],
        prop_oneof![Just(None), Just(Some(2i16)), Just(Some(3i16))],
        prop_oneof![
            Just(PlaymatRimMode::Full18Loops),
            Just(PlaymatRimMode::Half9Loops),
            Just(PlaymatRimMode::SixLoops),
        ],
    );
    let part6 = (
        0u8..=2u8,
        0u8..=2u8,
        any::<bool>(),
        prop_oneof![Just(None), Just(Some(1u8)), Just(Some(2u8))],
        prop_oneof![
            Just(VoidOnEmptyDeck::KeepGoal),
            Just(VoidOnEmptyDeck::DrawDiscard),
            Just(VoidOnEmptyDeck::NoGoal),
        ],
        // Continuously fuzz disabled_powers subsets (none, single, small subset, arbitrary mask, all-disabled)
        prop_oneof![
            2 => Just(0u16),
            2 => (0usize..Power::ALL.len()).prop_map(|i| Power::ALL[i].bit()),
            3 => any::<u16>().prop_filter("non-empty disabled_powers subset", |m| *m != 0),
            1 => Just(u16::MAX),
        ],
    );

    (part1, part2, part3, part4, part5, part6).prop_map(
        |(
            (turn_order, (mm, de, vp), void_behavior, goal_swap, hazard_move, luck),
            ((kh, dev), sanc_mode, (cmd_mode, cmd_steps), deck_mode, fresh_hex, (opt_pow, playmat)),
            (greed_reinv, chapters_mode, side_hustle, last_lap, mid_stride),
            (market_mode, creativity_mode, faith_mode, two_player_mode),
            (
                connectivity_mode,
                overdrive_mode,
                initial_hand_size,
                overflow_mode,
                radius_limit,
                rim_mode,
            ),
            (
                avatar_charges,
                sabotage_cooldown,
                cmd_win_other,
                greed_limit,
                void_empty,
                disabled_powers_mask,
            ),
        )| {
            let (kh, dev) = if luck == LuckMode::Sanctuary {
                (
                    if kh == KnowHowMode::Sanctuary {
                        KnowHowMode::RemoveOnly
                    } else {
                        kh
                    },
                    DevianceMode::SwapCards,
                )
            } else {
                (kh, dev)
            };
            let goal_swap =
                if market_mode != MarketMode::BlindDeck && goal_swap == GoalSwapMode::Crossroads3 {
                    GoalSwapMode::Draw2Pick1
                } else {
                    goal_swap
                };
            let creativity_mode = if market_mode == MarketMode::BlindDeck
                && creativity_mode == CreativityMode::BoardOrMarket
            {
                CreativityMode::BoardOnly
            } else {
                creativity_mode
            };
            let playmat_rim_mode = if playmat {
                let eff_r = radius_limit.unwrap_or(crate::hex::INFINITE_PLAYMAT_RADIUS);
                if rim_mode == PlaymatRimMode::SixLoops && eff_r % 2 == 0 {
                    PlaymatRimMode::Half9Loops
                } else {
                    rim_mode
                }
            } else {
                PlaymatRimMode::Full18Loops
            };
            let cfg = RulesetConfig {
                turn_order_mode: turn_order,
                match_points: 3,
                mismatch_points: mm,
                dead_end_penalty: de,
                void_points: vp,
                initial_hand_size,
                connectivity_mode,
                command_can_win_on_other_turn: cmd_win_other,
                void_behavior,
                void_on_empty_deck: void_empty,
                goal_swap_mode: goal_swap,
                hazard_move_mode: hazard_move,
                luck_mode: luck,
                know_how_mode: kh,
                deviance_mode: dev,
                sanctuary_mode: sanc_mode,
                command_mode: cmd_mode,
                command_steps: cmd_steps,
                deck_exhaustion_mode: deck_mode,
                fresh_hex_mode: fresh_hex,
                optional_power: opt_pow,
                placement_overflow_mode: overflow_mode,
                board_radius_limit: radius_limit,
                infinite_playmat: playmat,
                playmat_rim_mode,
                overdrive_mode,
                avatar_ability_charges: avatar_charges,
                sabotage_cooldown_turns: sabotage_cooldown,
                greed_chain_limit: greed_limit,
                greed_reinvention: greed_reinv,
                chapters_mode,
                side_hustle_mode: side_hustle,
                last_lap_finale: last_lap,
                mid_stride_play: mid_stride,
                market_mode,
                creativity_mode,
                faith_mode,
                two_player_mode,
                disabled_powers_mask,
                ..RulesetConfig::canonical()
            };
            crate::types::RulesetSpec::try_from_config(&cfg)
                .expect("arb_ruleset must produce valid RulesetSpec")
                .to_config()
        },
    )
}

#[test]
fn game_state_and_player_state_copy_from_dirty_buffer_oracle() {
    let deck_a = shared_test_deck();
    let deck_b = default_canonical_deck("copy-oracle-deck-b", DeckGenerationConfig::default())
        .expect("deck b")
        .0;

    let mut rs1 = RulesetConfig::canonical();
    rs1.market_mode = MarketMode::Open3;
    rs1.chapters_mode = ChaptersMode::ThreeAct33_66;
    rs1.mid_stride_play = true;
    rs1.side_hustle_mode = SideHustleMode::LuckOnly;
    rs1.placement_overflow_mode = PlacementOverflowMode::Stack;
    rs1.avatar_ability_charges = 2;

    let mut rs2 = RulesetConfig::canonical();
    rs2.two_player_mode = TwoPlayerMode::TwinExplorersSum;
    rs2.void_behavior = VoidBehavior::OptionalSwap;
    rs2.goal_swap_mode = GoalSwapMode::Crossroads3;
    rs2.overdrive_mode = OverdriveMode::LowerTargetByTwo;

    let mut rs3 = RulesetConfig::canonical();
    rs3.connectivity_mode = ConnectivityMode::AllCards;
    rs3.infinite_playmat = true;

    let mut s1 = create_game("copy-s1", 3, 18, rs1, Some(deck_a.clone())).expect("s1");
    let mut s2 = create_game("copy-s2", 2, 16, rs2, Some(deck_b)).expect("s2");
    let mut s3 = create_game("copy-s3", 5, 14, rs3, Some(deck_a.clone())).expect("s3");
    let s4 = create_game("copy-s4", 3, 12, RulesetConfig::canonical(), Some(deck_a)).expect("s4");

    // Heavily populate heterogeneous optional/dynamic fields across s1, s2, s3.
    let c_over = HexCoord::new(15, -14);
    let c_neg = HexCoord::new(-12, -12);
    let c_pos = HexCoord::new(11, 11);
    let mut stacked = PlacedCard::new(s1.draw_pile.remove(0), HexCoord::new(0, 0), 3);
    stacked.push_under_front(s1.draw_pile.remove(0));
    stacked.push_under_front(s1.draw_pile.remove(0));
    s1.board.insert(HexCoord::new(0, 0), stacked);
    s1.board
        .insert(c_neg, PlacedCard::new(s1.draw_pile.remove(0), c_neg, 5));
    s1.board
        .insert(c_over, PlacedCard::new(s1.draw_pile.remove(0), c_over, 2));
    s1.discard_pile.push(s1.draw_pile.remove(0));
    s1.paused_move = Some(ActiveMoveContext {
        target_player_id: 1,
        controller_player_id: 0,
        steps_remaining: 4,
        after_move: AfterMove::EndTurn,
    });
    s1.pending_chapter_pivots = 0b0101;
    s1.side_hustle_followup = Some((12, Power::Curiosity, Power::Luck.bit()));
    s1.deferred_greed_depth = Some(2);
    s1.turn_scored_coords = vec![(0, HexCoord::new(0, 0)), (1, c_neg)];
    s1.sudden_death = true;
    s1.turn_moved = true;
    s1.turn_played_card = true;
    s1.turn_used_avatar = true;
    s1.pending_hand_trim = true;
    s1.bonus_move_steps = 2;
    s1.turn_start_score = 4;
    s1.turn_raw_score_delta = -2;
    s1.turn_scored_positive = true;
    s1.move_start_had_safe_path = true;
    s1.move_start_had_safe_neg_path = true;
    s1.market_blind_streak = 2;
    s1.final_round_triggered = true;
    s1.turn = 17;
    s1.active_player_index = 2;
    s1.telemetry.reshuffles = 3;
    s1.telemetry.mid_stride_pauses = 4;
    s1.players[0].score = 11;
    s1.players[0].goal_card_id = Some(s1.draw_pile.remove(0));
    s1.players[0].explorer = Some(ExplorerState {
        pos: TilePos {
            coord: HexCoord::new(0, 0),
            world_edge: 2,
            portal: Portal::Outer,
        },
        facing: Facing::Out,
    });
    s1.players[0].last_score_change_turn = 15;
    s1.players[0].avatar_ability = AvatarAbility::Ward;
    s1.players[0].avatar_charges = 1;
    s1.players[0].ward_until_turn = 20;
    s1.players[0].sabotage_immune_until_turn = 22;
    s1.players[0].perimeter_shield_coord = Some(c_neg);
    s1.players[0].perimeter_shield_until_turn = 21;
    s1.players[0].perimeter_protects_inhabitants = true;
    s1.players[0].chapters_completed = 2;

    // Give s2 completely different coords (including c_pos) and 4 seats (TwinExplorers).
    s2.board
        .insert(c_pos, PlacedCard::new(s2.draw_pile.remove(0), c_pos, 4));
    s2.players[2].score = -3;
    s2.players[2].chapters_completed = 1;

    // Give s3 5 seats and empty market/crossroads.
    s3.board.insert(
        HexCoord::new(1, -1),
        PlacedCard::new(s3.draw_pile.remove(0), HexCoord::new(1, -1), 1),
    );
    s3.players[4].ward_until_turn = 9;

    // Reuse a SINGLE dirty `dst` buffer across heterogeneous states, including same-len (3 -> 3)
    // and varying-len (3 -> 4 -> 5 -> 3 -> 3) transitions!
    let extra_coords = [
        c_over,
        HexCoord::new(-15, 14),
        c_neg,
        c_pos,
        HexCoord::new(1, -1),
    ];
    let mut dst = s1.clone();
    for (label, src) in [
        ("s1->s2 (3->4 seats, different deck Arc & crossroads)", &s2),
        ("s2->s3 (4->5 seats)", &s3),
        (
            "s3->s1 (5->3 seats, heavy optional fields + under_stack)",
            &s1,
        ),
        ("s1->s4 (3->3 seats SAME-LEN dirty clear!)", &s4),
        ("s4->s1 (3->3 seats SAME-LEN dirty repopulate!)", &s1),
    ] {
        dst.copy_from(src);
        let expected = src.clone();
        assert_game_state_eq(&dst, &expected, &extra_coords, label);
    }

    // Direct PlayerState::copy_from oracle reusing one dirty player across shrinking/growing hands.
    let mut dirty_p = s1.players[0].clone();
    dirty_p.hand.extend_from_slice(&[90, 91, 92, 93, 94]);
    for (label, src_p) in [
        ("dirty->clean_s4", &s4.players[0]),
        ("clean->heavy_s1", &s1.players[0]),
        ("heavy->twin_s2", &s2.players[2]),
    ] {
        dirty_p.copy_from(src_p);
        assert_player_state_eq(&dirty_p, &src_p.clone(), label);
    }
}

#[test]
fn game_session_replay_from_wave_ab_determinism() {
    let deck = shared_test_deck();
    let presets: Vec<(&str, usize, RulesetConfig)> = vec![
        ("open-market", 3, {
            let mut r = RulesetConfig::canonical();
            r.market_mode = MarketMode::Open3;
            r.creativity_mode = CreativityMode::BoardOrMarket;
            r.goal_swap_mode = GoalSwapMode::Draw2Pick1;
            r
        }),
        ("chapters-three-act", 3, {
            let mut r = RulesetConfig::canonical();
            r.chapters_mode = ChaptersMode::ThreeAct33_66;
            r.optional_power = true;
            r
        }),
        ("mid-stride", 2, {
            let mut r = RulesetConfig::canonical();
            r.mid_stride_play = true;
            r.greed_reinvention = true;
            r
        }),
        ("side-hustle-greed", 2, {
            let mut r = RulesetConfig::canonical();
            r.side_hustle_mode = SideHustleMode::GreedOnly;
            r.optional_power = true;
            r
        }),
        ("twin-explorers-sum", 2, {
            let mut r = RulesetConfig::canonical();
            r.two_player_mode = TwoPlayerMode::TwinExplorersSum;
            r.chapters_mode = ChaptersMode::Midlife50;
            r
        }),
        ("overdrive-lower-target", 2, {
            let mut r = RulesetConfig::canonical();
            r.overdrive_mode = OverdriveMode::LowerTargetByTwo;
            r.deck_exhaustion_mode = DeckExhaustionMode::ReshuffleDiscard;
            r
        }),
        ("cycle-hand-avatar", 3, {
            let mut r = RulesetConfig::canonical();
            r.avatar_ability_charges = 2;
            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            r
        }),
    ];

    for (idx, (label, players, rs)) in presets.into_iter().enumerate() {
        let names: Vec<String> = (0..players).map(|i| format!("Seat {}", i + 1)).collect();
        let mut session = GameSession::new(
            format!("wave-ab-replay-{label}"),
            names.clone(),
            14,
            rs,
            Some(deck.clone()),
            HashMap::new(),
        )
        .expect("create session");

        let mut rng = (idx as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        for _ in 0..140 {
            if session.is_game_over() {
                break;
            }
            let legal = session.legal_actions(64);
            assert!(
                !legal.is_empty(),
                "{label}: non-terminal state had 0 legal actions"
            );
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            // Bias toward avatar/pause actions when offered so CycleHand / MidStride actually execute!
            let chosen = legal
                .iter()
                .copied()
                .find(|a| {
                    matches!(
                        a,
                        crate::types::GameAction::UseAvatarAbility
                            | crate::types::GameAction::PauseMoveToPlay
                    )
                })
                .unwrap_or(legal[(rng as usize) % legal.len()]);
            session.apply(chosen).expect("apply legal action");
            assert_eq!(validate_invariants(session.state()), Vec::<String>::new());
        }

        let replay = session.to_replay().expect("export replay");
        let replayed = GameSession::replay_from(&replay, Some(names), Some(deck.clone()))
            .expect("replay_from");
        assert_game_state_eq(replayed.state(), session.state(), &[], label);
        assert_eq!(
            replayed.action_log(),
            session.action_log(),
            "{label}: action_log"
        );
        assert_eq!(replayed.events(), session.events(), "{label}: events");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// Unconditional state-machine invariant check across randomized legal action sequences
    /// covering every rule axis, 2P-6P, and running even in `--release` builds!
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
        let init_v = validate_invariants(&state);
        prop_assert!(init_v.is_empty(), "initial invariant violation: {init_v:?}");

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
            let idx = (rng as usize) % legal.len();
            let act = legal[idx];
            match apply_action(&state, act) {
                Ok(next) => state = next,
                Err(err) => prop_assert!(false, "legal action {act:?} failed at step {step}: {err:?}"),
            }

            // Unconditional invariant check (active in both debug and `--release`!).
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

    /// Verifies `GameSession::to_replay` -> `GameSession::replay_from` reproduces state and
    /// synthesized event logs bit-for-bit across randomized rulesets and 2P-6P seat counts.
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

        let replay = session.to_replay().expect("to_replay");
        let replayed = GameSession::replay_from(&replay, Some(names), Some(deck))
            .expect("replay_from");
        assert_game_state_eq(replayed.state(), session.state(), &[], "proptest replay");
        prop_assert_eq!(replayed.action_log(), session.action_log());
        prop_assert_eq!(replayed.events(), session.events());
    }
}
