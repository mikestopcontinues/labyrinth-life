use labyrinth_deck::{generate_deck, next_rng, DeckGenerationConfig, DeckSpec, RoleCandidate};
use labyrinth_rules::engine::{
    apply_action_mut, create_game, get_legal_actions, validate_invariants,
};
use labyrinth_rules::hex::{
    get_coords_within_radius, get_playmat_rim_exit, hex_distance, neighbor_coord, ALL_EDGES,
};
use labyrinth_rules::types::{BoardModifyScope, GamePhase, TurnOrderMode};
use labyrinth_rules::{
    default_canonical_deck, resolve_deck_cards, HexCoord, Power, RulesetConfig,
};
use std::collections::HashSet;

#[test]
fn power_specs_cover_all_16_powers_with_round_trip_ids() {
    let specs = Power::all_specs();
    assert_eq!(specs.len(), 16);
    for (p, spec) in Power::ALL.iter().zip(specs.iter()) {
        assert_eq!(Power::from_id(spec.id), Some(*p));
        assert!(!spec.blurb.is_empty());
        assert!(!spec.description.is_empty());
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
    .unwrap();
    assert_eq!(deck.cards.len(), 66);

    let cards = resolve_deck_cards(&deck).expect("12-power subset resolves cleanly");
    assert_eq!(cards.len(), 66);
    let state = create_game("rules-subset-12", 3, 7, RulesetConfig::canonical(), Some(cards));
    assert_eq!(state.cards.len(), 66);
    assert!(validate_invariants(&state).is_empty());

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
    .unwrap();
    let err = resolve_deck_cards(&bad_deck).unwrap_err();
    assert!(err.contains("telepathy"), "expected unknown power error, got: {err}");
}

#[test]
fn canonical_deck_and_infinite_playmat_geometry() {
    let (cards, delta) = default_canonical_deck("parity-seed-1", DeckGenerationConfig::default());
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
        let mut state = create_game(&format!("var-{name}"), 4, 7, rs, None);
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
