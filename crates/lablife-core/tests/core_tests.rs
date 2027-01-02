use lablife_core::{
    ALLOW_NEGATIVE_SCORES, AxisApplyError, AxisAssignment, AxisId, BoardTopology,
    CARD_DEFAULT_INNER_RADIUS, CARD_DEFAULT_OUTER_RADIUS, CARD_INNER_R, CARD_OUTER_R, ChaptersMode,
    CharmMode, CommandMode, ConfigKey, DEAD_END_PENALTY, DeckGenerationConfig, DeckPairError,
    DeckSpec, DefenseSlot, EncoderHash, FreshHexMode, GameReplay, GoalSwapMode, HazardMoveMode,
    INITIAL_HAND_SIZE, LuckMode, MATCH_POINTS, MAX_REPLAY_BYTES, MAX_SEED_LEN, MISMATCH_POINTS,
    ManifestError, ModelId, ModelManifest, PhilosophyMode, Power, RULESET_SCHEMA_VERSION,
    ReplayError, ReplayValidationError, RoleCandidate, RulesetError, RulesetFieldControl,
    RulesetSpec, STEPS_PER_MOVE, SanctuaryScope, Seed, SideHustleMode, SpecHash, StealthMode,
    VOID_PENALTY, allowed_tile_loops, apply_axis_value, build_static_card_geometry,
    canonical_axis_catalog, canonical_ruleset_field_catalog, canonical_theme_catalog,
    canonicalize_replay_json, compute_deck_spec_hash, compute_spec_hash, fnv1a_64_bytes,
    generate_deck, generate_tokens_css, power_theme_meta,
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
fn ruleset_spec_v4_constants_defaults_and_defense_slot_roundtrip_bijectively() {
    assert_eq!(RULESET_SCHEMA_VERSION, 4);
    assert_eq!(STEPS_PER_MOVE, 5);
    assert_eq!(INITIAL_HAND_SIZE, 5);
    assert_eq!(MATCH_POINTS, 3);
    assert_eq!(MISMATCH_POINTS, 0);
    assert_eq!(DEAD_END_PENALTY, -1);
    assert_eq!(VOID_PENALTY, -1);
    const {
        assert!(!ALLOW_NEGATIVE_SCORES);
    }

    let canon = RulesetSpec::canonical();
    assert_eq!(canon.board, BoardTopology::Open);
    assert_eq!(canon.board.playmat_radius(), None);
    assert_eq!(canon.hazard_move, HazardMoveMode::Stop);
    assert_eq!(canon.fresh_hex, FreshHexMode::Off);
    assert_eq!(canon.goal_swap, GoalSwapMode::Draw2Pick1);
    assert_eq!(canon.command, CommandMode::Hijack3);
    assert_eq!(canon.command_steps(), 3);
    assert_eq!(CommandMode::Canon5.steps(), 5);
    assert_eq!(CommandMode::Canon3.steps(), 3);
    assert_eq!(canon.stealth, StealthMode::WhiteOnly);
    assert_eq!(canon.charm, CharmMode::FlipOnly);
    assert_eq!(canon.chapters, ChaptersMode::Off);
    assert_eq!(canon.side_hustle, SideHustleMode::Off);
    assert!(canon.greed_reinvention);

    let pm18 = RulesetSpec::playmat18();
    assert_eq!(pm18.board, BoardTopology::Playmat18);
    assert_eq!(pm18.effective_board_radius(), Some(3));
    assert_eq!(pm18.effective_playmat_radius(), Some(3));

    assert!(canon.spec_hash().as_str().starts_with("rs4-"));
    assert_eq!(canon.spec_hash(), canon.spec_hash());
    assert_ne!(canon.spec_hash(), pm18.spec_hash());

    // Enumerate every valid DefenseSlot state: 12 + 60 + 20 + 15 = 107 states.
    let scopes = [
        SanctuaryScope::SelfOrPerimeter,
        SanctuaryScope::SelfAndPerimeter,
        SanctuaryScope::CardOnly,
        SanctuaryScope::SelfOrCard,
        SanctuaryScope::SelfAndCard,
    ];
    let lucks = [
        LuckMode::Draw3Keep3,
        LuckMode::Draw2Keep3,
        LuckMode::ReplaceHand,
    ];
    let phils = [
        PhilosophyMode::DiscardBlindTop,
        PhilosophyMode::DiscardDraw2Pick1,
        PhilosophyMode::DiscardDraw1Hand,
        PhilosophyMode::KeepGoalHand,
    ];

    let mut defenses = Vec::new();
    for &luck in &lucks {
        for &philosophy in &phils {
            defenses.push(DefenseSlot::None { luck, philosophy });
        }
    }
    for &sanctuary in &scopes {
        for &luck in &lucks {
            for &philosophy in &phils {
                defenses.push(DefenseSlot::KnowHow {
                    sanctuary,
                    luck,
                    philosophy,
                });
            }
        }
    }
    for &sanctuary in &scopes {
        for &philosophy in &phils {
            defenses.push(DefenseSlot::Luck {
                sanctuary,
                philosophy,
            });
        }
    }
    for &sanctuary in &scopes {
        for &luck in &lucks {
            defenses.push(DefenseSlot::Philosophy { sanctuary, luck });
        }
    }
    assert_eq!(defenses.len(), 107);

    for defense in defenses {
        let spec = RulesetSpec { defense, ..canon };
        let assign = spec.to_axis_assignment();
        let lifted =
            RulesetSpec::try_from_axis_assignment(&assign).expect("bijective DefenseSlot lift");
        assert_eq!(lifted, spec);
        let json = serde_json::to_string(&spec).expect("serialize RulesetSpec");
        let parsed: RulesetSpec = serde_json::from_str(&json).expect("deserialize RulesetSpec");
        assert_eq!(parsed, spec);
    }

    // All non-defense enum variants round-trip through AxisAssignment too.
    let custom = RulesetSpec {
        board: BoardTopology::Playmat18,
        hazard_move: HazardMoveMode::Ricochet,
        fresh_hex: FreshHexMode::OncePerTurn,
        goal_swap: GoalSwapMode::Draw1PickHand,
        defense: DefenseSlot::Philosophy {
            sanctuary: SanctuaryScope::SelfAndCard,
            luck: LuckMode::ReplaceHand,
        },
        command: CommandMode::Canon5,
        stealth: StealthMode::LocalTeleport,
        charm: CharmMode::PeekAndSwap,
        chapters: ChaptersMode::ThreeAct3366,
        side_hustle: SideHustleMode::KnowHowOnly,
        greed_reinvention: false,
    };
    let custom_assign = custom.to_axis_assignment();
    assert_eq!(
        RulesetSpec::try_from_axis_assignment(&custom_assign).expect("custom roundtrip"),
        custom
    );
    let mut keep_goal_spec = canon;
    apply_axis_value(&mut keep_goal_spec, AxisId::GoalSwap, "keep-goal-hand")
        .expect("apply goal-swap=keep-goal-hand");
    assert_eq!(keep_goal_spec.goal_swap, GoalSwapMode::KeepGoalHand);
    assert_eq!(GoalSwapMode::KeepGoalHand.as_axis_str(), "keep-goal-hand");
    let keep_goal_assign = keep_goal_spec.to_axis_assignment();
    assert_eq!(
        keep_goal_assign.get(AxisId::GoalSwap),
        Some("keep-goal-hand")
    );
    assert_eq!(
        RulesetSpec::try_from_axis_assignment(&keep_goal_assign).expect("keep-goal-hand roundtrip"),
        keep_goal_spec
    );
    let keep_goal_json = serde_json::to_string(&keep_goal_spec).expect("serialize keep-goal-hand");
    assert!(keep_goal_json.contains(r#""goalSwap":"keep-goal-hand""#));
    let keep_goal_parsed: RulesetSpec =
        serde_json::from_str(&keep_goal_json).expect("deserialize keep-goal-hand");
    assert_eq!(keep_goal_parsed, keep_goal_spec);
    assert_eq!(ChaptersMode::ThreeAct3366.thresholds(18), ([6, 12], 2));
    assert_eq!(ChaptersMode::Midlife50.thresholds(18), ([9, 0], 1));
    assert_eq!(ChaptersMode::LateTwist66.thresholds(18), ([12, 0], 1));
    assert_eq!(ChaptersMode::Off.thresholds(18), ([0, 0], 0));
}

#[test]
fn ruleset_spec_rejects_illegal_defense_assignments_and_retired_v3_values() {
    let mut a = AxisAssignment::new();
    a.set(AxisId::SanctuarySlot, "none")
        .set(AxisId::SanctuaryMode, "card-only");
    assert!(matches!(
        RulesetSpec::try_from_axis_assignment(&a),
        Err(RulesetError::UnexpectedSanctuaryScope(s)) if s == "card-only"
    ));

    let mut b = AxisAssignment::new();
    b.set(AxisId::SanctuarySlot, "know-how")
        .set(AxisId::SanctuaryMode, "none");
    assert!(matches!(
        RulesetSpec::try_from_axis_assignment(&b),
        Err(RulesetError::MissingSanctuaryScope("know-how"))
    ));

    let mut c = AxisAssignment::new();
    c.set(AxisId::SanctuarySlot, "luck")
        .set(AxisId::Luck, "replace-hand");
    assert!(matches!(
        RulesetSpec::try_from_axis_assignment(&c),
        Err(RulesetError::LuckSanctuaryConflict { slot: "luck", .. })
    ));

    let mut d = AxisAssignment::new();
    d.set(AxisId::SanctuarySlot, "philosophy")
        .set(AxisId::Philosophy, "keep-goal-hand");
    assert!(matches!(
        RulesetSpec::try_from_axis_assignment(&d),
        Err(RulesetError::PhilosophySanctuaryConflict {
            slot: "philosophy",
            ..
        })
    ));

    let mut e = AxisAssignment::new();
    e.set(AxisId::SanctuarySlot, "know-how")
        .set(AxisId::Luck, "sanctuary");
    assert!(matches!(
        RulesetSpec::try_from_axis_assignment(&e),
        Err(RulesetError::LuckSanctuaryConflict {
            slot: "know-how",
            ..
        })
    ));

    let mut f = AxisAssignment::new();
    f.set(AxisId::SanctuarySlot, "know-how")
        .set(AxisId::Philosophy, "sanctuary");
    assert!(matches!(
        RulesetSpec::try_from_axis_assignment(&f),
        Err(RulesetError::PhilosophySanctuaryConflict {
            slot: "know-how",
            ..
        })
    ));

    // Retired v3 enum strings MUST fail serde deserialization strictly.
    let base = serde_json::to_value(RulesetSpec::canonical()).expect("serialize canonical");
    for (field, retired_values) in [
        ("board", vec!["pm9"]),
        ("command", vec!["pos5", "pos3"]),
        ("goalSwap", vec!["crossroads3"]),
        ("hazardMove", vec!["ricochet-walls-stop-void"]),
    ] {
        for retired in retired_values {
            let mut patched = base.clone();
            patched[field] = serde_json::json!(retired);
            assert!(
                serde_json::from_value::<RulesetSpec>(patched).is_err(),
                "retired value {field}={retired} must be rejected"
            );
        }
    }

    let mut retired_slot = base.clone();
    retired_slot["defense"]["slot"] = serde_json::json!("deviance");
    assert!(serde_json::from_value::<RulesetSpec>(retired_slot).is_err());
    for retired_scope in ["self-only", "perim-only", "perim-inhab"] {
        let mut patched = base.clone();
        patched["defense"]["sanctuary"] = serde_json::json!(retired_scope);
        assert!(serde_json::from_value::<RulesetSpec>(patched).is_err());
    }
    let mut retired_luck = base.clone();
    retired_luck["defense"]["luck"] = serde_json::json!("top-deck-power");
    assert!(serde_json::from_value::<RulesetSpec>(retired_luck).is_err());
    let mut retired_fh = base;
    retired_fh["freshHex"] = serde_json::json!("exclude-turn-start");
    assert!(serde_json::from_value::<RulesetSpec>(retired_fh).is_err());
}

#[test]
fn axis_assignment_semantic_key_is_order_independent_and_updates_defense_safely() {
    let cat = canonical_axis_catalog();
    assert_eq!(cat.axes.len(), 14);
    assert_eq!(cat.axes.len(), AxisId::ALL.len());

    let mut a = AxisAssignment::new();
    a.set(AxisId::Chapters, "midlife-50")
        .set(AxisId::Board, "pm18")
        .set(AxisId::Charm, "peek-and-swap");

    let mut b = AxisAssignment::new();
    b.set(AxisId::Charm, "peek-and-swap")
        .set(AxisId::Board, "pm18")
        .set(AxisId::Chapters, "midlife-50");

    assert_eq!(a.semantic_key(), b.semantic_key());
    let parsed = AxisAssignment::parse_semantic_key(a.semantic_key().as_str()).expect("parse key");
    assert_eq!(parsed, a);

    let mut spec = RulesetSpec::canonical();
    parsed.apply_to_spec(&mut spec).expect("apply axes");
    assert_eq!(spec.board, BoardTopology::Playmat18);
    assert_eq!(spec.chapters, ChaptersMode::Midlife50);
    assert_eq!(spec.charm, CharmMode::PeekAndSwap);

    // Switching Sanctuary slot via apply_axis_value keeps DefenseSlot valid by construction.
    apply_axis_value(&mut spec, AxisId::Luck, "sanctuary").expect("luck sanctuary");
    assert!(matches!(spec.defense, DefenseSlot::Luck { .. }));
    apply_axis_value(&mut spec, AxisId::Philosophy, "sanctuary").expect("phil sanctuary");
    assert!(matches!(spec.defense, DefenseSlot::Philosophy { .. }));
    apply_axis_value(&mut spec, AxisId::SanctuaryMode, "none").expect("clear sanctuary");
    assert!(matches!(spec.defense, DefenseSlot::None { .. }));
    apply_axis_value(&mut spec, AxisId::SanctuarySlot, "know-how").expect("kh sanctuary");
    assert!(matches!(spec.defense, DefenseSlot::KnowHow { .. }));
    apply_axis_value(&mut spec, AxisId::Luck, "draw2-keep3").expect("luck override");
    apply_axis_value(&mut spec, AxisId::Philosophy, "discard-draw2-pick1").expect("phil override");
    assert_eq!(
        spec.defense,
        DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::SelfOrPerimeter,
            luck: LuckMode::Draw2Keep3,
            philosophy: PhilosophyMode::DiscardDraw2Pick1,
        }
    );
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
    let spec = RulesetSpec::canonical();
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
fn axis_catalog_and_11_field_ruleset_catalog_maintain_1_to_1_parity() {
    let axis_cat = canonical_axis_catalog();
    assert_eq!(axis_cat.groups.len(), 4);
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
            Some(spec.default_value)
        );
        assert_eq!(
            spec.id.normalize_option(spec.rules_default),
            Some(spec.rules_default)
        );
        assert!(
            !spec.id.owned_spec_keys().is_empty(),
            "axis {:?} must own at least one RulesetSpec key",
            spec.id
        );

        for opt in &spec.options {
            assert_eq!(spec.id.normalize_option(opt.value), Some(opt.value));
            assert_eq!(spec.id.is_sweep_option(opt.value), opt.in_sweep);
            for &alias in &opt.aliases {
                assert_eq!(spec.id.normalize_option(alias), Some(opt.value));
                let mut rs = RulesetSpec::canonical();
                apply_axis_value(&mut rs, spec.id, alias).expect("apply alias");
            }
            let mut rs = RulesetSpec::canonical();
            apply_axis_value(&mut rs, spec.id, opt.value).expect("apply option");
        }
    }

    let field_cat = canonical_ruleset_field_catalog();
    assert_eq!(field_cat.fields.len(), 11);
    assert_eq!(field_cat.canonical_defaults, RulesetSpec::canonical());

    let canon_obj = serde_json::to_value(RulesetSpec::canonical())
        .expect("serialize RulesetSpec")
        .as_object()
        .expect("object")
        .clone();
    let spec_keys: HashSet<String> = canon_obj.keys().cloned().collect();
    let catalog_keys: HashSet<String> = field_cat
        .fields
        .iter()
        .map(|f| f.wire_key.to_owned())
        .collect();
    assert_eq!(catalog_keys, spec_keys);

    for field in &field_cat.fields {
        if let RulesetFieldControl::Select { options } = &field.control {
            for opt in options {
                let mut patched = canon_obj.clone();
                patched.insert(
                    field.wire_key.to_owned(),
                    serde_json::Value::String(opt.value.to_owned()),
                );
                let _: RulesetSpec = serde_json::from_value(serde_json::Value::Object(patched))
                    .unwrap_or_else(|e| {
                        panic!(
                            "failed to deserialize {}={} into RulesetSpec: {e}",
                            field.wire_key, opt.value
                        )
                    });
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
fn canonicalize_replay_json_requires_ruleset_spec_v4_and_rejects_flat_v3() {
    let spec = RulesetSpec::playmat18();
    let raw = serde_json::json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "  parity-seed-42  ",
        "playerCount": 3,
        "targetPoints": 18,
        "ruleset": spec,
        "actions": [{ "type": "step-move" }]
    })
    .to_string();

    let out = canonicalize_replay_json(&raw).expect("v4 replay canonicalizes");
    assert_eq!(out.seed, "parity-seed-42");
    assert_eq!(out.ruleset_schema_version, 4);
    assert_eq!(out.player_count, 3);
    assert_eq!(out.target_points, 18);
    assert_eq!(out.action_count, 1);
    let expected_id = format!("rpl-{:016x}", fnv1a_64_bytes(out.canonical_json.as_bytes()));
    assert_eq!(out.id, expected_id);

    // Flat v3 WireRulesetConfig payloads MUST be rejected (zero backward-compat fallback).
    let flat_v3_raw = serde_json::json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "legacy-seed",
        "playerCount": 3,
        "targetPoints": 18,
        "ruleset": {
            "id": "v8-kit1-double-crown",
            "commandSteps": 5,
            "matchPoints": 3,
            "mismatchPoints": 0,
            "deadEndPenalty": -1,
            "allowNegativeScores": true,
            "infinitePlaymat": false
        },
        "actions": []
    })
    .to_string();
    assert!(matches!(
        canonicalize_replay_json(&flat_v3_raw),
        Err(ReplayValidationError::InvalidJson(_))
    ));

    // Wrong schema version rejected.
    let old_schema_raw = serde_json::json!({
        "rulesetSchemaVersion": 3,
        "seed": "old-schema",
        "playerCount": 2,
        "targetPoints": 10,
        "ruleset": spec,
        "actions": []
    })
    .to_string();
    assert!(matches!(
        canonicalize_replay_json(&old_schema_raw),
        Err(ReplayValidationError::InvalidReplay(
            ReplayError::SchemaVersionMismatch {
                found: 3,
                expected: 4
            }
        ))
    ));

    // Out-of-range targetPoints rejected.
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

    // Oversized seed rejected.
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

    // Oversized payload (> 256 KiB) rejected.
    let huge = " ".repeat(MAX_REPLAY_BYTES + 1);
    assert!(matches!(
        canonicalize_replay_json(&huge),
        Err(ReplayValidationError::PayloadTooLarge { .. })
    ));
}

#[test]
fn branded_ids_typed_errors_and_deck_spec_hash_hold() {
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

    let eh = EncoderHash::new(0xdadb_4720_b656_310e);
    assert_eq!(eh.as_u64(), 0xdadb_4720_b656_310e);
    assert_eq!(u64::from(eh), 0xdadb_4720_b656_310e);
    assert_eq!(eh.to_string(), "dadb4720b656310e");

    let mut assign = AxisAssignment::new();
    assign
        .set(AxisId::Board, "pm18")
        .set(AxisId::Stealth, "local-teleport");
    let ckey = assign.semantic_key();
    assert_eq!(
        AxisAssignment::parse_config_key(&ckey).expect("parse typed ConfigKey"),
        assign
    );
    assert!(matches!(
        AxisAssignment::parse_semantic_key("badsegment"),
        Err(AxisApplyError::InvalidSemanticSegment { .. })
    ));
    assert!(matches!(
        AxisAssignment::parse_semantic_key("nope=val"),
        Err(AxisApplyError::UnknownAxisKey { .. })
    ));
    let mut rs = RulesetSpec::canonical();
    assert!(matches!(
        apply_axis_value(&mut rs, AxisId::Board, "bogus"),
        Err(AxisApplyError::UnknownAxisValue { axis: "board", .. })
    ));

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
}
