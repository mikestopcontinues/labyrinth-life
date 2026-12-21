use labyrinth_deck::{
    allowed_tile_loops, compute_spec_hash, generate_deck, DeckGenerationConfig, DeckSpec,
    RoleCandidate,
};
use std::collections::HashSet;

fn synthetic_roles(powers: &[&str], per_pair: usize, prefix: &str) -> Vec<RoleCandidate> {
    let mut out = Vec::new();
    for i in 0..powers.len() {
        for j in (i + 1)..powers.len() {
            for k in 0..per_pair {
                out.push(RoleCandidate {
                    id: format!("{prefix}-{i}-{j}-{k}"),
                    powers: [powers[i].to_string(), powers[j].to_string()],
                    name: format!("{prefix} role \n{i}-{j}-{k}"),
                    canon: true,
                });
            }
        }
    }
    out
}

#[test]
fn canonical_16_power_deck_balances_within_max_delta_1() {
    assert_eq!(allowed_tile_loops().len(), 58);
    let powers: Vec<&str> = (0..16)
        .map(|i| match i {
            0 => "brawn",
            1 => "charm",
            2 => "command",
            3 => "creativity",
            4 => "curiosity",
            5 => "deviance",
            6 => "faith",
            7 => "greed",
            8 => "gusto",
            9 => "know-how",
            10 => "logic",
            11 => "luck",
            12 => "lust",
            13 => "philosophy",
            14 => "stealth",
            _ => "wit",
        })
        .collect();
    let spec = DeckSpec {
        seed: "test-16-power".to_string(),
        powers: powers.iter().map(ToString::to_string).collect(),
        role_pool: synthetic_roles(&powers, 1, "base"),
        config: DeckGenerationConfig::default(),
    };

    let deck = generate_deck(&spec).expect("valid 16-power deck");
    assert_eq!(deck.cards.len(), 120);
    assert!(
        deck.power_value_delta <= 1.0,
        "expected delta <= 1.0, got {}",
        deck.power_value_delta
    );
    // Display name collapses `\n`, print name preserves `\n`.
    assert!(!deck.cards[0].role_name.contains('\n'));
    assert!(deck.cards[0].role_print_name.contains('\n'));
}

#[test]
fn arbitrary_12_power_and_6_power_subsets_generate_cleanly() {
    let powers12 = [
        "brawn", "charm", "command", "creativity", "curiosity", "deviance", "faith", "greed",
        "gusto", "logic", "stealth", "wit",
    ];
    let spec12 = DeckSpec {
        seed: "subset-12".to_string(),
        powers: powers12.iter().map(ToString::to_string).collect(),
        role_pool: synthetic_roles(&powers12, 1, "sub12"),
        config: DeckGenerationConfig::default(),
    };
    let deck12 = generate_deck(&spec12).expect("valid 12-power deck");
    assert_eq!(deck12.cards.len(), 66);
    assert!(deck12.power_value_delta <= 1.0);

    // 6-power deck has 15 cards (< 58 loops): draws without replacement -> all 15 loops distinct!
    let powers6 = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"];
    let spec6 = DeckSpec {
        seed: "small-6".to_string(),
        powers: powers6.iter().map(ToString::to_string).collect(),
        role_pool: synthetic_roles(&powers6, 2, "small6"),
        config: DeckGenerationConfig::default(),
    };
    let deck6 = generate_deck(&spec6).expect("valid 6-power deck");
    assert_eq!(deck6.cards.len(), 15);
    let unique_tiles: HashSet<_> = deck6.cards.iter().map(|c| c.tiles).collect();
    assert_eq!(unique_tiles.len(), 15);
}

#[test]
fn split_rng_streams_preserve_identical_tile_loops_across_role_pool_changes() {
    let powers = [
        "brawn", "charm", "command", "creativity", "curiosity", "deviance", "faith", "greed",
    ];
    let spec_a = DeckSpec {
        seed: "shared-seed-42".to_string(),
        powers: powers.iter().map(ToString::to_string).collect(),
        role_pool: synthetic_roles(&powers, 1, "canonical"),
        config: DeckGenerationConfig::default(),
    };
    let spec_b = DeckSpec {
        seed: "shared-seed-42".to_string(),
        powers: powers.iter().map(ToString::to_string).collect(),
        role_pool: synthetic_roles(&powers, 4, "halloween"),
        config: DeckGenerationConfig::default(),
    };

    let deck_a = generate_deck(&spec_a).expect("valid deck A");
    let deck_b = generate_deck(&spec_b).expect("valid deck B");

    // Mechanical tile loops & power pairs are 100% identical!
    assert_eq!(deck_a.cards.len(), deck_b.cards.len());
    for (ca, cb) in deck_a.cards.iter().zip(deck_b.cards.iter()) {
        assert_eq!(ca.id, cb.id);
        assert_eq!(ca.powers, cb.powers);
        assert_eq!(ca.tiles, cb.tiles);
        assert_ne!(ca.role_id, cb.role_id);
    }

    // Spec hashes differ because role pool content changed!
    assert_ne!(compute_spec_hash(&spec_a), compute_spec_hash(&spec_b));
}

#[test]
fn multi_candidate_role_pool_samples_across_candidates_by_seed() {
    let powers = ["brawn", "wit"];
    let pool = synthetic_roles(&powers, 5, "multi");
    let mut seen_roles = HashSet::new();
    for s in 0..40 {
        let deck = generate_deck(&DeckSpec {
            seed: format!("seed-{s}"),
            powers: powers.iter().map(ToString::to_string).collect(),
            role_pool: pool.clone(),
            config: DeckGenerationConfig::default(),
        })
        .expect("valid 2-power deck");
        seen_roles.insert(deck.cards[0].role_id.clone());
    }
    assert!(
        seen_roles.len() >= 4,
        "expected random sampling across pool, saw only {seen_roles:?}"
    );
}
