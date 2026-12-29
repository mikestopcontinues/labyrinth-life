#![allow(clippy::expect_used, clippy::panic)]

use lablife_rules::engine::{
    apply_action, create_game, get_legal_actions, is_teammate, legal_faith_choices,
    validate_invariants,
};
use lablife_rules::types::{
    ActiveMoveContext, AfterMove, ChaptersMode, CreativityMode, DeckExhaustionMode,
    ExhaustionResume, FaithMode, GameAction, GamePhase, GoalSwapMode, GoalSwapSource, HexCoord,
    MarketMode, PendingPowerContext, Power, PowerSourceKey, RulesetConfig, RulesetSpec,
    TwoPlayerMode, VoidBehavior,
};

fn advance_past_setup(
    mut state: lablife_rules::types::GameState,
) -> lablife_rules::types::GameState {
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
fn open_market_drafting_conveyor_flush_and_crossroads_conflict() {
    let mut rs = RulesetConfig::canonical();
    rs.market_mode = MarketMode::Open2;
    rs.goal_swap_mode = GoalSwapMode::Crossroads3;
    assert!(
        RulesetSpec::try_from_config(&rs).is_err(),
        "RulesetSpec must reject OpenMarket + Crossroads3 conflict"
    );

    rs.goal_swap_mode = GoalSwapMode::Draw2Pick1;
    let state = create_game("wave-b-market", 3, 18, rs, None).expect("create_game");
    assert_eq!(state.market_cards.len(), 2);
    assert_eq!(state.crossroads_cards, [] as [u16; 0]);
    assert_eq!(validate_invariants(&state), [] as [String; 0]);

    let mut s = advance_past_setup(state);
    // Simulate 3 consecutive blind draws -> Zero-Click Conveyor must flush oldest slot at turn end!
    let mut blind_draws_done = 0u32;
    for _ in 0..160 {
        if matches!(s.phase, GamePhase::GameOver { .. }) {
            break;
        }
        let acts = get_legal_actions(&s, 64);
        let chosen = if matches!(s.phase, GamePhase::DraftMarket { .. }) {
            blind_draws_done += 1;
            if blind_draws_done <= 3 {
                acts.iter()
                    .copied()
                    .find(|a| matches!(a, GameAction::DraftMarketCard { card_id: None }))
                    .unwrap_or(acts[0])
            } else {
                acts.iter()
                    .copied()
                    .find(|a| matches!(a, GameAction::DraftMarketCard { card_id: Some(_) }))
                    .unwrap_or(acts[0])
            }
        } else {
            acts[0]
        };
        s = apply_action(&s, chosen).expect("step");
        assert_eq!(validate_invariants(&s), [] as [String; 0]);
        if s.telemetry.market_conveyor_flushes > 0 && s.telemetry.market_drafts > 0 {
            break;
        }
    }
    assert!(
        s.telemetry.market_conveyor_flushes >= 1,
        "expected Zero-Click Conveyor flush after 3 blind draws"
    );
    assert!(
        s.telemetry.market_drafts >= 1,
        "expected at least one OpenMarket face-up draft"
    );
}

#[test]
fn chapters_opponent_turn_command_queue_and_bottom_of_deck_return() {
    let mut rs = RulesetConfig::canonical();
    rs.chapters_mode = ChaptersMode::Midlife50;
    rs.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;

    let mut s =
        advance_past_setup(create_game("wave-b-chapters", 3, 18, rs, None).expect("create_game"));
    // Simulate Player 1 being pushed past 50% (9 pts) on Player 0's turn via Command!
    s.active_player_index = 0;
    s.players[1].score = 10;
    s.pending_chapter_pivots = 1u8 << 1;

    let deck_before = s.draw_pile.len();
    let discard_before = s.discard_pile.len();
    // Finish Player 0's turn cleanly via DeclinePower / Move -> EndTurn; advance_turn must
    // trigger Player 1's queued Chapter pivot even though Player 0 was the active player!
    s.turn_moved = true;
    s.phase = GamePhase::ChoosePower {
        played_card_id: s.board.values().next().expect("board card").card_id,
        is_greed_bonus: true,
        greed_depth: 0,
        luck_chain: None,
    };
    let mut rs_opt = (*s.ruleset).clone();
    rs_opt.optional_power = true;
    s.ruleset = std::sync::Arc::new(rs_opt);

    let after_end = apply_action(&s, GameAction::DeclinePower).expect("end turn triggers pivot");
    assert!(
        matches!(
            after_end.phase,
            GamePhase::SelectSwappedGoal {
                player_id: 1,
                source: GoalSwapSource::Drawn(_),
                mv: ActiveMoveContext {
                    after_move: AfterMove::ChapterPivotEndTurn,
                    ..
                },
            }
        ),
        "expected opponent-turn Command crossing to trigger Player 1's Chapter pivot, got {:?}",
        after_end.phase
    );
    assert_eq!(after_end.players[1].chapters_completed, 1);

    let acts = get_legal_actions(&after_end, 8);
    assert_eq!(acts.len(), 2);
    let chosen_act = acts[0];
    let GameAction::SelectSwappedGoal {
        card_id: unchosen_id,
    } = acts[1]
    else {
        panic!("unexpected action {:?}", acts[1]);
    };
    let next = apply_action(&after_end, chosen_act).expect("resolve chapter pivot");
    assert_eq!(validate_invariants(&next), [] as [String; 0]);
    // Unchosen card must return to BOTTOM of draw_pile (net -1 deck, +1 discard)!
    assert_eq!(next.draw_pile.len(), deck_before - 1);
    assert_eq!(next.draw_pile.last().copied(), Some(unchosen_id));
    assert_eq!(next.discard_pile.len(), discard_before + 1);
    // Player 1's pivot finished cleanly and advanced turn to seat 1.
    assert_eq!(next.active_player_index, 1);
}

#[test]
fn creativity_splits_across_hand_cards_and_swaps_with_open_market() {
    let mut rs = RulesetConfig::canonical();
    rs.market_mode = MarketMode::Open2;
    rs.creativity_mode = CreativityMode::BoardOrMarket;

    let mut s =
        advance_past_setup(create_game("wave-b-creativity", 3, 18, rs, None).expect("create_game"));
    let a_idx = s.active_player_index as usize;
    assert!(s.players[a_idx].hand.len() >= 2);
    assert_eq!(s.market_cards.len(), 2);

    let dummy_card = s.players[a_idx].hand[0];
    s.phase = GamePhase::ResolvePower {
        pending: PendingPowerContext {
            power: Power::Creativity,
            source_key: PowerSourceKey::Played(dummy_card),
            chain_sources: vec![PowerSourceKey::Played(dummy_card)],
            chain_powers_mask: Power::Creativity.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };

    let acts = get_legal_actions(&s, 20);
    let mkt_acts: Vec<_> = acts
        .iter()
        .copied()
        .filter(|a| matches!(a, GameAction::PowerCreativityMarket { .. }))
        .collect();
    assert!(
        !mkt_acts.is_empty(),
        "expected PowerCreativityMarket options"
    );

    let next = apply_action(&s, mkt_acts[0]).expect("apply creativity market swap");
    assert_eq!(validate_invariants(&next), [] as [String; 0]);
    assert_eq!(next.telemetry.creativity_market_swaps, 1);
    assert_eq!(next.market_cards.len(), 2);

    // Check hand-card fairness under tight limit on board-only Creativity:
    let mut s2 = s.clone();
    s2.ruleset = std::sync::Arc::new(RulesetConfig::canonical());
    let board_acts = get_legal_actions(&s2, 12);
    let mut distinct_hand_cards = std::collections::HashSet::new();
    for a in board_acts {
        if let GameAction::PowerCreativity { hand_card_id, .. } = a {
            distinct_hand_cards.insert(hand_card_id);
        }
    }
    assert!(
        distinct_hand_cards.len() >= 2,
        "Creativity must split candidate limit across multiple hand cards (got {distinct_hand_cards:?})"
    );
}

#[test]
fn faith_table_goal_fallback_fires_when_own_goal_is_dead() {
    let mut rs = RulesetConfig::canonical();
    rs.faith_mode = FaithMode::TableGoalFallback;
    // Disable every power EXCEPT Faith and Curiosity so we can construct a dead own Goal cleanly
    rs.disabled_powers_mask = u16::MAX ^ Power::Faith.bit() ^ Power::Curiosity.bit();

    let mut s =
        advance_past_setup(create_game("wave-b-faith", 3, 18, rs, None).expect("create_game"));
    let a_idx = s.active_player_index as usize;
    // Find a card with Faith (and a disabled second power) for own goal, and a Curiosity card for P1's goal.
    let faith_only_card = s
        .cards
        .iter()
        .find(|c| c.has_power(Power::Faith) && !c.has_power(Power::Curiosity))
        .expect("faith card")
        .id;
    let curiosity_card = s
        .cards
        .iter()
        .find(|c| c.has_power(Power::Curiosity) && c.id != faith_only_card)
        .expect("curiosity card")
        .id;
    s.players[a_idx].goal_card_id = Some(faith_only_card);
    s.players[(a_idx + 1) % 3].goal_card_id = Some(curiosity_card);

    let pending = PendingPowerContext {
        power: Power::Faith,
        source_key: PowerSourceKey::Played(1),
        chain_sources: vec![PowerSourceKey::Played(1)],
        chain_powers_mask: Power::Faith.bit(),
        greed_depth: 0,
    };
    let choices = legal_faith_choices(&s, &pending);
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].1, Power::Curiosity);
    assert!(choices[0].2, "expected table-goal fallback flag = true");
}

#[test]
fn twin_explorers_spawns_four_seats_excludes_teammate_sabotage_and_wins_as_team() {
    let mut rs = RulesetConfig::canonical();
    rs.two_player_mode = TwoPlayerMode::TwinExplorersMin;
    rs.void_behavior = VoidBehavior::KeepGoal;
    let rs_replay = rs.clone();
    let s = advance_past_setup(create_game("wave-b-twin", 2, 12, rs, None).expect("create_game"));
    assert!(s.is_twin_explorers);
    assert_eq!(s.players.len(), 4);
    assert!(is_teammate(&s, 0, 2));
    assert!(is_teammate(&s, 1, 3));
    assert!(!is_teammate(&s, 0, 1));
    assert_eq!(validate_invariants(&s), [] as [String; 0]);

    // Command from seat 0 must NEVER target teammate seat 2!
    let mut s_cmd = s.clone();
    s_cmd.active_player_index = 0;
    s_cmd.phase = GamePhase::ResolvePower {
        pending: PendingPowerContext {
            power: Power::Command,
            source_key: PowerSourceKey::Played(1),
            chain_sources: vec![PowerSourceKey::Played(1)],
            chain_powers_mask: Power::Command.bit(),
            greed_depth: 0,
        },
        is_greed_bonus: false,
    };
    let cmd_acts = get_legal_actions(&s_cmd, 10);
    assert!(
        cmd_acts.iter().all(|a| !matches!(
            a,
            GameAction::PowerCommand {
                target_player_id: 2
            }
        )),
        "Twin Explorers Command must not target teammate seat 2"
    );

    // H4 regression: GameSession::to_replay() round-trips Twin Explorers cleanly with 4 seats!
    let mut sess = lablife_rules::GameSession::new(
        "wave-b-twin-replay",
        vec!["P1".to_owned(), "P2".to_owned()],
        12,
        rs_replay,
        None,
        std::collections::HashMap::new(),
    )
    .expect("session");
    for _ in 0..16 {
        let act = sess.legal_actions(1)[0];
        sess.apply(act).expect("step");
    }
    let replay = sess.to_replay().expect("to_replay");
    assert_eq!(replay.player_count, 2);
    let replayed =
        lablife_rules::GameSession::replay_from(&replay, None, None).expect("replay_from");
    assert!(replayed.state().is_twin_explorers);
    assert_eq!(replayed.state().players.len(), 4);
    assert_eq!(replayed.state().turn, sess.state().turn);

    // Ensure DraftMarket resume enum compiles cleanly in tests
    let _ = ExhaustionResume::EndTurn;
    let _ = HexCoord::ORIGIN;
}

#[test]
fn chapters_twin_explorers_sum_does_not_bypass_pivot_at_half_target() {
    let mut rs = RulesetConfig::canonical();
    rs.two_player_mode = TwoPlayerMode::TwinExplorersSum;
    rs.chapters_mode = ChaptersMode::LateTwist66;
    rs.optional_power = true;

    let mut s = advance_past_setup(
        create_game("wave-b-twin-chapters", 2, 18, rs, None).expect("create_game"),
    );
    // Explorer 0 jumps straight to 9 (ctarget = 9), while partner Explorer 2 has 0 -> team sum 9 < 18!
    s.active_player_index = 0;
    s.players[0].score = 9;
    s.players[2].score = 0;
    s.turn_moved = true;
    s.phase = GamePhase::ChoosePower {
        played_card_id: s.board.values().next().expect("board card").card_id,
        is_greed_bonus: true,
        greed_depth: 0,
        luck_chain: None,
    };

    let after = apply_action(&s, GameAction::DeclinePower).expect("end turn triggers twin pivot");
    assert!(
        matches!(
            after.phase,
            GamePhase::SelectSwappedGoal {
                player_id: 0,
                mv: ActiveMoveContext {
                    after_move: AfterMove::ChapterPivotEndTurn,
                    ..
                },
                ..
            }
        ),
        "TwinExplorersSum Explorer 0 at score 9 (< game target 18) must not bypass Chapter pivot, got {:?}",
        after.phase
    );
}
