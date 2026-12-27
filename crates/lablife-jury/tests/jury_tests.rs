#![allow(clippy::unwrap_used)]

use lablife_core::{Power, build_static_card_geometry};
use lablife_jury::{
    All120Audit, All120AuditRow, CriticNotes, HumanRoleRatingsStore, MockJudgeProvider,
    QueuedCardPromptSpec, RawModelScores10, RawWriterSeed, RoleComedicDevice, RoleOntology,
    RoleRegister, RoleSyntacticFrame, SetFitScoreInput, UpsertHumanRatingInput,
    UpsertOptionMetadata, WritersRoomPayload, assert_zero_rule_blurbs,
    build_queued_writer_pod_prompt, classify_role_syntactic_frame,
    compute_human_ppi_calibration_summary, compute_syntactic_compression_gate_z,
    compute_unified_set_fit_score_100, evaluate_canonical_icon_system,
    evaluate_single_role_with_providers, interleave_seeds_across_writers,
    measure_multiline_role_clearance_mm, parse_svg_path_segments, pointy_top_hex_half_width_at_y,
    remove_human_role_rating, resolve_custom_role_formatting, transform_svg_path_uniform,
    upsert_evaluated_option, upsert_human_role_rating,
};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};

#[test]
fn role_clearance_preserves_explicit_breaks_and_auto_wraps_long_lines() {
    let explicit = resolve_custom_role_formatting("a tooth fairy\nwith pliers").unwrap();
    assert!(explicit.preserved_explicit_line_breaks);
    assert_eq!(explicit.line_count, 2);
    assert_eq!(explicit.flat_name, "a tooth fairy with pliers");
    assert!(explicit.min_clearance_mm > 0.5);

    let auto = resolve_custom_role_formatting("a mentor who charges by the epiphany").unwrap();
    assert!(!auto.preserved_explicit_line_breaks);
    assert!(auto.line_count >= 2);
    assert!(auto.min_clearance_mm > 0.5);
}

#[test]
fn linguistics_and_set_fit_penalize_ai_slop_and_enforce_zero_rule_blurbs() {
    assert_eq!(
        classify_role_syntactic_frame("the mayor (by default)"),
        RoleSyntacticFrame::ParentheticalOrAppositiveTwist
    );
    assert_eq!(
        classify_role_syntactic_frame("a sugar daddy who splits the check"),
        RoleSyntacticFrame::ParticipialOrRelativeClause
    );

    let slop_z =
        compute_syntactic_compression_gate_z("lola, invoicing the moonlight of pun-parish", false);
    let clean_z = compute_syntactic_compression_gate_z("a nihilist with a five-year plan", false);
    assert!(
        slop_z < -1.5,
        "expected steep AI-slop penalty, got {slop_z}"
    );
    assert!(
        clean_z >= 0.0,
        "expected clean archetype >= 0, got {clean_z}"
    );

    let raw10 = RawModelScores10 {
        grok: 8.2,
        fable: 8.5,
        astra: 8.4,
        carbon: 8.1,
        decision2: 7.2,
    };
    let good = compute_unified_set_fit_score_100(&SetFitScoreInput {
        flat_name: "a nihilist with a five-year plan",
        raw10,
        powers: [Power::Logic, Power::Philosophy],
        inhabitable_agency10: 9.0,
        ontology: Some(RoleOntology::HumanVocationalAspirational),
        register: Some(RoleRegister::DeadpanMetaRestraint),
        comedic_device: Some(RoleComedicDevice::SelfDetonatingOxymoron),
        is_canonical_original: false,
        set_harmony_pts: 2.0,
        plackett_luce_log_worth: 0.4,
        pooled_stats: None,
    });
    let bad = compute_unified_set_fit_score_100(&SetFitScoreInput {
        flat_name: "lola, invoicing the epistemological pun-parish",
        raw10,
        powers: [Power::Logic, Power::Philosophy],
        inhabitable_agency10: 9.0,
        ontology: Some(RoleOntology::HumanVocationalAspirational),
        register: Some(RoleRegister::AspirationalHumanWarmth),
        comedic_device: Some(RoleComedicDevice::NamedCharacterPathos),
        is_canonical_original: false,
        set_harmony_pts: -10.0,
        plackett_luce_log_worth: -0.4,
        pooled_stats: None,
    });
    assert!(
        good > bad + 25.0,
        "expected strong separation: good={good} vs bad={bad}"
    );

    assert!(assert_zero_rule_blurbs("clean character prompt", "test").is_ok());
    assert!(assert_zero_rule_blurbs("players may take shortcut here", "test").is_err());
}

#[tokio::test]
async fn mock_five_model_panel_upserts_custom_option_without_shifting_numbers() {
    let critic_json = |note: &str, wit: f64| {
        json!({
            "note": note,
            "labyrinthWit10": wit,
            "deckFitAndAppeal10": 8.2,
            "inhabitableAgency10": 8.9,
            "ontology": "human_vocational_aspirational",
            "worldLayer": "life_navigation_metaphor",
            "register": "deadpan_meta_restraint",
            "humanDomain": "commerce_hustle",
            "comedicDevice": "self_detonating_oxymoron"
        })
    };
    let g = MockJudgeProvider::new("grok", critic_json("sharp", 8.0));
    let f = MockJudgeProvider::new("fable", critic_json("deadpan", 8.6));
    let a = MockJudgeProvider::new("astra", critic_json("crisp", 8.4));
    let c = MockJudgeProvider::new("carbon", critic_json("clean", 8.1));

    let formatted = resolve_custom_role_formatting("a nihilist with a five-year plan").unwrap();
    let panel = evaluate_single_role_with_providers(
        [Power::Logic, Power::Philosophy],
        &formatted.flat_name,
        (&g, "grok"),
        (&f, "fable"),
        (&a, "astra"),
        (&c, "carbon"),
    )
    .await
    .unwrap();

    let audit = All120Audit {
        ranked120: vec![All120AuditRow {
            id: "base-001".to_owned(),
            deck_rank: 1,
            powers: [Power::Logic, Power::Philosophy],
            flat_name: "a trapped solipsist".to_owned(),
            print_name: "a trapped\nsolipsist".to_owned(),
            tier: "keep".to_owned(),
            min_clearance_mm: 2.4,
            iterate_votes_out_of4: 0,
            deck_composite100: 74.5,
            mean_punch10: 8.1,
            mean_appeal10: 8.0,
            raw10: RawModelScores10 {
                grok: 8.0,
                fable: 8.0,
                astra: 8.0,
                carbon: 8.0,
                decision2: 7.0,
            },
            notes: CriticNotes {
                grok: "ok".to_owned(),
                fable: "ok".to_owned(),
                astra: "ok".to_owned(),
                carbon: "ok".to_owned(),
            },
            extra: BTreeMap::new(),
        }],
        pooled_model_calibration_stats: None,
        extra: BTreeMap::new(),
    };
    let payload = WritersRoomPayload {
        study_id: "test".to_owned(),
        cards: Vec::new(),
        prior_clinic_cards: Vec::new(),
        extra: BTreeMap::new(),
    };

    let (updated, saved, card) = upsert_evaluated_option(
        &payload,
        &audit,
        "base-001",
        &formatted,
        &panel,
        None,
        UpsertOptionMetadata::user_custom(),
    )
    .unwrap();
    assert_eq!(saved.option_number, 2);
    assert!(saved.is_user_custom);
    assert_eq!(saved.mechanism, "user_custom");
    assert_eq!(saved.author_model, "custom");
    assert_eq!(card.options.len(), 2);
    assert_eq!(updated.prior_clinic_cards.len(), 1);

    // Upserting the same flatName reuses optionNumber = 2 cleanly.
    let (_, saved2, card2) = upsert_evaluated_option(
        &updated,
        &audit,
        "base-001",
        &formatted,
        &panel,
        None,
        UpsertOptionMetadata::user_custom(),
    )
    .unwrap();
    assert_eq!(saved2.option_number, 2);
    assert_eq!(card2.options.len(), 2);

    // AI-generated writer-pod option preserves non-custom provenance metadata.
    let gen_formatted = resolve_custom_role_formatting("a calm paradox auditor").unwrap();
    let (_, ai_saved, _) = upsert_evaluated_option(
        &updated,
        &audit,
        "base-001",
        &gen_formatted,
        &panel,
        None,
        UpsertOptionMetadata {
            mechanism: "compact_badge",
            author_model: "fable-5.2",
            is_user_custom: false,
        },
    )
    .unwrap();
    assert!(!ai_saved.is_user_custom);
    assert_eq!(ai_saved.mechanism, "compact_badge");
    assert_eq!(ai_saved.author_model, "fable-5.2");
    assert_eq!(ai_saved.option_number, 3);

    // Queued writer pod prompt includes explicit target_per_card count.
    let pod_prompt = build_queued_writer_pod_prompt(
        &[QueuedCardPromptSpec {
            card_id: "base-001".to_owned(),
            powers: [Power::Logic, Power::Philosophy],
            current_active_flat_name: "a trapped solipsist".to_owned(),
            existing_option_flats: vec!["a trapped solipsist".to_owned()],
        }],
        &["a trapped solipsist".to_owned()],
        "pod-1",
        5,
    )
    .unwrap();
    assert!(pod_prompt.contains("exactly **5** distinct role pitches"));
    assert!(pod_prompt.contains("5 pitches total"));
}

#[test]
fn human_ppi_calibration_and_writer_interleaving() {
    let mut store = HumanRoleRatingsStore::default();
    store = upsert_human_role_rating(
        &store,
        &UpsertHumanRatingInput {
            rater_name: "Mike",
            role_key: "base-001::a",
            card_id: "base-001",
            flat_name: "a",
            rating1_to5: 5,
            response_ms: Some(1200),
            now_iso: "2026-12-27T00:00:00Z",
        },
    )
    .unwrap();
    store = upsert_human_role_rating(
        &store,
        &UpsertHumanRatingInput {
            rater_name: "Mike",
            role_key: "base-002::b",
            card_id: "base-002",
            flat_name: "b",
            rating1_to5: 2,
            response_ms: Some(900),
            now_iso: "2026-12-27T00:01:00Z",
        },
    )
    .unwrap();
    store = upsert_human_role_rating(
        &store,
        &UpsertHumanRatingInput {
            rater_name: "Alvaro",
            role_key: "base-001::a",
            card_id: "base-001",
            flat_name: "a",
            rating1_to5: 4,
            response_ms: None,
            now_iso: "2026-12-27T00:02:00Z",
        },
    )
    .unwrap();
    store = upsert_human_role_rating(
        &store,
        &UpsertHumanRatingInput {
            rater_name: "Alvaro",
            role_key: "base-002::b",
            card_id: "base-002",
            flat_name: "b",
            rating1_to5: 1,
            response_ms: None,
            now_iso: "2026-12-27T00:03:00Z",
        },
    )
    .unwrap();

    let model_map = HashMap::from([
        ("base-001::a".to_owned(), 88.0),
        ("base-002::b".to_owned(), 32.0),
        ("base-003::c".to_owned(), 64.0),
    ]);
    let summary = compute_human_ppi_calibration_summary(&store, &model_map);
    assert_eq!(summary.total_ratings_count, 4);
    assert_eq!(summary.distinct_raters_count, 2);
    assert_eq!(
        summary.overall_human_model_pairwise_concordance_pct,
        Some(100.0)
    );
    assert!(summary.ppi_mean_human_rating_1_to_5.is_some());

    let pruned = remove_human_role_rating(&store, "Alvaro", "base-002::b", "2026-12-27T00:04:00Z");
    assert_eq!(pruned.ratings.len(), 3);

    let interleaved = interleave_seeds_across_writers(&[
        RawWriterSeed {
            card_id: "base-001".into(),
            writer: "a".into(),
            slot_tag: "t".into(),
            raw_line: "1".into(),
        },
        RawWriterSeed {
            card_id: "base-001".into(),
            writer: "a".into(),
            slot_tag: "t".into(),
            raw_line: "2".into(),
        },
        RawWriterSeed {
            card_id: "base-001".into(),
            writer: "b".into(),
            slot_tag: "t".into(),
            raw_line: "3".into(),
        },
    ]);
    assert_eq!(interleaved[0].writer, "a");
    assert_eq!(interleaved[1].writer, "b");
    assert_eq!(interleaved[2].writer, "a");
}

#[test]
fn canonical_16_power_icon_system_passes_rotational_orthogonality_and_wcag() {
    let segs = parse_svg_path_segments("M -0.5 -0.5 L 0.5-0.5 A 0.2 0.2 0 10 0.5 0.5 Z").unwrap();
    assert_eq!(segs.len(), 4);
    let scaled = transform_svg_path_uniform("M 0 0 L 1 1 Z", 0.5, 0.1, -0.1).unwrap();
    assert!(scaled.contains("0.6"));

    let report = evaluate_canonical_icon_system("2026-12-27");
    assert_eq!(report.total_glyphs, 16);
    assert_eq!(report.total_pairs_evaluated, 120);
    assert_eq!(report.total_rotated_comparisons, 720);
    assert!(
        report.max_pairwise_rotational_iou < 0.85,
        "unexpectedly high rotational IoU: {}",
        report.max_pairwise_rotational_iou
    );
    assert!(
        report.min_wcag_black_contrast_across_16_colors >= 7.0,
        "WCAG black-on-fill contrast dropped below 7:1: {}",
        report.min_wcag_black_contrast_across_16_colors
    );
}

#[test]
fn pointy_top_hex_clearance_matches_vertical_walls_and_slanted_apex_bounds() {
    let geom = build_static_card_geometry();
    let m = &geom.print;
    let r = m.role_hex_radius;
    let half_stroke = m.role_hex_border_width * 0.5;
    let a_prime = r * (3.0f64.sqrt() * 0.5) - half_stroke;
    let r_prime = a_prime / (3.0f64.sqrt() * 0.5);

    // Vertical wall region (|y| <= R'/2) has constant half-width = a' (NOT flat-top R')
    assert!((pointy_top_hex_half_width_at_y(0.0, r, half_stroke) - a_prime).abs() < 1e-6);
    assert!(
        (pointy_top_hex_half_width_at_y(r_prime * 0.45, r, half_stroke) - a_prime).abs() < 1e-6
    );
    // Slanted cap region (R'/2 < |y| < R') tapers linearly as (R' - |y|) * sqrt(3)
    let y_slant = r_prime * 0.75;
    let expected_slant = (r_prime - y_slant) * 3.0f64.sqrt();
    assert!(
        (pointy_top_hex_half_width_at_y(y_slant, r, half_stroke) - expected_slant).abs() < 1e-6
    );
    assert_eq!(pointy_top_hex_half_width_at_y(r_prime, r, half_stroke), 0.0);

    // Wide 1-line text whose half-width sits between a' (~31,076) and R' (~35,884):
    // 10 'w's => width = 10 * 0.86 * 7964.6 = 68,495 => half_w = 34,248 > a' (MUST be negative!)
    let wide_1_line = measure_multiline_role_clearance_mm("wwwwwwwwww");
    assert!(
        wide_1_line < 0.0,
        "pointy-top vertical wall must reject wide 1-line text exceeding a', got {wide_1_line}mm"
    );

    // Tall narrow 4-line text sits cleanly inside the upper/lower apices (|y| <= ~22k < R' ~35.9k)
    let tall_narrow_4_line = measure_multiline_role_clearance_mm("a\nb\nc\nd");
    assert!(
        tall_narrow_4_line > 4.0,
        "narrow 4-line text must have ample pointy-top apex headroom, got {tall_narrow_4_line}mm"
    );

    // Tall wide 4-line text hits the slanted upper/lower edges (R'/2 < |y| < R') before vertical walls
    let tall_wide_4_line = measure_multiline_role_clearance_mm("mmmmmm\nmmmmmm\nmmmmmm\nmmmmmm");
    let wide_2_line = measure_multiline_role_clearance_mm("mmmmmm\nmmmmmm");
    assert!(
        tall_wide_4_line < wide_2_line - 1.5,
        "slanted pointy-top edges must tighten clearance on tall wide 4-line text: 4-line={tall_wide_4_line} vs 2-line={wide_2_line}"
    );
}

#[test]
fn parse_json_object_from_text_handles_fences_nesting_stray_braces_and_rejects_garbage() {
    use lablife_jury::parse_json_object_from_text;

    // 1. Markdown fenced nested JSON with surrounding prose
    let fenced = "Here is the score:\n```json\n{\"score\": 8.5, \"nested\": {\"tags\": [\"wit\", \"clean\"]}}\n```\nThanks!";
    let v_fenced = parse_json_object_from_text(fenced).unwrap();
    assert_eq!(v_fenced["score"], 8.5);
    assert_eq!(v_fenced["nested"]["tags"][0], "wit");

    // 2. Stray leading `{` and trailing `}` in prose around valid JSON object
    let stray = "Note: format uses {placeholder} syntax.\n{\"note\": \"keeps { and } inside string\", \"ok\": true}\nextra closing brace }";
    let v_stray = parse_json_object_from_text(stray).unwrap();
    assert_eq!(v_stray["ok"], true);
    assert_eq!(v_stray["note"], "keeps { and } inside string");

    // 3. CLI result envelope wrapping a fenced JSON object
    let envelope = r#"{"result": "```json\n{\"inner\": 42}\n```", "usage": {"tokens": 12}}"#;
    let v_env = parse_json_object_from_text(envelope).unwrap();
    assert_eq!(v_env["inner"], 42);

    // 4. Truncated / non-object outputs must fail loudly (including truncated outer JSON with
    //    complete nested `{...}` sub-objects that must NEVER be returned silently!)
    assert!(parse_json_object_from_text("{\"unclosed\": 1").is_err());
    assert!(
        parse_json_object_from_text("{\"score\": 4, \"meta\": {\"ok\": true}, \"reason\": \"cut")
            .is_err()
    );
    assert!(parse_json_object_from_text("{\"score\": 4, \"meta\": {\"ok\": true}").is_err());
    assert!(
        parse_json_object_from_text(
            "```json\n{\"score\": 4, \"meta\": {\"ok\": true}, \"reason\": \"cut"
        )
        .is_err()
    );
    assert!(parse_json_object_from_text("[1, 2, 3]").is_err());
    assert!(parse_json_object_from_text("plain prose without braces").is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn cli_judge_provider_handles_timeout_and_multibyte_utf8_stderr() {
    use lablife_jury::{CliJudgeProvider, JudgeProvider, JudgeRequest, JuryError};
    use std::os::unix::fs::PermissionsExt;

    let tmp = std::env::temp_dir().join(format!("lablife-jury-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // 1. Timeout script (`exec sleep 10`) with 1s timeout
    let slow_script = tmp.join("slow-judge.sh");
    std::fs::write(&slow_script, "#!/bin/sh\nexec sleep 10\n").unwrap();
    std::fs::set_permissions(&slow_script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let slow_provider =
        CliJudgeProvider::new("slow-cli", slow_script.display().to_string(), vec![]);
    let req = JudgeRequest {
        model: "test-model".to_owned(),
        system_prompt: "sys".to_owned(),
        user_prompt: "usr".to_owned(),
        json_schema: None,
        max_tokens: 128,
        timeout_secs: 1,
    };
    let timeout_err = slow_provider
        .judge_json(&req)
        .await
        .expect_err("slow CLI must time out");
    assert!(
        matches!(timeout_err, JuryError::ProviderFailed { ref detail, .. } if detail.contains("timed out")),
        "unexpected timeout error: {timeout_err}"
    );

    // 2. Non-zero exit with >300 multi-byte UTF-8 chars on stderr (no panic on char boundary)
    let err_script = tmp.join("err-utf8-judge.sh");
    let multibyte_err = format!("{}—🔥{}", "a".repeat(298), "—🔥".repeat(80));
    std::fs::write(
        &err_script,
        format!("#!/bin/sh\nprintf '%s' '{multibyte_err}' >&2\nexit 17\n"),
    )
    .unwrap();
    std::fs::set_permissions(&err_script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let err_provider = CliJudgeProvider::new("err-cli", err_script.display().to_string(), vec![]);
    let exit_err = err_provider
        .judge_json(&req)
        .await
        .expect_err("non-zero CLI exit must fail");
    assert!(
        matches!(exit_err, JuryError::ProviderFailed { ref detail, .. } if detail.contains("17") && detail.contains('—')),
        "unexpected non-zero exit error: {exit_err}"
    );

    // 3. Valid CLI script emitting JSON envelope with stray trailing prose
    let ok_script = tmp.join("ok-judge.sh");
    std::fs::write(
        &ok_script,
        "#!/bin/sh\nprintf 'Note {meta}: {\"score\": 9, \"ok\": true} trailing }\n'\n",
    )
    .unwrap();
    std::fs::set_permissions(&ok_script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let ok_provider = CliJudgeProvider::new("ok-cli", ok_script.display().to_string(), vec![]);
    let parsed = ok_provider.judge_json(&req).await.unwrap();
    assert_eq!(parsed["score"], 9);
    assert_eq!(parsed["ok"], true);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn calibration_rejects_empty_raters_out_of_range_ratings_and_ignores_unknown_role_keys() {
    use lablife_jury::JuryError;

    let store = HumanRoleRatingsStore::default();

    // Empty, whitespace-only, and punctuation-only rater names all fail
    for bad_rater in ["", "   ", "---!!!"] {
        let res = upsert_human_role_rating(
            &store,
            &UpsertHumanRatingInput {
                rater_name: bad_rater,
                role_key: "base-001::a",
                card_id: "base-001",
                flat_name: "a",
                rating1_to5: 3,
                response_ms: None,
                now_iso: "2026-12-27T00:00:00Z",
            },
        );
        assert!(
            matches!(res, Err(JuryError::InvalidInput(ref msg)) if msg.contains("rater name")),
            "expected empty-rater error for {bad_rater:?}, got {res:?}"
        );
    }

    // Ratings 0 and 6 (outside 1..=5) fail
    for bad_rating in [0u8, 6u8, 255u8] {
        let res = upsert_human_role_rating(
            &store,
            &UpsertHumanRatingInput {
                rater_name: "Mike",
                role_key: "base-001::a",
                card_id: "base-001",
                flat_name: "a",
                rating1_to5: bad_rating,
                response_ms: None,
                now_iso: "2026-12-27T00:00:00Z",
            },
        );
        assert!(
            matches!(res, Err(JuryError::InvalidInput(ref msg)) if msg.contains("1..=5")),
            "expected range error for rating {bad_rating}, got {res:?}"
        );
    }

    // Ratings whose `role_key` is unknown to `model_composite100_by_role_key` are safely ignored
    let mut with_unknown = upsert_human_role_rating(
        &store,
        &UpsertHumanRatingInput {
            rater_name: "Mike",
            role_key: "base-999::unknown role",
            card_id: "base-999",
            flat_name: "unknown role",
            rating1_to5: 5,
            response_ms: None,
            now_iso: "2026-12-27T00:00:00Z",
        },
    )
    .unwrap();
    let model_map = HashMap::from([
        ("base-001::a".to_owned(), 82.0),
        ("base-002::b".to_owned(), 41.0),
    ]);
    let empty_summary = compute_human_ppi_calibration_summary(&with_unknown, &model_map);
    assert_eq!(empty_summary.total_ratings_count, 0);
    assert_eq!(empty_summary.distinct_raters_count, 0);
    assert!(
        empty_summary
            .overall_human_model_pairwise_concordance_pct
            .is_none()
    );
    assert!(empty_summary.ppi_mean_human_rating_1_to_5.is_none());

    with_unknown = upsert_human_role_rating(
        &with_unknown,
        &UpsertHumanRatingInput {
            rater_name: "Mike",
            role_key: "base-001::a",
            card_id: "base-001",
            flat_name: "a",
            rating1_to5: 5,
            response_ms: None,
            now_iso: "2026-12-27T00:01:00Z",
        },
    )
    .unwrap();
    let partial_summary = compute_human_ppi_calibration_summary(&with_unknown, &model_map);
    assert_eq!(partial_summary.total_ratings_count, 1);
    assert_eq!(partial_summary.distinct_roles_rated_count, 1);
}

#[test]
fn map_model_composite100_matches_lllab_human_role_rater_formula() {
    use lablife_jury::map_model_composite100_to_1to5;

    let vectors = [
        (0.0_f64, 1.15_f64),
        (25.0, 1.15),
        (50.0, 2.5103),
        (59.0, 3.0),
        (93.0, 4.85),
        (100.0, 4.85),
    ];
    for (composite100, expected) in vectors {
        let got = map_model_composite100_to_1to5(composite100);
        assert!(
            (got - expected).abs() < 1e-12,
            "map_model_composite100_to_1to5({composite100}) = {got}, expected {expected}"
        );
    }
}
