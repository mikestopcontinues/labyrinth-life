use lablife_core::{
    AxisAssignment, AxisId, CARD_DEFAULT_INNER_RADIUS, CARD_DEFAULT_OUTER_RADIUS, CARD_INNER_R,
    CARD_OUTER_R, CreativityMode, DeckGenerationConfig, DeckSpec, DevianceMode, GameReplay,
    KnowHowMode, LuckMode, MAX_REPLAY_BYTES, MAX_SEED_LEN, ManifestError, MarketMode,
    ModelManifest, Power, RULESET_SCHEMA_VERSION, ReplayError, ReplayValidationError,
    RoleCandidate, RulesetConfig, RulesetError, RulesetFieldControl, RulesetSpec,
    RulesetTunableDefaults, Seed, WireRulesetConfig, allowed_tile_loops,
    build_static_card_geometry, canonical_axis_catalog, canonical_ruleset_field_catalog,
    canonical_theme_catalog, canonicalize_replay_json, compute_spec_hash, fnv1a_64_bytes,
    generate_deck, generate_tokens_css, power_theme_meta,
};
use std::collections::{BTreeMap, HashSet};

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
    let powers: Vec<&str> = Power::ALL.iter().map(|p| p.id()).collect();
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
    assert!(!deck.cards[0].role_name.contains('\n'));
    assert!(deck.cards[0].role_print_name.contains('\n'));
}

#[test]
fn arbitrary_12_power_and_6_power_subsets_generate_cleanly() {
    let powers12 = [
        "brawn",
        "charm",
        "command",
        "creativity",
        "curiosity",
        "deviance",
        "faith",
        "greed",
        "gusto",
        "logic",
        "stealth",
        "wit",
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
        "brawn",
        "charm",
        "command",
        "creativity",
        "curiosity",
        "deviance",
        "faith",
        "greed",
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

    assert_eq!(deck_a.cards.len(), deck_b.cards.len());
    for (ca, cb) in deck_a.cards.iter().zip(deck_b.cards.iter()) {
        assert_eq!(ca.id, cb.id);
        assert_eq!(ca.powers, cb.powers);
        assert_eq!(ca.tiles, cb.tiles);
        assert_ne!(ca.role_id, cb.role_id);
    }
    assert_ne!(compute_spec_hash(&spec_a), compute_spec_hash(&spec_b));
}

#[test]
fn ruleset_spec_roundtrips_and_rejects_illegal_dual_sanctuary() {
    let canon = RulesetConfig::canonical();
    let spec = RulesetSpec::try_from_config(&canon).expect("canonical lifts cleanly");
    assert_eq!(spec.to_config(), canon);

    let pm = RulesetConfig::infinite_playmat();
    let pm_spec = RulesetSpec::try_from_config(&pm).expect("playmat lifts cleanly");
    assert_eq!(pm_spec.to_config(), pm);

    // Dual-Sanctuary MUST fail loudly instead of representing an illegal state.
    let mut bad = RulesetConfig::canonical();
    bad.deviance_mode = DevianceMode::Sanctuary;
    bad.know_how_mode = KnowHowMode::Sanctuary;
    assert!(matches!(
        RulesetSpec::try_from_config(&bad),
        Err(RulesetError::MultipleSanctuarySlots(_))
    ));

    // Luck=Sanctuary is valid when Deviance & Know-How are not Sanctuary.
    let mut luck_sanc = RulesetConfig::canonical();
    luck_sanc.luck_mode = LuckMode::Sanctuary;
    let ls_spec = RulesetSpec::try_from_config(&luck_sanc).expect("luck sanctuary valid");
    assert_eq!(ls_spec.to_config().luck_mode, LuckMode::Sanctuary);

    // CreativityMode::BoardOrMarket requires an active OpenMarket.
    let mut bad_creat = RulesetConfig::canonical();
    bad_creat.market_mode = MarketMode::BlindDeck;
    bad_creat.creativity_mode = CreativityMode::BoardOrMarket;
    assert!(matches!(
        RulesetSpec::try_from_config(&bad_creat),
        Err(RulesetError::CreativityMarketRequiresOpenMarket)
    ));
    bad_creat.market_mode = MarketMode::Open2;
    let ok_creat = RulesetSpec::try_from_config(&bad_creat).expect("open2 + board-or-market valid");
    assert_eq!(
        ok_creat.to_config().creativity_mode,
        CreativityMode::BoardOrMarket
    );
}

#[test]
fn axis_assignment_semantic_key_is_order_independent_and_roundtrips() {
    let cat = canonical_axis_catalog();
    assert_eq!(cat.axes.len(), AxisId::ALL.len());

    let mut a = AxisAssignment::new();
    a.set(AxisId::Chapters, "midlife-50")
        .set(AxisId::Board, "pm9")
        .set(AxisId::TurnOrder, "choice");

    let mut b = AxisAssignment::new();
    b.set(AxisId::TurnOrder, "choice")
        .set(AxisId::Board, "pm9")
        .set(AxisId::Chapters, "midlife-50");

    assert_eq!(a.semantic_key(), b.semantic_key());
    let parsed = AxisAssignment::parse_semantic_key(a.semantic_key().as_str()).expect("parse key");
    assert_eq!(parsed, a);

    let mut cfg = RulesetConfig::canonical();
    parsed.apply_to_config(&mut cfg).expect("apply axes");
    assert!(cfg.infinite_playmat);
    assert_eq!(cfg.chapters_mode, lablife_core::ChaptersMode::Midlife50);

    // Regression: AxisId::Luck => "sanctuary" must clear competing Sanctuary slots.
    for (dev, kh) in [
        (DevianceMode::Sanctuary, KnowHowMode::RemoveOnly),
        (DevianceMode::SwapCards, KnowHowMode::Sanctuary),
    ] {
        let mut cfg = RulesetConfig::canonical();
        cfg.deviance_mode = dev;
        cfg.know_how_mode = kh;
        lablife_core::apply_axis_value(&mut cfg, AxisId::Luck, "sanctuary")
            .expect("apply luck=sanctuary");
        assert_eq!(cfg.luck_mode, LuckMode::Sanctuary);
        assert_eq!(cfg.deviance_mode, DevianceMode::SwapCards);
        assert_eq!(cfg.know_how_mode, KnowHowMode::RemoveOnly);
        assert!(
            RulesetSpec::try_from_config(&cfg).is_ok(),
            "luck=sanctuary must always yield a valid single-Sanctuary RulesetSpec"
        );
    }
}

#[test]
fn card_geometry_and_theme_catalog_match_canonical_invariants() {
    let geom = build_static_card_geometry();
    assert!((geom.standard.outer_radius - CARD_OUTER_R).abs() < 1e-9);
    assert!((geom.standard.inner_radius - CARD_INNER_R).abs() < 1e-9);
    assert!(
        (geom.standard.inner_radius / geom.standard.outer_radius
            - CARD_DEFAULT_INNER_RADIUS / CARD_DEFAULT_OUTER_RADIUS)
            .abs()
            < 1e-10
    );
    assert_eq!(geom.standard.power_shoulder_gusset_paths.len(), 4);
    assert_eq!(geom.standard.power_shoulder_inside_gusset_paths.len(), 2);
    assert_eq!(geom.standard_sector_corridors["wall"][0].len(), 0);
    assert_eq!(geom.standard_sector_corridors["fork"][0].len(), 3);
    assert_eq!(geom.standard_sector_corridors["loop"][0].len(), 2);
    assert_eq!(geom.standard_sector_corridors["west"][0].len(), 2);
    assert_eq!(geom.standard_sector_corridors["east"][0].len(), 2);

    let theme = canonical_theme_catalog();
    assert_eq!(theme.powers.len(), 16);
    assert_eq!(theme.seat_colors.len(), 6);
    // Verify the 3 previously drifted OKLCH hues match data/themes/canonical.json exactly.
    assert!((power_theme_meta(Power::Wit).hue_deg - 97.2).abs() < 1e-9);
    assert!((power_theme_meta(Power::Gusto).hue_deg - 203.1).abs() < 1e-9);
    assert!((power_theme_meta(Power::KnowHow).hue_deg - 203.1).abs() < 1e-9);

    let css = generate_tokens_css();
    assert!(css.contains("--pow-wit: oklch(0.945 0.07 97.2);"));
    assert!(css.contains("--pow-gusto: oklch(0.853 0.1415 203.1);"));
    assert!(css.contains("--card-corridor: oklch(66% 0.005 180);"));
}

#[test]
fn replay_validates_schema_version_and_manifest_parses_live_toml() {
    let spec = RulesetSpec::try_from_config(&RulesetConfig::canonical()).expect("spec");
    let mut replay: GameReplay<String> =
        GameReplay::new(Seed::new("seed-1").expect("seed"), 4, 18, spec, vec![]);
    assert!(replay.validate().is_ok());

    replay.ruleset_schema_version = RULESET_SCHEMA_VERSION + 99;
    assert!(matches!(
        replay.validate(),
        Err(ReplayError::SchemaVersionMismatch { .. })
    ));

    #[cfg(feature = "manifest")]
    {
        let manifest_toml = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data/models/manifest.toml"
        ))
        .expect("read data/models/manifest.toml");
        let manifest = ModelManifest::from_toml_str(&manifest_toml).expect("parse manifest.toml");
        assert!(manifest.get("mp.alphazero.active").is_some());
        assert!(manifest.get("audience.cqr.mp").is_some());

        let as_json = serde_json::to_string(&manifest).expect("serialize manifest to JSON");
        let roundtripped =
            ModelManifest::from_json_str(&as_json).expect("parse manifest from JSON");
        assert_eq!(roundtripped, manifest);
    }
}

#[test]
fn manifest_from_json_str_validates_schema_and_sha256() {
    let valid_sha = "a".repeat(64);
    let valid_json = format!(
        r#"{{"schema_version":1,"models":{{"mp.test.v1":{{"pillar":"player","family":"mp-alphazero","format":"LLNN","status":"active","path":"models/test.llnn","sha256":"{valid_sha}"}}}}}}"#
    );
    let manifest = ModelManifest::from_json_str(&valid_json).expect("valid manifest JSON");
    assert_eq!(manifest.get("mp.test.v1").expect("entry").sha256, valid_sha);
    assert!(manifest.validate().is_ok());

    assert!(matches!(
        ModelManifest::from_json_str("{not valid json"),
        Err(ManifestError::ParseJson(_))
    ));

    let bad_version = format!(
        r#"{{"schema_version":99,"models":{{"mp.test.v1":{{"pillar":"player","family":"mp-alphazero","format":"LLNN","status":"active","path":"models/test.llnn","sha256":"{valid_sha}"}}}}}}"#
    );
    assert!(matches!(
        ModelManifest::from_json_str(&bad_version),
        Err(ManifestError::UnsupportedVersion {
            found: 99,
            expected: 1
        })
    ));

    let bad_sha = r#"{"schema_version":1,"models":{"mp.test.v1":{"pillar":"player","family":"mp-alphazero","format":"LLNN","status":"active","path":"models/test.llnn","sha256":"not-64-hex"}}}"#;
    assert!(matches!(
        ModelManifest::from_json_str(bad_sha),
        Err(ManifestError::InvalidSha256 { .. })
    ));
}

#[test]
fn axis_catalog_and_50_field_ruleset_catalog_maintain_1_to_1_parity() {
    // 1. Axis catalog parity against AxisId methods, aliases, in_sweep flags, and apply_axis_value
    let axis_cat = canonical_axis_catalog();
    assert_eq!(axis_cat.axes.len(), AxisId::ALL.len());
    let seen_ids: HashSet<AxisId> = axis_cat.axes.iter().map(|a| a.id).collect();
    assert_eq!(seen_ids.len(), AxisId::ALL.len());

    for spec in &axis_cat.axes {
        assert_eq!(spec.short_key, spec.id.short_key());
        assert_eq!(spec.sweep_key, spec.id.sweep_key());
        assert_eq!(spec.group, spec.id.group());
        assert_eq!(spec.sweep_group, spec.id.sweep_group());
        assert_eq!(spec.optional_in_sweep, spec.id.optional_in_sweep());
        assert_eq!(spec.rules_default, spec.id.rules_default());
        assert_eq!(AxisId::from_sweep_key(spec.sweep_key), Some(spec.id));
        assert_eq!(AxisId::from_id(spec.sweep_key), Some(spec.id));
        assert_eq!(
            spec.id.normalize_option(spec.default_value),
            Some(spec.default_value),
            "default_value must be canonical for {:?}",
            spec.id
        );
        assert_eq!(
            spec.id.normalize_option(spec.rules_default),
            Some(spec.rules_default),
            "rules_default must be canonical for {:?}",
            spec.id
        );
        for opt in &spec.options {
            assert_eq!(
                spec.id.normalize_option(opt.value),
                Some(opt.value),
                "option value must normalize to itself: {:?}::{}",
                spec.id,
                opt.value
            );
            assert_eq!(
                spec.id.is_sweep_option(opt.value),
                opt.in_sweep,
                "is_sweep_option mismatch for {:?}::{}",
                spec.id,
                opt.value
            );
            for &alias in &opt.aliases {
                assert_eq!(
                    spec.id.normalize_option(alias),
                    Some(opt.value),
                    "alias mismatch for {:?}::{} -> {}",
                    spec.id,
                    alias,
                    opt.value
                );
                let mut cfg = RulesetConfig::canonical();
                lablife_core::apply_axis_value(&mut cfg, spec.id, alias).expect("apply alias");
            }
            let mut cfg = RulesetConfig::canonical();
            lablife_core::apply_axis_value(&mut cfg, spec.id, opt.value).expect("apply option");

            // Regression guard: CommandMode::PositionalOnly only waives negative deltas, not matches.
            if spec.id == AxisId::Command && (opt.value == "pos3" || opt.value == "pos5") {
                assert!(!opt.description.to_lowercase().contains("zero score"));
                assert!(!opt.hint.to_lowercase().contains("zero score"));
                assert!(opt.description.to_lowercase().contains("scores"));
            }
        }
    }

    // 2. 50-field RulesetFieldCatalog parity against WireRulesetConfig & RulesetConfig::canonical()
    let field_cat = canonical_ruleset_field_catalog();
    assert_eq!(field_cat.fields.len(), 50);
    assert_eq!(
        field_cat.canonical_defaults,
        RulesetTunableDefaults::canonical()
    );

    let wire = WireRulesetConfig::from_core(
        &RulesetConfig::canonical(),
        "canonical",
        "Canonical",
        "desc",
        BTreeMap::new(),
    );
    assert_eq!(wire.to_core(), RulesetConfig::canonical());

    let wire_obj = serde_json::to_value(&wire)
        .expect("serialize WireRulesetConfig")
        .as_object()
        .expect("wire object")
        .clone();
    let non_tunable: HashSet<&str> = ["id", "name", "description", "targetPointsByPlayerCount"]
        .into_iter()
        .collect();
    let wire_tunable_keys: HashSet<String> = wire_obj
        .keys()
        .filter(|k| !non_tunable.contains(k.as_str()))
        .cloned()
        .collect();
    let catalog_keys: HashSet<String> = field_cat
        .fields
        .iter()
        .map(|f| f.wire_key.to_owned())
        .collect();
    assert_eq!(catalog_keys, wire_tunable_keys);

    let defaults_obj = serde_json::to_value(&field_cat.canonical_defaults)
        .expect("serialize defaults")
        .as_object()
        .expect("defaults object")
        .clone();
    let default_keys: HashSet<String> = defaults_obj.keys().cloned().collect();
    assert_eq!(default_keys, wire_tunable_keys);

    // Every Select option value must deserialize cleanly into WireRulesetConfig.
    for field in &field_cat.fields {
        if let RulesetFieldControl::Select { options } = &field.control {
            for opt in options {
                let mut patched = wire_obj.clone();
                patched.insert(
                    field.wire_key.to_owned(),
                    serde_json::Value::String(opt.value.to_owned()),
                );
                let parsed: WireRulesetConfig = serde_json::from_value(serde_json::Value::Object(
                    patched,
                ))
                .unwrap_or_else(|e| {
                    panic!(
                        "failed to deserialize {}={} into WireRulesetConfig: {e}",
                        field.wire_key, opt.value
                    )
                });
                let _ = parsed.to_core();
                if field.wire_key == "commandMode" && opt.value == "positional-only" {
                    assert!(!opt.description.to_lowercase().contains("zero score"));
                    assert!(opt.description.to_lowercase().contains("scores matches"));
                }
            }
        }
    }
}

#[test]
fn seed_enforces_non_empty_trimming_and_max_seed_len() {
    assert!(Seed::new("").is_err());
    assert!(Seed::new("   \t\n  ").is_err());

    let trimmed = Seed::new("  valid-seed-1  ").expect("trimmed seed");
    assert_eq!(trimmed.as_str(), "valid-seed-1");

    let max_ascii = "a".repeat(MAX_SEED_LEN);
    let ok_ascii = Seed::new(format!("  {max_ascii}  ")).expect("128 ASCII chars ok");
    assert_eq!(ok_ascii.as_str(), max_ascii);

    let max_unicode = "é".repeat(MAX_SEED_LEN);
    let ok_unicode = Seed::new(max_unicode.clone()).expect("128 Unicode chars ok");
    assert_eq!(ok_unicode.as_str(), max_unicode);

    assert!(Seed::new("a".repeat(MAX_SEED_LEN + 1)).is_err());
    assert!(Seed::new("é".repeat(MAX_SEED_LEN + 1)).is_err());
}

#[test]
fn canonicalize_replay_json_unifies_wire_and_nested_and_rejects_invalid_inputs() {
    let mut cfg = RulesetConfig::canonical();
    cfg.market_mode = MarketMode::Open2;
    cfg.creativity_mode = CreativityMode::BoardOrMarket;
    let spec = RulesetSpec::try_from_config(&cfg).expect("spec");

    let nested_raw = serde_json::json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "  parity-seed-42  ",
        "playerCount": 3,
        "targetPoints": 18,
        "ruleset": spec,
        "actions": [{ "type": "step-move" }]
    })
    .to_string();

    let wire_raw = serde_json::json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "parity-seed-42",
        "playerCount": 3,
        "targetPoints": 18,
        "ruleset": {
            "id": "v8-kit1-double-crown",
            "name": "Kit #1",
            "description": "Parity fixture",
            "commandSteps": 5,
            "matchPoints": 2,
            "mismatchPoints": -1,
            "deadEndPenalty": -1,
            "allowNegativeScores": false,
            "initialHandSize": 5,
            "targetPointsByPlayerCount": { "2": 20, "3": 18 },
            "connectivityMode": "touched-only",
            "reorientMustFlip": true,
            "powerChainMode": "no-repeat-power",
            "maxChainDepth": null,
            "commandCanWinOnOtherTurn": true,
            "stealthScoring": "all-entered",
            "stealthAllowRevisitCard": true,
            "deckExhaustionMode": "reshuffle-then-sudden-death",
            "voidOnEmptyDeck": "keep-goal",
            "greedChainLimit": null,
            "deadlockMode": "draw-tie",
            "placementOverflowMode": "replace-to-discard",
            "infinitePlaymat": false,
            "boardRadiusLimit": null,
            "disabledPowers": [],
            "marketMode": "open2",
            "creativityMode": "board-or-market"
        },
        "actions": [{ "type": "step-move" }]
    })
    .to_string();

    let nested_out = canonicalize_replay_json(&nested_raw).expect("nested canonicalizes");
    let wire_out = canonicalize_replay_json(&wire_raw).expect("wire canonicalizes");
    assert_eq!(nested_out, wire_out);
    assert_eq!(nested_out.seed, "parity-seed-42");
    assert_eq!(nested_out.player_count, 3);
    assert_eq!(nested_out.target_points, 18);
    assert_eq!(nested_out.action_count, 1);
    let expected_id = format!(
        "rpl-{:016x}",
        fnv1a_64_bytes(nested_out.canonical_json.as_bytes())
    );
    assert_eq!(nested_out.id, expected_id);

    // Reject stub ruleset
    let stub_raw = serde_json::json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "stub-seed",
        "playerCount": 2,
        "targetPoints": 10,
        "ruleset": { "id": "v8-kit1-double-crown" },
        "actions": []
    })
    .to_string();
    assert!(matches!(
        canonicalize_replay_json(&stub_raw),
        Err(ReplayValidationError::InvalidJson(_))
    ));

    // Reject out-of-range targetPoints
    for bad_target in [2_i16, 201_i16] {
        let bad_target_raw = serde_json::json!({
            "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
            "seed": "target-seed",
            "playerCount": 2,
            "targetPoints": bad_target,
            "ruleset": spec,
            "actions": []
        })
        .to_string();
        assert!(matches!(
            canonicalize_replay_json(&bad_target_raw),
            Err(ReplayValidationError::InvalidReplay(
                ReplayError::InvalidTargetPoints(_)
            ))
        ));
    }

    // Reject oversized seed
    let long_seed_raw = serde_json::json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "s".repeat(MAX_SEED_LEN + 1),
        "playerCount": 2,
        "targetPoints": 10,
        "ruleset": spec,
        "actions": []
    })
    .to_string();
    assert!(matches!(
        canonicalize_replay_json(&long_seed_raw),
        Err(ReplayValidationError::InvalidSeed(_))
    ));

    // Reject oversized payload (> 256 KiB)
    let huge = " ".repeat(MAX_REPLAY_BYTES + 1);
    assert!(matches!(
        canonicalize_replay_json(&huge),
        Err(ReplayValidationError::PayloadTooLarge { .. })
    ));
}

#[test]
fn branded_ids_ruleset_spec_replay_and_manifest_enforce_parse_dont_validate_on_deserialize() {
    use lablife_core::{
        BoardTopology, ConfigKey, DeckExhaustionMode, ModelId, PlaymatRimMode, SpecHash,
        apply_axis_value,
    };

    // 1. Branded string IDs validate on Deserialize and TryFrom
    assert!(serde_json::from_str::<Seed>(r#""""#).is_err());
    assert!(serde_json::from_str::<Seed>(r#""   \t ""#).is_err());
    assert!(
        serde_json::from_str::<Seed>(&format!(r#""{}""#, "x".repeat(MAX_SEED_LEN + 1))).is_err()
    );
    let parsed_seed: Seed = serde_json::from_str(r#""  trim-me  ""#).expect("valid seed");
    assert_eq!(parsed_seed.as_str(), "trim-me");
    assert!(Seed::try_from("  ").is_err());
    assert!(ConfigKey::try_from("").is_err());
    assert!(SpecHash::try_from("   ").is_err());
    assert!(ModelId::try_from("").is_err());
    assert!(serde_json::from_str::<ConfigKey>(r#""  ""#).is_err());
    assert!(serde_json::from_str::<SpecHash>(r#""""#).is_err());
    assert!(serde_json::from_str::<ModelId>(r#""\n""#).is_err());

    // 2. RulesetSpec enforces all numeric and structural bounds in try_from_config AND Deserialize
    let base_spec = RulesetSpec::try_from_config(&RulesetConfig::canonical()).expect("canon spec");

    let mut bad_pm_zero = RulesetConfig::infinite_playmat();
    bad_pm_zero.board_radius_limit = Some(0);
    assert!(matches!(
        RulesetSpec::try_from_config(&bad_pm_zero),
        Err(RulesetError::InvalidPlaymatRadius(0))
    ));

    let mut bad_pm_big = RulesetConfig::infinite_playmat();
    bad_pm_big.board_radius_limit = Some(13);
    assert!(matches!(
        RulesetSpec::try_from_config(&bad_pm_big),
        Err(RulesetError::InvalidPlaymatRadius(13))
    ));

    let mut bad_six_even = RulesetConfig::infinite_playmat();
    bad_six_even.board_radius_limit = Some(2);
    bad_six_even.playmat_rim_mode = PlaymatRimMode::SixLoops;
    assert!(matches!(
        RulesetSpec::try_from_config(&bad_six_even),
        Err(RulesetError::EvenRadiusSixLoops(2))
    ));
    bad_six_even.board_radius_limit = Some(3);
    assert!(RulesetSpec::try_from_config(&bad_six_even).is_ok());

    for bad_open_r in [-1i16, 0, 25, 105] {
        let mut bad_open = RulesetConfig::canonical();
        bad_open.board_radius_limit = Some(bad_open_r);
        assert!(matches!(
            RulesetSpec::try_from_config(&bad_open),
            Err(RulesetError::InvalidBoardRadiusLimit(r)) if r == bad_open_r
        ));
    }

    for bad_steps in [0u8, 13] {
        let mut bad = RulesetConfig::canonical();
        bad.command_steps = bad_steps;
        assert!(matches!(
            RulesetSpec::try_from_config(&bad),
            Err(RulesetError::InvalidCommandSteps(s)) if s == bad_steps
        ));
    }

    for bad_pts in [-51i16, 51] {
        let mut bad = RulesetConfig::canonical();
        bad.match_points = bad_pts;
        assert!(matches!(
            RulesetSpec::try_from_config(&bad),
            Err(RulesetError::InvalidScoringDelta {
                field: "match_points",
                value,
            }) if value == bad_pts
        ));
    }

    let mut bad_cd = RulesetConfig::canonical();
    bad_cd.sabotage_cooldown_turns = 11;
    assert!(matches!(
        RulesetSpec::try_from_config(&bad_cd),
        Err(RulesetError::InvalidSabotageCooldown(11))
    ));

    let mut bad_chain = RulesetConfig::canonical();
    bad_chain.max_chain_depth = Some(0);
    assert!(matches!(
        RulesetSpec::try_from_config(&bad_chain),
        Err(RulesetError::ZeroChainLimit("max_chain_depth"))
    ));

    let mut bad_greed = RulesetConfig::canonical();
    bad_greed.greed_chain_limit = Some(0);
    assert!(matches!(
        RulesetSpec::try_from_config(&bad_greed),
        Err(RulesetError::ZeroChainLimit("greed_chain_limit"))
    ));

    // Direct serde_json::from_value into RulesetSpec rejects illegal specs
    let mut bad_spec_json = serde_json::to_value(&base_spec).expect("serialize spec");
    bad_spec_json["topology"] = serde_json::to_value(BoardTopology::Playmat {
        radius: 4,
        rim_mode: PlaymatRimMode::SixLoops,
        overflow: lablife_core::PlacementOverflowMode::ReplaceToDiscard,
    })
    .expect("topology");
    assert!(serde_json::from_value::<RulesetSpec>(bad_spec_json).is_err());

    let mut bad_steps_json = serde_json::to_value(&base_spec).expect("serialize spec");
    bad_steps_json["powers"]["commandSteps"] = serde_json::json!(0);
    assert!(serde_json::from_value::<RulesetSpec>(bad_steps_json).is_err());

    // 3. GameReplay direct Deserialize enforces validate(), Seed, and RulesetSpec
    let bad_replay_version = serde_json::json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION + 1,
        "seed": "valid-seed",
        "playerCount": 2,
        "targetPoints": 10,
        "ruleset": base_spec,
        "actions": []
    });
    assert!(serde_json::from_value::<GameReplay<String>>(bad_replay_version).is_err());

    let bad_replay_players = serde_json::json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "valid-seed",
        "playerCount": 1,
        "targetPoints": 10,
        "ruleset": base_spec,
        "actions": []
    });
    assert!(serde_json::from_value::<GameReplay<String>>(bad_replay_players).is_err());

    let bad_replay_seed = serde_json::json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "   ",
        "playerCount": 2,
        "targetPoints": 10,
        "ruleset": base_spec,
        "actions": []
    });
    assert!(serde_json::from_value::<GameReplay<String>>(bad_replay_seed).is_err());

    // 4. ModelManifest direct Deserialize enforces validate() without calling from_json_str
    let bad_manifest_json = r#"{"schema_version":1,"models":{"mp.test":{"pillar":"player","family":"mp","format":"LLNN","status":"active","path":"a.llnn","sha256":"short"}}}"#;
    assert!(serde_json::from_str::<ModelManifest>(bad_manifest_json).is_err());
    let bad_manifest_ver = format!(
        r#"{{"schema_version":99,"models":{{"mp.test":{{"pillar":"player","family":"mp","format":"LLNN","status":"active","path":"a.llnn","sha256":"{}"}}}}}}"#,
        "a".repeat(64)
    );
    assert!(serde_json::from_str::<ModelManifest>(&bad_manifest_ver).is_err());

    // 5. AxisId::DeckExhaustion registers "reshuffle-discard" cleanly as non-sweep option
    assert_eq!(
        AxisId::DeckExhaustion.normalize_option("reshuffle-discard"),
        Some("reshuffle-discard")
    );
    assert!(!AxisId::DeckExhaustion.is_sweep_option("reshuffle-discard"));
    let mut cfg = RulesetConfig::canonical();
    apply_axis_value(&mut cfg, AxisId::DeckExhaustion, "reshuffle-discard")
        .expect("apply reshuffle-discard");
    assert_eq!(
        cfg.deck_exhaustion_mode,
        DeckExhaustionMode::ReshuffleDiscard
    );
}

#[test]
fn wave2b_branded_ids_typed_errors_and_axis_owned_wire_keys_hold() {
    use lablife_core::{
        AxisApplyError, DeckPairError, EncoderHash, ModelId, compute_deck_spec_hash,
    };

    // 1. ModelManifest uses Branded ModelId keys and rejects empty/whitespace keys on deserialize
    let valid_sha = "b".repeat(64);
    let blank_key_json = format!(
        r#"{{"schema_version":1,"models":{{"   ":{{"pillar":"player","family":"mp","format":"LLNN","status":"active","path":"a.llnn","sha256":"{valid_sha}"}}}}}}"#
    );
    assert!(ModelManifest::from_json_str(&blank_key_json).is_err());

    let valid_json = format!(
        r#"{{"schema_version":1,"models":{{"mp.test.v2":{{"pillar":"player","family":"mp","format":"LLNN","status":"active","path":"a.llnn","sha256":"{valid_sha}"}}}}}}"#
    );
    let manifest = ModelManifest::from_json_str(&valid_json).expect("valid manifest");
    let mid = ModelId::new("mp.test.v2").expect("model id");
    assert!(manifest.get("mp.test.v2").is_some());
    assert_eq!(manifest.get_id(&mid), manifest.get("mp.test.v2"));
    assert!(manifest.models.contains_key(&mid));

    // 2. EncoderHash new/as_u64/Display round-trip
    let eh = EncoderHash::new(0xdadb_4720_b656_310e);
    assert_eq!(eh.as_u64(), 0xdadb_4720_b656_310e);
    assert_eq!(u64::from(eh), 0xdadb_4720_b656_310e);
    assert_eq!(eh.to_string(), "dadb4720b656310e");

    // 3. AxisAssignment::parse_config_key & AxisApplyError variants
    let mut assign = AxisAssignment::new();
    assign
        .set(AxisId::Board, "pm9")
        .set(AxisId::Market, "open-3");
    let ckey = assign.semantic_key();
    let parsed = AxisAssignment::parse_config_key(&ckey).expect("parse typed ConfigKey");
    assert_eq!(parsed, assign);
    assert!(matches!(
        AxisAssignment::parse_semantic_key("badsegment"),
        Err(AxisApplyError::InvalidSemanticSegment { .. })
    ));
    assert!(matches!(
        AxisAssignment::parse_semantic_key("nope=val"),
        Err(AxisApplyError::UnknownAxisKey { .. })
    ));
    let mut cfg = RulesetConfig::canonical();
    assert!(matches!(
        lablife_core::apply_axis_value(&mut cfg, AxisId::Board, "bogus"),
        Err(AxisApplyError::UnknownAxisValue { axis: "board", .. })
    ));

    // 4. DeckPairError typed variants & SpecHash parity
    assert!(matches!(
        generate_deck(&DeckSpec {
            seed: "s".into(),
            powers: vec!["wit".into()],
            role_pool: vec![],
            config: DeckGenerationConfig::default(),
        }),
        Err(DeckPairError::TooFewPowers { count: 1 })
    ));
    assert!(matches!(
        generate_deck(&DeckSpec {
            seed: "s".into(),
            powers: vec!["wit".into(), "wit".into()],
            role_pool: vec![],
            config: DeckGenerationConfig::default(),
        }),
        Err(DeckPairError::DuplicatePower { .. })
    ));
    let tiny_spec = DeckSpec {
        seed: "hash-seed".into(),
        powers: vec!["wit".into(), "luck".into()],
        role_pool: vec![RoleCandidate {
            id: "r1".into(),
            powers: ["wit".into(), "luck".into()],
            name: "Lucky Wit".into(),
            canon: true,
        }],
        config: DeckGenerationConfig::default(),
    };
    let typed_hash = compute_deck_spec_hash(&tiny_spec);
    assert_eq!(typed_hash.as_str(), compute_spec_hash(&tiny_spec));
    let deck = generate_deck(&tiny_spec).expect("2-power deck");
    assert_eq!(deck.typed_spec_hash().expect("typed hash"), typed_hash);

    // 5. AxisId::owned_wire_keys covers every axis option cleanly
    for spec in &canonical_axis_catalog().axes {
        for opt in &spec.options {
            let owned = spec.id.owned_wire_keys(opt.value);
            if matches!(
                (spec.id, opt.value),
                (AxisId::SanctuaryMode, "none") | (AxisId::KnowHowOverride, "default")
            ) {
                assert_eq!(owned, &[] as &[&str]);
            } else {
                assert!(
                    !owned.is_empty(),
                    "axis {:?} option {} must own at least one wire key",
                    spec.id,
                    opt.value
                );
            }
        }
    }
}
