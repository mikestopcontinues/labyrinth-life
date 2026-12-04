use labyrinth_core::deck::{DeckGenerationConfig, allowed_tile_loops, generate_canonical_deck, hash_seed};
use labyrinth_core::engine::{apply_action_mut, create_game, validate_invariants};
use labyrinth_core::heuristic::{AiDifficulty, choose_ai_action};
use labyrinth_core::hex::{ALL_EDGES, get_coords_within_radius, get_playmat_rim_exit, hex_distance};
use labyrinth_core::types::{DeckExhaustionMode, GamePhase, HexCoord, RulesetConfig};
use std::collections::HashSet;

#[test]
fn canonical_loops_and_deck_balance() {
    let loops = allowed_tile_loops();
    assert_eq!(loops.len(), 58, "expected exactly 58 allowed tile loops");

    let (cards, delta) = generate_canonical_deck("parity-seed-1", DeckGenerationConfig::default());
    assert_eq!(cards.len(), 120);
    assert!(delta <= 1.0, "expected powerValueDelta <= 1.0, got {delta}");
    assert_eq!(delta, 0.5);
    assert_eq!(
        serde_json::to_string(&cards[0]).unwrap(),
        r#"{"id":1,"powers":["brawn","command"],"tiles":["loop","fork","loop","fork","loop","fork"]}"#
    );
    assert_eq!(
        serde_json::to_string(&cards[59]).unwrap(),
        r#"{"id":60,"powers":["faith","logic"],"tiles":["fork","loop","loop","west","east","loop"]}"#
    );
    assert_eq!(
        serde_json::to_string(&cards[119]).unwrap(),
        r#"{"id":120,"powers":["deviance","logic"],"tiles":["east","west","wall","east","loop","west"]}"#
    );

    let g = create_game("parity-seed-1", 3, 7, RulesetConfig::canonical(), None);
    assert_eq!(&g.draw_pile[..5], &[15, 98, 1, 28, 34]);
    assert_eq!(&g.players[0].hand, &[33, 13, 18, 90, 84]);
}

#[test]
fn infinite_playmat_has_18_side_loops_and_6_open_corner_voids() {
    let radius = 3;
    let mut loop_out_coords = HashSet::new();
    let mut void_exits = 0usize;

    for coord in get_coords_within_radius(radius) {
        if hex_distance(HexCoord::ORIGIN, coord) != radius {
            continue;
        }
        for edge in ALL_EDGES {
            let out = labyrinth_core::hex::neighbor_coord(coord, edge);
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
fn full_games_preserve_invariants_across_modes() {
    let configs = vec![
        ("canon-2p", 2, 7, RulesetConfig::canonical()),
        ("canon-4p", 4, 7, RulesetConfig::canonical()),
        ("canon-6p", 6, 7, RulesetConfig::canonical()),
        ("playmat-3p", 3, 7, RulesetConfig::infinite_playmat()),
        ("sd-only-4p", 4, 7, {
            let mut r = RulesetConfig::canonical();
            r.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
            r
        }),
        ("arm-only-3p", 3, 7, {
            let mut r = RulesetConfig::canonical();
            r.deck_exhaustion_mode = DeckExhaustionMode::ArmageddonOnly;
            r
        }),
    ];

    for (seed, players, target, ruleset) in configs {
        let mut state = create_game(seed, players, target, ruleset, None);
        let mut ai_rng = hash_seed(&format!("ai:{seed}"));
        let mut steps = 0usize;
        while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 12000 {
            let violations = validate_invariants(&state);
            assert!(
                violations.is_empty(),
                "invariant violations in {seed} at step {steps}: {violations:?}"
            );
            let act = choose_ai_action(&state, AiDifficulty::Medium, &mut ai_rng);
            apply_action_mut(&mut state, act).expect("legal AI action must apply");
            steps += 1;
        }
        println!(
            "{seed}: finished in turn={}, steps={}, scores={:?}, board={}, reshuffles={}",
            state.turn,
            steps,
            state.players.iter().map(|p| p.score).collect::<Vec<_>>(),
            state.board.len(),
            state.telemetry.reshuffles
        );
        assert!(
            matches!(state.phase, GamePhase::GameOver { .. }),
            "{seed} did not finish within 12000 steps"
        );
        let final_v = validate_invariants(&state);
        assert!(final_v.is_empty(), "final violations in {seed}: {final_v:?}");
    }
}

#[test]
fn hard_beats_easy_decisively_in_rust() {
    let mut hard_wins = 0.0f32;
    let games = 16;
    for g in 0..games {
        let seed = format!("hve-{g}");
        let mut state = create_game(&seed, 2, 7, RulesetConfig::canonical(), None);
        let mut ai_rng = hash_seed(&format!("ai:{seed}"));
        let hard_seat = (g % 2) as u8;
        while !matches!(state.phase, GamePhase::GameOver { .. }) {
            let actor = labyrinth_core::get_acting_player_index(&state).unwrap();
            let diff = if actor == hard_seat {
                AiDifficulty::Hard
            } else {
                AiDifficulty::Easy
            };
            let act = choose_ai_action(&state, diff, &mut ai_rng);
            apply_action_mut(&mut state, act).unwrap();
        }
        if let GamePhase::GameOver { winner_ids, .. } = &state.phase {
            if winner_ids.contains(&hard_seat) {
                hard_wins += 1.0 / (winner_ids.len() as f32);
            }
        }
    }
    assert!(
        hard_wins >= 13.0,
        "expected hard to dominate easy (>=13/16), got {hard_wins}/{games}"
    );
}
