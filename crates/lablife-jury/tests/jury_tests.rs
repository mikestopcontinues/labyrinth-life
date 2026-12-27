#![allow(clippy::unwrap_used)]

use lablife_core::Power;
use lablife_jury::{
    All120Audit, All120AuditRow, CriticNotes, HumanRoleRatingsStore, MockJudgeProvider,
    RawModelScores10, RawWriterSeed, RoleComedicDevice, RoleOntology, RoleRegister,
    RoleSyntacticFrame, SetFitScoreInput, UpsertHumanRatingInput, WritersRoomPayload,
    assert_zero_rule_blurbs,
    classify_role_syntactic_frame, compute_human_ppi_calibration_summary,
    compute_syntactic_compression_gate_z, compute_unified_set_fit_score_100,
    evaluate_canonical_icon_system, evaluate_single_role_with_providers,
    interleave_seeds_across_writers, parse_svg_path_segments, remove_human_role_rating,
    resolve_custom_role_formatting, transform_svg_path_uniform, upsert_evaluated_custom_option,
    upsert_human_role_rating,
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

    let slop_z = compute_syntactic_compression_gate_z("lola, invoicing the moonlight of pun-parish", false);
    let clean_z = compute_syntactic_compression_gate_z("a nihilist with a five-year plan", false);
    assert!(slop_z < -1.5, "expected steep AI-slop penalty, got {slop_z}");
    assert!(clean_z >= 0.0, "expected clean archetype >= 0, got {clean_z}");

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
    assert!(good > bad + 25.0, "expected strong separation: good={good} vs bad={bad}");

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

    let (updated, saved, card) =
        upsert_evaluated_custom_option(&payload, &audit, "base-001", &formatted, &panel, None)
            .unwrap();
    assert_eq!(saved.option_number, 2);
    assert!(saved.is_user_custom);
    assert_eq!(card.options.len(), 2);
    assert_eq!(updated.prior_clinic_cards.len(), 1);

    // Upserting the same flatName reuses optionNumber = 2 cleanly.
    let (_, saved2, card2) =
        upsert_evaluated_custom_option(&updated, &audit, "base-001", &formatted, &panel, None)
            .unwrap();
    assert_eq!(saved2.option_number, 2);
    assert_eq!(card2.options.len(), 2);
}

#[test]
fn human_ppi_calibration_and_writer_interleaving() {
    let mut store = HumanRoleRatingsStore::default();
    store = upsert_human_role_rating(&store, &UpsertHumanRatingInput {
        rater_name: "Mike", role_key: "base-001::a", card_id: "base-001", flat_name: "a",
        rating1_to5: 5, response_ms: Some(1200), now_iso: "2026-12-27T00:00:00Z",
    }).unwrap();
    store = upsert_human_role_rating(&store, &UpsertHumanRatingInput {
        rater_name: "Mike", role_key: "base-002::b", card_id: "base-002", flat_name: "b",
        rating1_to5: 2, response_ms: Some(900), now_iso: "2026-12-27T00:01:00Z",
    }).unwrap();
    store = upsert_human_role_rating(&store, &UpsertHumanRatingInput {
        rater_name: "Alvaro", role_key: "base-001::a", card_id: "base-001", flat_name: "a",
        rating1_to5: 4, response_ms: None, now_iso: "2026-12-27T00:02:00Z",
    }).unwrap();
    store = upsert_human_role_rating(&store, &UpsertHumanRatingInput {
        rater_name: "Alvaro", role_key: "base-002::b", card_id: "base-002", flat_name: "b",
        rating1_to5: 1, response_ms: None, now_iso: "2026-12-27T00:03:00Z",
    }).unwrap();

    let model_map = HashMap::from([
        ("base-001::a".to_owned(), 88.0),
        ("base-002::b".to_owned(), 32.0),
        ("base-003::c".to_owned(), 64.0),
    ]);
    let summary = compute_human_ppi_calibration_summary(&store, &model_map);
    assert_eq!(summary.total_ratings_count, 4);
    assert_eq!(summary.distinct_raters_count, 2);
    assert_eq!(summary.overall_human_model_pairwise_concordance_pct, Some(100.0));
    assert!(summary.ppi_mean_human_rating_1_to_5.is_some());

    let pruned = remove_human_role_rating(&store, "Alvaro", "base-002::b", "2026-12-27T00:04:00Z");
    assert_eq!(pruned.ratings.len(), 3);

    let interleaved = interleave_seeds_across_writers(&[
        RawWriterSeed { card_id: "base-001".into(), writer: "a".into(), slot_tag: "t".into(), raw_line: "1".into() },
        RawWriterSeed { card_id: "base-001".into(), writer: "a".into(), slot_tag: "t".into(), raw_line: "2".into() },
        RawWriterSeed { card_id: "base-001".into(), writer: "b".into(), slot_tag: "t".into(), raw_line: "3".into() },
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
