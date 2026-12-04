use labyrinth_ai::heuristic::{choose_ai_action, AiDifficulty};
use labyrinth_deck::{generate_deck, hash_seed, DeckGenerationConfig, DeckSpec, RoleCandidate};
use labyrinth_rules::engine::{
    apply_action_mut, create_game, get_acting_player_index, validate_invariants,
};
use labyrinth_rules::{resolve_deck_cards, DeckExhaustionMode, GamePhase, Power, RulesetConfig};

#[test]
fn full_games_preserve_invariants_across_modes_and_subset_decks() {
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
        assert!(
            matches!(state.phase, GamePhase::GameOver { .. }),
            "{seed} did not finish within 12000 steps"
        );
        let final_v = validate_invariants(&state);
        assert!(final_v.is_empty(), "final violations in {seed}: {final_v:?}");
    }

    // Play a complete 3-player game on a 12-power (66-card) subset deck!
    let subset: Vec<String> = Power::ALL
        .iter()
        .take(12)
        .map(|p| p.id().to_string())
        .collect();
    let mut pool = Vec::new();
    for i in 0..subset.len() {
        for j in (i + 1)..subset.len() {
            pool.push(RoleCandidate {
                id: format!("s-{i}-{j}"),
                powers: [subset[i].clone(), subset[j].clone()],
                name: format!("subset {i}-{j}"),
                canon: true,
            });
        }
    }
    let deck = generate_deck(&DeckSpec {
        seed: "subset-game-12".to_string(),
        powers: subset,
        role_pool: pool,
        config: DeckGenerationConfig::default(),
    })
    .unwrap();
    let cards = resolve_deck_cards(&deck).unwrap();
    let mut state = create_game("subset-game-12", 3, 7, RulesetConfig::canonical(), Some(cards));
    let mut ai_rng = hash_seed("ai:subset-game-12");
    let mut steps = 0usize;
    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 12000 {
        let violations = validate_invariants(&state);
        assert!(violations.is_empty(), "subset-12 violations: {violations:?}");
        let act = choose_ai_action(&state, AiDifficulty::Medium, &mut ai_rng);
        apply_action_mut(&mut state, act).unwrap();
        steps += 1;
    }
    assert!(matches!(state.phase, GamePhase::GameOver { .. }));
    assert!(validate_invariants(&state).is_empty());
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
            let actor = get_acting_player_index(&state).unwrap();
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
