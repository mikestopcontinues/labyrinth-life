#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use lablife_core::{Power, build_static_card_geometry};
use lablife_jury::{
    All120Audit, All120AuditRow, CriticNotes, HumanRoleRatingsStore, MockDecisionProvider,
    MockJudgeProvider, QueuedCardPromptSpec, RawModelScores10, RawWriterSeed, RoleComedicDevice,
    RoleOntology, RoleRegister, RoleSyntacticFrame, SetFitScoreInput, UpsertHumanRatingInput,
    UpsertOptionMetadata, WritersRoomPayload, assert_zero_rule_blurbs,
    build_queued_writer_pod_prompt, classify_role_syntactic_frame,
    compute_human_ppi_calibration_summary, compute_unified_set_fit_score_100,
    credible_band_kl_divergence, evaluate_canonical_icon_system,
    evaluate_single_role_with_providers, interleave_seeds_across_writers,
    measure_multiline_role_clearance_mm, parse_svg_path_segments, pointy_top_hex_half_width_at_y,
    remove_human_role_rating, resolve_custom_role_formatting, transform_svg_path_uniform,
    upsert_evaluated_option, upsert_human_role_rating,
};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use tempfile::TempDir;

fn test_temp_dir(prefix: &str) -> TempDir {
    tempfile::Builder::new()
        .prefix(&format!("{prefix}-"))
        .tempdir()
        .expect("create test temp dir")
}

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
fn unified_prompt_v2_scoring_removes_stratum_bias_and_double_penalties() {
    assert_eq!(
        classify_role_syntactic_frame("the mayor (by default)"),
        RoleSyntacticFrame::ParentheticalOrAppositiveTwist
    );
    assert_eq!(
        classify_role_syntactic_frame("a sugar daddy who splits the check"),
        RoleSyntacticFrame::ParticipialOrRelativeClause
    );

    let raw10 = RawModelScores10 {
        grok: 2.0, // zero weight under lambda=0.25 3-family vector
        fable: 8.5,
        astra: 8.4,
        carbon: 2.0, // zero weight under lambda=0.25 3-family vector
        decision2: 7.2,
    };
    let ai_score = compute_unified_set_fit_score_100(&SetFitScoreInput {
        flat_name: "a nihilist with a five-year plan",
        raw10,
        powers: [Power::Logic, Power::Philosophy],
        inhabitable_agency10: 9.0,
        ontology: Some(RoleOntology::HumanVocationalAspirational),
        register: Some(RoleRegister::DeadpanMetaRestraint),
        comedic_device: Some(RoleComedicDevice::SelfDetonatingOxymoron),
        is_canonical_original: false,
        set_harmony_pts: 2.0,
        plackett_luce_log_worth: 0.0,
        pooled_stats: None,
    });
    // Canonical vs AI receive the exact same score given identical Prompt-v2 inputs.
    let canon_score = compute_unified_set_fit_score_100(&SetFitScoreInput {
        flat_name: "a nihilist with a five-year plan",
        raw10,
        powers: [Power::Logic, Power::Philosophy],
        inhabitable_agency10: 9.0,
        ontology: Some(RoleOntology::HumanVocationalAspirational),
        register: Some(RoleRegister::DeadpanMetaRestraint),
        comedic_device: Some(RoleComedicDevice::SelfDetonatingOxymoron),
        is_canonical_original: true,
        set_harmony_pts: 2.0,
        plackett_luce_log_worth: 0.0,
        pooled_stats: None,
    });
    assert_eq!(
        ai_score, canon_score,
        "Prompt-v2 must eliminate canonical-vs-AI stratum bias"
    );

    // Changing grok and carbon (weight 0.0) does not perturb the score; changing register
    // or syntactic frame without changing raw model scores does NOT double-penalize!
    let alt_zero_weight = compute_unified_set_fit_score_100(&SetFitScoreInput {
        flat_name: "lola, invoicing the epistemological pun-parish",
        raw10: RawModelScores10 {
            grok: 10.0,
            carbon: 10.0,
            ..raw10
        },
        powers: [Power::Logic, Power::Philosophy],
        inhabitable_agency10: 9.0,
        ontology: Some(RoleOntology::HumanVocationalAspirational),
        register: Some(RoleRegister::AspirationalHumanWarmth),
        comedic_device: Some(RoleComedicDevice::NamedCharacterPathos),
        is_canonical_original: false,
        set_harmony_pts: 2.0,
        plackett_luce_log_worth: 0.0,
        pooled_stats: None,
    });
    assert_eq!(
        ai_score, alt_zero_weight,
        "grok/carbon weight=0.0 and no Prompt-v1 double-penalties"
    );

    // Orthogonal agency gate and peer set harmony remain active.
    let low_harmony_low_agency = compute_unified_set_fit_score_100(&SetFitScoreInput {
        flat_name: "a porcelain doorknob",
        raw10,
        powers: [Power::Logic, Power::Philosophy],
        inhabitable_agency10: 1.5,
        ontology: Some(RoleOntology::MythicCreatureOrOddity),
        register: Some(RoleRegister::DeadpanMetaRestraint),
        comedic_device: Some(RoleComedicDevice::SelfDetonatingOxymoron),
        is_canonical_original: false,
        set_harmony_pts: -15.0,
        plackett_luce_log_worth: 0.0,
        pooled_stats: None,
    });
    assert!(
        ai_score > low_harmony_low_agency + 20.0,
        "expected orthogonal agency+harmony separation: {ai_score} vs {low_harmony_low_agency}"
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

    let d2 = MockDecisionProvider::default_mock();

    let formatted = resolve_custom_role_formatting("a nihilist with a five-year plan").unwrap();
    let panel = evaluate_single_role_with_providers(
        [Power::Logic, Power::Philosophy],
        &formatted.flat_name,
        (&g, "grok-4.7"),
        (&f, "claude-fable-5-2"),
        (&a, "openai/gpt-6.3-astra"),
        (&c, "gemini-4-helium"),
        (&d2, "gemini-decision-2"),
    )
    .await
    .unwrap();
    assert_eq!(panel.decision2.voice1_to5, 4.15);
    assert_eq!(panel.decision2.agency1_to5, 4.4);
    assert_eq!(
        panel.panel_models.as_ref().map(|m| m.astra.as_str()),
        Some("openai/gpt-6.3-astra")
    );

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
    // Readability gate checks real legibility (WCAG AAA + balanced ink), NOT binary pixel-IoU.
    assert!(report.readability_gate_passed);
    assert!(report.readability_gate.wcag_aaa_passed);
    assert!(report.readability_gate.ink_balance_passed);
    assert!(report.readability_gate.passed);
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

    // Machado 2009 CVD diagnostics computed live from canonical OKLCH across mild (0.5) & severe (1.0).
    let find_mode = |m: lablife_jury::CvdMode| {
        report
            .cvd_diagnostics
            .iter()
            .find(|r| r.mode == m)
            .expect("missing CVD mode")
    };
    let normal = find_mode(lablife_jury::CvdMode::Normal);
    let deut_mild = find_mode(lablife_jury::CvdMode::DeuteranomalyMild);
    let prot_mild = find_mode(lablife_jury::CvdMode::ProtanomalyMild);
    let deut_sev = find_mode(lablife_jury::CvdMode::DeuteranopiaSevere);
    let prot_sev = find_mode(lablife_jury::CvdMode::ProtanopiaSevere);
    let trit_sev = find_mode(lablife_jury::CvdMode::TritanopiaSevere);

    assert_eq!(normal.pairs_under_6_count, 0);
    assert!((normal.min_delta_e_2000 - 8.0807).abs() < 0.01);
    assert_eq!(deut_sev.pairs_under_6_count, 15);
    assert!((deut_sev.min_delta_e_2000 - 0.8660).abs() < 0.01);
    assert_eq!(prot_sev.pairs_under_6_count, 10);
    assert!((prot_sev.min_delta_e_2000 - 0.1776).abs() < 0.01);
    assert_eq!(trit_sev.pairs_under_6_count, 6);
    assert!((trit_sev.min_delta_e_2000 - 2.3812).abs() < 0.01);
    // Mild anomalous trichromacy (s = 0.5) has strictly fewer/milder collisions than full dichromacy.
    assert!(deut_mild.pairs_under_6_count <= deut_sev.pairs_under_6_count);
    assert!(prot_mild.pairs_under_6_count <= prot_sev.pairs_under_6_count);
    assert!(deut_mild.min_delta_e_2000 > deut_sev.min_delta_e_2000);
    assert!(prot_mild.min_delta_e_2000 > prot_sev.min_delta_e_2000);
    assert_eq!(report.severe_cvd_pair_checks.len(), 21);
    // Computed severe set contains real Machado pair (gusto, faith), not stale hardcoded (charm, greed).
    assert!(
        report
            .severe_cvd_pair_checks
            .iter()
            .any(|p| p.power_a == "gusto" && p.power_b == "faith"
                || p.power_a == "faith" && p.power_b == "gusto")
    );
    assert!(
        !report
            .severe_cvd_pair_checks
            .iter()
            .any(|p| p.power_a == "charm" && p.power_b == "greed"
                || p.power_a == "greed" && p.power_b == "charm")
    );
}

#[test]
fn base_120_roles_clearance_separates_hard_clips_from_safe_margin_advisories() {
    use lablife_jury::{ClearanceStatus, DEFAULT_SAFE_MARGIN_MM, audit_roles_json_file};
    use std::path::Path;

    let base_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/roles/base.json");
    let report = audit_roles_json_file(&base_path, DEFAULT_SAFE_MARGIN_MM).unwrap();

    assert_eq!(report.total_roles, 120);
    assert_eq!(
        report.hard_clip_count + report.tight_margin_advisory_count + report.comfortable_count,
        120
    );
    // Exact verified baseline on data/roles/base.json: 1 hard clip (base-091 @ -0.22 mm),
    // 5 tight safe-margin advisories (0.0 <= mm < 1.5), 114 comfortable (>= 1.5 mm).
    assert_eq!(report.hard_clip_count, 1);
    assert_eq!(report.hard_clips[0].id, "base-091");
    assert_eq!(
        report.hard_clips[0].clearance_status,
        ClearanceStatus::HardClip
    );
    assert!((report.hard_clips[0].min_clearance_mm - (-0.22)).abs() < 0.01);
    assert_eq!(report.tight_margin_advisory_count, 5);
    assert!(report.tight_margin_advisories.iter().all(|r| {
        r.clearance_status == ClearanceStatus::TightMarginAdvisory
            && r.min_clearance_mm >= 0.0
            && r.min_clearance_mm < DEFAULT_SAFE_MARGIN_MM
    }));
    assert_eq!(report.comfortable_count, 114);
}

#[test]
fn check_clearance_rejects_negative_safe_margin_and_classifies_boundaries() {
    use lablife_jury::{ClearanceStatus, audit_roles_json_file, classify_clearance};
    use std::path::Path;

    assert_eq!(classify_clearance(-0.01, 1.5), ClearanceStatus::HardClip);
    assert_eq!(
        classify_clearance(0.0, 1.5),
        ClearanceStatus::TightMarginAdvisory
    );
    assert_eq!(
        classify_clearance(1.49, 1.5),
        ClearanceStatus::TightMarginAdvisory
    );
    assert_eq!(classify_clearance(1.5, 1.5), ClearanceStatus::Comfortable);

    let base_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/roles/base.json");
    assert!(audit_roles_json_file(&base_path, -0.5).is_err());
    assert!(audit_roles_json_file(&base_path, f64::NAN).is_err());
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

    let tmp = test_temp_dir("lablife-jury-cli");

    // 1. Timeout script (`exec sleep 10`) with 1s timeout
    let slow_script = tmp.path().join("slow-judge.sh");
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
    let err_script = tmp.path().join("err-utf8-judge.sh");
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
    let ok_script = tmp.path().join("ok-judge.sh");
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
    assert_eq!(empty_summary.dropped_rating_count, 1);
    assert_eq!(
        empty_summary.dropped_role_keys,
        vec!["base-999::unknown role".to_owned()]
    );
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
    assert_eq!(partial_summary.dropped_rating_count, 1);
    assert_eq!(
        partial_summary.dropped_role_keys,
        vec!["base-999::unknown role".to_owned()]
    );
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

fn make_audit_row(idx: usize, powers: [Power; 2]) -> All120AuditRow {
    All120AuditRow {
        id: format!("base-{idx:03}"),
        deck_rank: idx as u32,
        powers,
        flat_name: format!("a trapped {} clerk", powers[0].id()),
        print_name: format!("a trapped {}\nclerk", powers[0].id()),
        tier: "keep".to_owned(),
        min_clearance_mm: 2.4,
        iterate_votes_out_of4: 0,
        deck_composite100: 72.0,
        mean_punch10: 8.0,
        mean_appeal10: 7.9,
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
    }
}

struct DelayedFnProvider<F> {
    name: String,
    in_flight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    peak_in_flight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    handler: F,
}

impl<F> lablife_jury::JudgeProvider for DelayedFnProvider<F>
where
    F: Fn(&lablife_jury::JudgeRequest) -> (std::time::Duration, serde_json::Value) + Send + Sync,
{
    fn provider_name(&self) -> &str {
        &self.name
    }

    fn judge_json<'a>(
        &'a self,
        req: &'a lablife_jury::JudgeRequest,
    ) -> lablife_jury::provider::BoxFuture<'a, lablife_jury::JuryResult<serde_json::Value>> {
        use std::sync::atomic::Ordering;
        Box::pin(async move {
            let cur = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak_in_flight.fetch_max(cur, Ordering::SeqCst);
            let (delay, payload) = (self.handler)(req);
            tokio::time::sleep(delay).await;
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            Ok(payload)
        })
    }
}

struct AsyncFnProvider<F> {
    name: String,
    handler: F,
}

impl<F, Fut> lablife_jury::JudgeProvider for AsyncFnProvider<F>
where
    F: Fn(&lablife_jury::JudgeRequest) -> Fut + Send + Sync,
    Fut: std::future::Future<Output = serde_json::Value> + Send + 'static,
{
    fn provider_name(&self) -> &str {
        &self.name
    }

    fn judge_json<'a>(
        &'a self,
        req: &'a lablife_jury::JudgeRequest,
    ) -> lablife_jury::provider::BoxFuture<'a, lablife_jury::JuryResult<serde_json::Value>> {
        let fut = (self.handler)(req);
        Box::pin(async move { Ok(fut.await) })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn gen_roles_parallelizes_seed_scoring_deterministically_with_speedup() {
    use lablife_jury::{
        AudienceArtifactPaths, CriticPanelConfig, GenRolesWorkflowInput, QueuedGenRequest,
        QueuedGenStatus, run_gen_roles_workflow_with_panel, upsert_evaluated_option_in_place,
        write_json_atomically,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;
    use tokio::sync::{Barrier, Notify};

    const EXPECTED_CONCURRENCY: usize = 16;

    let tmp = test_temp_dir("lablife-jury-conc-seeds");

    let audit = All120Audit {
        ranked120: vec![
            make_audit_row(1, [Power::Logic, Power::Philosophy]),
            make_audit_row(2, [Power::ALL[2], Power::ALL[3]]),
        ],
        pooled_model_calibration_stats: None,
        extra: BTreeMap::new(),
    };
    let initial_wr = WritersRoomPayload {
        study_id: "conc-test".to_owned(),
        cards: Vec::new(),
        prior_clinic_cards: Vec::new(),
        extra: BTreeMap::new(),
    };

    let wr_path = tmp.path().join("wr.json");
    let audit_path = tmp.path().join("audit.json");
    let status_path = tmp.path().join("status.json");
    write_json_atomically(&wr_path, &initial_wr).unwrap();
    write_json_atomically(&audit_path, &audit).unwrap();

    // Gate the first 16 provider calls behind a Barrier (deterministic concurrency proof >= 16)
    // and serialize `base-001` completions in strict reverse interleaved order via Notify
    // (insp 4 -> insp 3 -> insp 1 -> insp 2) so deterministic `option_number` assignment is
    // proven without wall-clock sleeps!
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak_in_flight = Arc::new(AtomicUsize::new(0));
    let barrier_entered = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(EXPECTED_CONCURRENCY));

    let insp4_done = Arc::new((AtomicBool::new(false), Notify::new()));
    let insp3_done = Arc::new((AtomicBool::new(false), Notify::new()));
    let insp1_done = Arc::new((AtomicBool::new(false), Notify::new()));

    let wait_flag = |pair: Arc<(AtomicBool, Notify)>| async move {
        tokio::time::timeout(Duration::from_secs(5), async move {
            loop {
                let notified = pair.1.notified();
                if pair.0.load(Ordering::SeqCst) {
                    break;
                }
                notified.await;
            }
        })
        .await
        .expect("notify gate timed out waiting for predecessor");
    };

    let make_critic = |name: &str, wit_base: f64, order_gate: bool| {
        let in_f = Arc::clone(&in_flight);
        let peak = Arc::clone(&peak_in_flight);
        let entered = Arc::clone(&barrier_entered);
        let bar = Arc::clone(&barrier);
        let d4 = Arc::clone(&insp4_done);
        let d3 = Arc::clone(&insp3_done);
        let d1 = Arc::clone(&insp1_done);
        let p: Arc<dyn lablife_jury::JudgeProvider> = Arc::new(AsyncFnProvider {
            name: name.to_owned(),
            handler: move |req: &lablife_jury::JudgeRequest| {
                let in_f = Arc::clone(&in_f);
                let peak = Arc::clone(&peak);
                let entered = Arc::clone(&entered);
                let bar = Arc::clone(&bar);
                let d4 = Arc::clone(&d4);
                let d3 = Arc::clone(&d3);
                let d1 = Arc::clone(&d1);
                let is_logic_card = req.user_prompt.contains("a quiet logic inspector");
                let seed_num = if req.user_prompt.contains("inspector 1") {
                    1u8
                } else if req.user_prompt.contains("inspector 2") {
                    2u8
                } else if req.user_prompt.contains("inspector 3") {
                    3u8
                } else {
                    4u8
                };
                let bonus = match seed_num {
                    1 => 0.4,
                    2 => 0.3,
                    3 => 0.2,
                    _ => 0.1,
                };
                async move {
                    let cur = in_f.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(cur, Ordering::SeqCst);
                    if entered.fetch_add(1, Ordering::SeqCst) < EXPECTED_CONCURRENCY {
                        let _ = tokio::time::timeout(Duration::from_secs(5), bar.wait()).await;
                    }
                    if order_gate && is_logic_card {
                        match seed_num {
                            4 => {
                                d4.0.store(true, Ordering::SeqCst);
                                d4.1.notify_waiters();
                            }
                            3 => {
                                wait_flag(d4).await;
                                d3.0.store(true, Ordering::SeqCst);
                                d3.1.notify_waiters();
                            }
                            1 => {
                                wait_flag(d3).await;
                                d1.0.store(true, Ordering::SeqCst);
                                d1.1.notify_waiters();
                            }
                            2 => {
                                wait_flag(d1).await;
                            }
                            _ => {}
                        }
                    }
                    in_f.fetch_sub(1, Ordering::SeqCst);
                    json!({
                        "note": format!("note-{seed_num}"),
                        "labyrinthWit10": wit_base + bonus,
                        "deckFitAndAppeal10": 8.1,
                        "inhabitableAgency10": 8.7,
                        "ontology": "human_vocational_aspirational",
                        "worldLayer": "life_navigation_metaphor",
                        "register": "deadpan_meta_restraint",
                        "humanDomain": "commerce_hustle",
                        "comedicDevice": "self_detonating_oxymoron"
                    })
                }
            },
        });
        p
    };

    let panel = Arc::new(CriticPanelConfig {
        grok: (make_critic("d-grok", 8.0, true), "grok-4.7".to_owned()),
        fable: (
            make_critic("d-fable", 8.3, false),
            "claude-fable-5-2".to_owned(),
        ),
        astra: (
            make_critic("d-astra", 8.2, false),
            "openai/gpt-6.3-astra".to_owned(),
        ),
        carbon: (
            make_critic("d-carbon", 8.1, false),
            "gemini-4-helium".to_owned(),
        ),
        decision2: (
            Arc::new(MockDecisionProvider::default_mock()),
            "gemini-decision-2".to_owned(),
        ),
    });

    let input = GenRolesWorkflowInput {
        request: QueuedGenRequest {
            job_id: "conc-seed-job".to_owned(),
            card_ids: vec!["base-001".to_owned(), "base-002".to_owned()],
            ideas_per_card: Some(4),
            active_flat_names_by_card: BTreeMap::new(),
        },
        per_card_default: 4,
        status_path: Some(status_path.clone()),
        paths: AudienceArtifactPaths {
            primary_wr: wr_path.clone(),
            mirror_wr: wr_path.clone(),
            audit_file: audit_path,
        },
        dry_run: false,
        mock_panel: true,
    };

    let out = run_gen_roles_workflow_with_panel(&input, Arc::clone(&panel))
        .await
        .unwrap();

    assert!(out.ok);
    assert_eq!(out.cards_updated, 2);
    assert_eq!(out.ideas_added_total, 8);
    assert_eq!(out.added_by_card.get("base-001"), Some(&4));
    assert_eq!(out.added_by_card.get("base-002"), Some(&4));
    assert!(
        peak_in_flight.load(Ordering::SeqCst) >= EXPECTED_CONCURRENCY,
        "expected >= {EXPECTED_CONCURRENCY} concurrent provider calls (4 seeds * 4 critics), got {}",
        peak_in_flight.load(Ordering::SeqCst)
    );

    // Verify exact deterministic option_number ordering matches serial interleaved order,
    // NOT out-of-order completion order!
    let saved_wr: WritersRoomPayload =
        serde_json::from_str(&std::fs::read_to_string(&wr_path).unwrap()).unwrap();
    assert_eq!(saved_wr.prior_clinic_cards.len(), 2);
    assert_eq!(saved_wr.prior_clinic_cards[0].id, "base-001");
    assert_eq!(saved_wr.prior_clinic_cards[1].id, "base-002");

    // In interleaved order for mock seeds (k=0 fable, k=1 astra, k=2 fable, k=3 astra):
    //   astra-6.3 queue: [base-001 k=1 (insp 2), base-001 k=3 (insp 4), base-002 k=1, base-002 k=3]
    //   fable-5.2 queue: [base-001 k=0 (insp 1), base-001 k=2 (insp 3), base-002 k=0, base-002 k=2]
    // Interleaved order on base-001 is: insp 2 (#2), insp 1 (#3), insp 4 (#4), insp 3 (#5)!
    let card1 = &saved_wr.prior_clinic_cards[0];
    let num_by_name: HashMap<&str, u32> = card1
        .options
        .iter()
        .map(|o| (o.flat_name.as_str(), o.option_number))
        .collect();
    assert_eq!(num_by_name.get("a quiet logic inspector 2"), Some(&2));
    assert_eq!(num_by_name.get("a quiet logic inspector 1"), Some(&3));
    assert_eq!(num_by_name.get("a quiet logic inspector 4"), Some(&4));
    assert_eq!(num_by_name.get("a quiet logic inspector 3"), Some(&5));

    // Verify upsert_evaluated_option_in_place matches pure upsert_evaluated_option identically.
    let fmt = resolve_custom_role_formatting("a meticulous paradox clerk").unwrap();
    let single_panel = panel
        .evaluate_single_role([Power::Logic, Power::Philosophy], &fmt.flat_name)
        .await
        .unwrap();
    let meta = UpsertOptionMetadata {
        mechanism: "compact_badge",
        author_model: "fable-5.2",
        is_user_custom: false,
    };
    let (cloned_wr, opt_cloned, card_cloned) = upsert_evaluated_option(
        &saved_wr,
        &audit,
        "base-001",
        &fmt,
        &single_panel,
        None,
        meta,
    )
    .unwrap();
    let mut in_place_wr = saved_wr.clone();
    let (opt_in_place, card_in_place) = upsert_evaluated_option_in_place(
        &mut in_place_wr,
        &audit,
        "base-001",
        &fmt,
        &single_panel,
        None,
        meta,
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(&opt_cloned).unwrap(),
        serde_json::to_value(&opt_in_place).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&card_cloned).unwrap(),
        serde_json::to_value(&card_in_place).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&cloned_wr).unwrap(),
        serde_json::to_value(&in_place_wr).unwrap()
    );

    let final_status: QueuedGenStatus =
        serde_json::from_str(&std::fs::read_to_string(&status_path).unwrap()).unwrap();
    assert_eq!(final_status.state, "succeeded");
    assert_eq!(final_status.ideas_added_total, Some(8));
    assert_eq!(final_status.cards_updated, Some(2));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn gen_roles_parallelizes_writer_pod_chunks_with_deterministic_chunk_merge() {
    use lablife_jury::{
        AudienceArtifactPaths, CriticPanelConfig, GenRolesWorkflowInput, QueuedGenRequest,
        run_gen_roles_workflow_with_panel, write_json_atomically,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;
    use tokio::sync::{Barrier, Notify};

    const CARD_COUNT: usize = 10; // 4 writer pod chunks (3 + 3 + 3 + 1)
    const EXPECTED_POD_CONCURRENCY: usize = 4;
    const EXPECTED_CRITIC_CONCURRENCY: usize = 6;

    let tmp = test_temp_dir("lablife-jury-conc-pods");

    let rows: Vec<All120AuditRow> = (1..=CARD_COUNT)
        .map(|i| {
            let p0 = Power::ALL[(i - 1) % Power::ALL.len()];
            let p1 = Power::ALL[i % Power::ALL.len()];
            make_audit_row(i, [p0, p1])
        })
        .collect();
    let card_ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let audit = All120Audit {
        ranked120: rows,
        pooled_model_calibration_stats: None,
        extra: BTreeMap::new(),
    };
    let wr = WritersRoomPayload {
        study_id: "conc-pods".to_owned(),
        cards: Vec::new(),
        prior_clinic_cards: Vec::new(),
        extra: BTreeMap::new(),
    };

    let wr_path = tmp.path().join("wr.json");
    let audit_path = tmp.path().join("audit.json");
    write_json_atomically(&wr_path, &wr).unwrap();
    write_json_atomically(&audit_path, &audit).unwrap();

    let pod_in_flight = Arc::new(AtomicUsize::new(0));
    let pod_peak = Arc::new(AtomicUsize::new(0));
    let pod_barrier = Arc::new(Barrier::new(EXPECTED_POD_CONCURRENCY));
    let pod4_done = Arc::new((AtomicBool::new(false), Notify::new()));
    let pod3_done = Arc::new((AtomicBool::new(false), Notify::new()));
    let pod2_done = Arc::new((AtomicBool::new(false), Notify::new()));

    let critic_in_flight = Arc::new(AtomicUsize::new(0));
    let critic_peak = Arc::new(AtomicUsize::new(0));
    let critic_entered = Arc::new(AtomicUsize::new(0));
    let critic_barrier = Arc::new(Barrier::new(EXPECTED_CRITIC_CONCURRENCY));

    let wait_flag = |pair: Arc<(AtomicBool, Notify)>| async move {
        tokio::time::timeout(Duration::from_secs(5), async move {
            loop {
                let notified = pair.1.notified();
                if pair.0.load(Ordering::SeqCst) {
                    break;
                }
                notified.await;
            }
        })
        .await
        .expect("notify gate timed out waiting for predecessor");
    };

    // Fable handles both brainstorming pods (no json_schema) and critic scoring (json_schema = Some).
    // Barriers deterministically prove 4-way pod concurrency & 6-way seed scoring concurrency, while
    // Notify chaining forces strict reverse pod completion (4 -> 3 -> 2 -> 1) without sleeps!
    let pod_in_f = Arc::clone(&pod_in_flight);
    let pod_pk = Arc::clone(&pod_peak);
    let pod_bar = Arc::clone(&pod_barrier);
    let p4 = Arc::clone(&pod4_done);
    let p3 = Arc::clone(&pod3_done);
    let p2 = Arc::clone(&pod2_done);
    let crit_in_f = Arc::clone(&critic_in_flight);
    let crit_pk = Arc::clone(&critic_peak);
    let crit_ent = Arc::clone(&critic_entered);
    let crit_bar = Arc::clone(&critic_barrier);

    let fable: Arc<dyn lablife_jury::JudgeProvider> = Arc::new(AsyncFnProvider {
        name: "pod-and-critic-fable".to_owned(),
        handler: move |req: &lablife_jury::JudgeRequest| {
            let is_pod = req.json_schema.is_none();
            if is_pod {
                assert!(
                    req.max_tokens >= 8192,
                    "writer pod max_tokens must be >= 8192 to avoid thinking truncation, got {}",
                    req.max_tokens
                );
                assert_eq!(
                    req.timeout_secs, 180,
                    "writer pod timeout_secs must match critic panel (180s)"
                );
            }
            let pod_idx = if req.user_prompt.contains("queued-pod-1-of-4") {
                1usize
            } else if req.user_prompt.contains("queued-pod-2-of-4") {
                2
            } else if req.user_prompt.contains("queued-pod-3-of-4") {
                3
            } else {
                4
            };
            let pod_in_f = Arc::clone(&pod_in_f);
            let pod_pk = Arc::clone(&pod_pk);
            let pod_bar = Arc::clone(&pod_bar);
            let p4 = Arc::clone(&p4);
            let p3 = Arc::clone(&p3);
            let p2 = Arc::clone(&p2);
            let crit_in_f = Arc::clone(&crit_in_f);
            let crit_pk = Arc::clone(&crit_pk);
            let crit_ent = Arc::clone(&crit_ent);
            let crit_bar = Arc::clone(&crit_bar);

            async move {
                if is_pod {
                    let cur = pod_in_f.fetch_add(1, Ordering::SeqCst) + 1;
                    pod_pk.fetch_max(cur, Ordering::SeqCst);
                    let _ = tokio::time::timeout(Duration::from_secs(5), pod_bar.wait()).await;
                    match pod_idx {
                        4 => {
                            p4.0.store(true, Ordering::SeqCst);
                            p4.1.notify_waiters();
                        }
                        3 => {
                            wait_flag(p4).await;
                            p3.0.store(true, Ordering::SeqCst);
                            p3.1.notify_waiters();
                        }
                        2 => {
                            wait_flag(p3).await;
                            p2.0.store(true, Ordering::SeqCst);
                            p2.1.notify_waiters();
                        }
                        _ => {
                            wait_flag(p2).await;
                        }
                    }
                    pod_in_f.fetch_sub(1, Ordering::SeqCst);
                    let (start, end) = match pod_idx {
                        1 => (1usize, 3usize),
                        2 => (4, 6),
                        3 => (7, 9),
                        _ => (10, 10),
                    };
                    let pitches: Vec<serde_json::Value> = (start..=end)
                        .map(|idx| {
                            json!({
                                "cardId": format!("base-{idx:03}"),
                                "slotTag": "COMPACT_BADGE",
                                "rawLine": format!("a poised guild auditor {idx}")
                            })
                        })
                        .collect();
                    json!({ "pitches": pitches })
                } else {
                    let cur = crit_in_f.fetch_add(1, Ordering::SeqCst) + 1;
                    crit_pk.fetch_max(cur, Ordering::SeqCst);
                    if crit_ent.fetch_add(1, Ordering::SeqCst) < EXPECTED_CRITIC_CONCURRENCY {
                        let _ = tokio::time::timeout(Duration::from_secs(5), crit_bar.wait()).await;
                    }
                    crit_in_f.fetch_sub(1, Ordering::SeqCst);
                    json!({
                        "note": "pod critic note",
                        "labyrinthWit10": 8.3,
                        "deckFitAndAppeal10": 8.1,
                        "inhabitableAgency10": 8.7,
                        "ontology": "human_vocational_aspirational",
                        "worldLayer": "life_navigation_metaphor",
                        "register": "deadpan_meta_restraint",
                        "humanDomain": "commerce_hustle",
                        "comedicDevice": "self_detonating_oxymoron"
                    })
                }
            }
        },
    });

    let critic_stub = |name: &str| -> Arc<dyn lablife_jury::JudgeProvider> {
        Arc::new(MockJudgeProvider::new(
            name,
            json!({
                "note": "fast critic",
                "labyrinthWit10": 8.1,
                "deckFitAndAppeal10": 8.0,
                "inhabitableAgency10": 8.5,
                "ontology": "human_vocational_aspirational",
                "worldLayer": "life_navigation_metaphor",
                "register": "deadpan_meta_restraint",
                "humanDomain": "commerce_hustle",
                "comedicDevice": "self_detonating_oxymoron"
            }),
        ))
    };

    let panel = Arc::new(CriticPanelConfig {
        grok: (critic_stub("grok"), "grok-4.7".to_owned()),
        fable: (fable, "claude-fable-5-2".to_owned()),
        astra: (critic_stub("astra"), "openai/gpt-6.3-astra".to_owned()),
        carbon: (critic_stub("carbon"), "gemini-4-helium".to_owned()),
        decision2: (
            Arc::new(MockDecisionProvider::default_mock()),
            "gemini-decision-2".to_owned(),
        ),
    });

    let input = GenRolesWorkflowInput {
        request: QueuedGenRequest {
            job_id: "conc-pods-job".to_owned(),
            card_ids: card_ids.clone(),
            ideas_per_card: Some(1),
            active_flat_names_by_card: BTreeMap::new(),
        },
        per_card_default: 1,
        status_path: None,
        paths: AudienceArtifactPaths {
            primary_wr: wr_path.clone(),
            mirror_wr: wr_path.clone(),
            audit_file: audit_path,
        },
        dry_run: false,
        mock_panel: false,
    };

    let out = run_gen_roles_workflow_with_panel(&input, panel)
        .await
        .unwrap();

    assert_eq!(out.cards_updated, CARD_COUNT);
    assert_eq!(out.ideas_added_total, CARD_COUNT);
    assert!(
        pod_peak.load(Ordering::SeqCst) >= EXPECTED_POD_CONCURRENCY,
        "expected >= {EXPECTED_POD_CONCURRENCY} concurrent writer pods, got {}",
        pod_peak.load(Ordering::SeqCst)
    );
    assert!(
        critic_peak.load(Ordering::SeqCst) >= EXPECTED_CRITIC_CONCURRENCY,
        "expected >= {EXPECTED_CRITIC_CONCURRENCY} concurrent seed scorings, got {}",
        critic_peak.load(Ordering::SeqCst)
    );

    // Deterministic chunk-index merge preserves exact base-001..base-016 card insertion order!
    let saved_wr: WritersRoomPayload =
        serde_json::from_str(&std::fs::read_to_string(&wr_path).unwrap()).unwrap();
    let got_ids: Vec<String> = saved_wr
        .prior_clinic_cards
        .iter()
        .map(|c| c.id.clone())
        .collect();
    assert_eq!(got_ids, card_ids);
}

#[cfg(feature = "http")]
#[tokio::test]
async fn anthropic_and_gemini_providers_retry_transient_429_and_503_and_never_retry_400() {
    use lablife_jury::{
        AnthropicJudgeProvider, GeminiJudgeProvider, JudgeProvider, JudgeRequest, JuryError,
    };
    use std::collections::VecDeque;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    struct MockHttpServer {
        base_url: String,
        attempts: Arc<AtomicUsize>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl MockHttpServer {
        fn spawn(responses: Vec<(&'static str, &'static str, &'static str)>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let attempts = Arc::new(AtomicUsize::new(0));
            let attempts_srv = Arc::clone(&attempts);
            let queue = Arc::new(Mutex::new(VecDeque::from(responses)));
            let expected = queue.lock().unwrap().len();

            let handle = std::thread::spawn(move || {
                for _ in 0..expected {
                    let Ok((mut stream, _)) = listener.accept() else {
                        break;
                    };
                    let mut raw = Vec::with_capacity(4096);
                    let mut buf = [0u8; 4096];
                    let mut expected_total: Option<usize> = None;
                    loop {
                        let n = stream.read(&mut buf).unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&buf[..n]);
                        if expected_total.is_none()
                            && let Some(header_end) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            let header_str = String::from_utf8_lossy(&raw[..header_end]);
                            let content_len = header_str
                                .lines()
                                .find_map(|line| {
                                    let (k, v) = line.split_once(':')?;
                                    k.eq_ignore_ascii_case("content-length")
                                        .then(|| v.trim().parse::<usize>().ok())
                                        .flatten()
                                })
                                .unwrap_or(0);
                            expected_total = Some(header_end + 4 + content_len);
                        }
                        if let Some(total) = expected_total
                            && raw.len() >= total
                        {
                            break;
                        }
                    }
                    attempts_srv.fetch_add(1, Ordering::SeqCst);
                    let (status, extra_header, body) = queue
                        .lock()
                        .unwrap()
                        .pop_front()
                        .unwrap_or(("500 Internal Server Error", "", "{}"));
                    let resp = format!(
                        "HTTP/1.1 {status}\r\n{extra_header}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                }
            });

            Self {
                base_url: format!("http://{addr}"),
                attempts,
                handle: Some(handle),
            }
        }

        fn join(mut self) -> usize {
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
            self.attempts.load(Ordering::SeqCst)
        }
    }

    let req = JudgeRequest {
        model: "test-model".to_owned(),
        system_prompt: "sys".to_owned(),
        user_prompt: "usr".to_owned(),
        json_schema: None,
        max_tokens: 128,
        timeout_secs: 10,
    };

    // 1. Anthropic recovers after transient 429 (Retry-After: 0) + 503 -> 200 OK.
    let srv_anth = MockHttpServer::spawn(vec![
        (
            "429 Too Many Requests",
            "Retry-After: 0\r\n",
            r#"{"error":"rate_limit"}"#,
        ),
        ("503 Service Unavailable", "", r#"{"error":"overloaded"}"#),
        (
            "200 OK",
            "",
            r#"{"content":[{"type":"text","text":"{\"score\":9,\"provider\":\"anthropic\"}"}]}"#,
        ),
    ]);
    let anth = AnthropicJudgeProvider::new("test-key")
        .with_endpoint(format!("{}/v1/messages", srv_anth.base_url))
        .with_retry_base_delay_ms(5);
    let anth_res = anth.judge_json(&req).await.unwrap();
    assert_eq!(anth_res["score"], 9);
    assert_eq!(anth_res["provider"], "anthropic");
    assert_eq!(srv_anth.join(), 3);

    // 2. Gemini recovers after transient 429 (Retry-After: 0) + 503 -> 200 OK.
    let srv_gem = MockHttpServer::spawn(vec![
        (
            "429 Too Many Requests",
            "Retry-After: 0\r\n",
            r#"{"error":"quota"}"#,
        ),
        ("503 Service Unavailable", "", r#"{"error":"unavailable"}"#),
        (
            "200 OK",
            "",
            r#"{"candidates":[{"content":{"parts":[{"text":"{\"score\":8,\"provider\":\"gemini\"}"}]}}]}"#,
        ),
    ]);
    let gem = GeminiJudgeProvider::new("test-key")
        .with_base_url(format!("{}/v1beta/models", srv_gem.base_url))
        .with_retry_base_delay_ms(5);
    let gem_res = gem.judge_json(&req).await.unwrap();
    assert_eq!(gem_res["score"], 8);
    assert_eq!(gem_res["provider"], "gemini");
    assert_eq!(srv_gem.join(), 3);

    // 3. HTTP 400 Bad Request must NOT retry (Anthropic & Gemini both stop at exactly 1 attempt).
    let srv_anth_400 = MockHttpServer::spawn(vec![(
        "400 Bad Request",
        "",
        r#"{"error":"invalid_request"}"#,
    )]);
    let anth_400 = AnthropicJudgeProvider::new("test-key")
        .with_endpoint(format!("{}/v1/messages", srv_anth_400.base_url))
        .with_retry_base_delay_ms(5);
    let err_a400 = anth_400.judge_json(&req).await.unwrap_err();
    assert!(
        matches!(err_a400, JuryError::ProviderFailed { ref detail, .. } if detail.contains("400")),
        "expected HTTP 400 error, got: {err_a400}"
    );
    assert_eq!(srv_anth_400.join(), 1);

    let srv_gem_400 = MockHttpServer::spawn(vec![(
        "400 Bad Request",
        "",
        r#"{"error":"invalid_argument"}"#,
    )]);
    let gem_400 = GeminiJudgeProvider::new("test-key")
        .with_base_url(format!("{}/v1beta/models", srv_gem_400.base_url))
        .with_retry_base_delay_ms(5);
    let err_g400 = gem_400.judge_json(&req).await.unwrap_err();
    assert!(
        matches!(err_g400, JuryError::ProviderFailed { ref detail, .. } if detail.contains("400")),
        "expected HTTP 400 error, got: {err_g400}"
    );
    assert_eq!(srv_gem_400.join(), 1);

    // 4. Exhausted transient 503 fails cleanly after exactly 3 attempts.
    let srv_exhaust = MockHttpServer::spawn(vec![
        ("503 Service Unavailable", "", r#"{"error":"try1"}"#),
        ("503 Service Unavailable", "", r#"{"error":"try2"}"#),
        ("503 Service Unavailable", "", r#"{"error":"try3"}"#),
    ]);
    let gem_exhaust = GeminiJudgeProvider::new("test-key")
        .with_base_url(format!("{}/v1beta/models", srv_exhaust.base_url))
        .with_retry_base_delay_ms(5);
    let err_ex = gem_exhaust.judge_json(&req).await.unwrap_err();
    assert!(
        matches!(err_ex, JuryError::ProviderFailed { ref detail, .. } if detail.contains("503") && detail.contains("try3")),
        "expected final attempt 503 error, got: {err_ex}"
    );
    assert_eq!(srv_exhaust.join(), 3);
}

#[test]
fn transform_svg_path_uniform_treats_initial_lowercase_m_as_absolute_and_subsequent_pairs_relative()
{
    // Per W3C SVG Path spec, the first pair of an initial lowercase `m` is absolute while
    // subsequent pairs in the same `m` command are relative (`l`), and any later `m` after `z` is relative.
    let transformed =
        transform_svg_path_uniform("m 1 2 3 4 z m 5 -1 2 0 z", 2.0, 10.0, 20.0).unwrap();
    assert_eq!(transformed, "m 12 24 l 6 8 z m 10 -2 l 4 0 z");

    // Initial lowercase `m 0 0 l 1 0 0 1 z` must translate its origin by (dx, dy) just like uppercase `M`
    let lower = transform_svg_path_uniform("m 0 0 1 0 0 1 z", 0.5, 0.25, -0.5).unwrap();
    let upper = transform_svg_path_uniform("M 0 0 l 1 0 0 1 z", 0.5, 0.25, -0.5).unwrap();
    assert_eq!(lower.replacen('m', "M", 1), upper);
}

#[tokio::test]
async fn gen_roles_drops_hallucinated_card_ids_before_critic_scoring_or_upsert() {
    use lablife_jury::{
        AudienceArtifactPaths, CriticPanelConfig, GenRolesWorkflowInput, QueuedGenRequest,
        run_gen_roles_workflow_with_panel, write_json_atomically,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    let tmp = test_temp_dir("lablife-jury-allowlist");

    // Both base-001 and base-002 exist in the audit, but ONLY base-001 is requested!
    let audit = All120Audit {
        ranked120: vec![
            make_audit_row(1, [Power::ALL[0], Power::ALL[1]]),
            make_audit_row(2, [Power::ALL[2], Power::ALL[3]]),
        ],
        pooled_model_calibration_stats: None,
        extra: BTreeMap::new(),
    };
    let wr = WritersRoomPayload {
        study_id: "allowlist-guard".to_owned(),
        cards: Vec::new(),
        prior_clinic_cards: Vec::new(),
        extra: BTreeMap::new(),
    };
    let wr_path = tmp.path().join("wr.json");
    let audit_path = tmp.path().join("audit.json");
    write_json_atomically(&wr_path, &wr).unwrap();
    write_json_atomically(&audit_path, &audit).unwrap();

    let critic_calls = Arc::new(AtomicUsize::new(0));
    let critic_calls_fable = Arc::clone(&critic_calls);
    let dummy_in_flight = Arc::new(AtomicUsize::new(0));
    let dummy_peak = Arc::new(AtomicUsize::new(0));

    // Writer LLM hallucinates pitches for unrequested `base-002` (exists in audit!) and `base-999`
    // alongside the legitimately requested `base-001`.
    let fable: Arc<dyn lablife_jury::JudgeProvider> = Arc::new(DelayedFnProvider {
        name: "hallucinating-writer-and-critic".to_owned(),
        in_flight: dummy_in_flight,
        peak_in_flight: dummy_peak,
        handler: move |req: &lablife_jury::JudgeRequest| {
            if req.json_schema.is_none() {
                (
                    Duration::from_millis(1),
                    json!({
                        "pitches": [
                            { "cardId": "base-002", "slotTag": "COMPACT_BADGE", "rawLine": "an unrequested card intruder" },
                            { "cardId": "base-999", "slotTag": "COMPACT_BADGE", "rawLine": "a phantom card halluciation" },
                            { "cardId": "base-001", "slotTag": "COMPACT_BADGE", "rawLine": "a poised guild auditor" }
                        ]
                    }),
                )
            } else {
                critic_calls_fable.fetch_add(1, Ordering::SeqCst);
                (
                    Duration::from_millis(1),
                    json!({
                        "note": "critic note",
                        "labyrinthWit10": 8.4,
                        "deckFitAndAppeal10": 8.2,
                        "inhabitableAgency10": 8.6,
                        "ontology": "human_vocational_aspirational",
                        "worldLayer": "life_navigation_metaphor",
                        "register": "deadpan_meta_restraint",
                        "humanDomain": "commerce_hustle",
                        "comedicDevice": "self_detonating_oxymoron"
                    }),
                )
            }
        },
    });

    let critic_stub = |name: &str| -> Arc<dyn lablife_jury::JudgeProvider> {
        Arc::new(MockJudgeProvider::new(
            name,
            json!({
                "note": "critic",
                "labyrinthWit10": 8.2,
                "deckFitAndAppeal10": 8.1,
                "inhabitableAgency10": 8.5,
                "ontology": "human_vocational_aspirational",
                "worldLayer": "life_navigation_metaphor",
                "register": "deadpan_meta_restraint",
                "humanDomain": "commerce_hustle",
                "comedicDevice": "self_detonating_oxymoron"
            }),
        ))
    };

    let panel = Arc::new(CriticPanelConfig {
        grok: (critic_stub("grok"), "grok-4.7".to_owned()),
        fable: (fable, "claude-fable-5-2".to_owned()),
        astra: (critic_stub("astra"), "openai/gpt-6.3-astra".to_owned()),
        carbon: (critic_stub("carbon"), "gemini-4-helium".to_owned()),
        decision2: (
            Arc::new(MockDecisionProvider::default_mock()),
            "gemini-decision-2".to_owned(),
        ),
    });

    let input = GenRolesWorkflowInput {
        request: QueuedGenRequest {
            job_id: "allowlist-job".to_owned(),
            card_ids: vec!["base-001".to_owned()],
            ideas_per_card: Some(2),
            active_flat_names_by_card: BTreeMap::new(),
        },
        per_card_default: 2,
        status_path: None,
        paths: AudienceArtifactPaths {
            primary_wr: wr_path.clone(),
            mirror_wr: wr_path.clone(),
            audit_file: audit_path,
        },
        dry_run: false,
        mock_panel: false,
    };

    let out = run_gen_roles_workflow_with_panel(&input, panel)
        .await
        .unwrap();
    assert_eq!(out.cards_updated, 1);
    assert_eq!(out.ideas_added_total, 1);
    assert_eq!(out.added_by_card.get("base-001"), Some(&1));
    assert!(
        !out.added_by_card.contains_key("base-002"),
        "hallucinated cardId `base-002` must not be upserted"
    );
    assert!(
        !out.added_by_card.contains_key("base-999"),
        "hallucinated cardId `base-999` must not be upserted"
    );
    assert_eq!(
        critic_calls.load(Ordering::SeqCst),
        1,
        "hallucinated cardIds must be dropped BEFORE burning critic API calls"
    );

    let saved_wr: WritersRoomPayload =
        serde_json::from_str(&std::fs::read_to_string(&wr_path).unwrap()).unwrap();
    let saved_ids: Vec<&str> = saved_wr
        .cards
        .iter()
        .chain(saved_wr.prior_clinic_cards.iter())
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(saved_ids, vec!["base-001"]);
}

#[test]
fn calibrate_files_auto_discovers_sibling_pool_merges_with_all120_and_fails_loud_on_unmatched() {
    use lablife_jury::{
        CALIBRATION_POOL_FILENAME, HumanRoleCalibrationPool, HumanRoleCalibrationPoolEntry,
        JuryError, build_calibration_model_map, run_calibrate_files, write_json_atomically,
    };

    let tmp = test_temp_dir("lablife-jury-cal-pool");

    let mut row1 = make_audit_row(1, [Power::ALL[0], Power::ALL[1]]);
    row1.flat_name = "canon only".to_owned();
    row1.deck_composite100 = 72.0;
    let mut row2 = make_audit_row(2, [Power::ALL[2], Power::ALL[3]]);
    row2.flat_name = "shared role".to_owned();
    row2.deck_composite100 = 40.0;
    let audit = All120Audit {
        ranked120: vec![row1, row2],
        pooled_model_calibration_stats: None,
        extra: BTreeMap::new(),
    };

    let mut store = HumanRoleRatingsStore::default();
    for (rk, cid, flat, score) in [
        ("base-001::canon only", "base-001", "canon only", 4),
        ("base-002::shared role", "base-002", "shared role", 5),
        ("base-003::ai candidate", "base-003", "ai candidate", 5),
    ] {
        store = upsert_human_role_rating(
            &store,
            &UpsertHumanRatingInput {
                rater_name: "Mike",
                role_key: rk,
                card_id: cid,
                flat_name: flat,
                rating1_to5: score,
                response_ms: Some(1500),
                now_iso: "2026-12-28T00:00:00Z",
            },
        )
        .unwrap();
    }

    let ratings_path = tmp.path().join("human-role-ratings.json");
    let audit_path = tmp.path().join("all-120-roles-deck-audit.json");
    write_json_atomically(&ratings_path, &store).unwrap();
    write_json_atomically(&audit_path, &audit).unwrap();

    // 1. Without calibration pool and allow_unmatched=false -> fails loudly on unmatched AI candidate!
    let err = run_calibrate_files(&ratings_path, Some(&audit_path), None, false).unwrap_err();
    assert!(
        matches!(err, JuryError::InvalidInput(ref msg) if msg.contains("dropped 1 of 3") && msg.contains("base-003::ai candidate")),
        "expected fail-loud unmatched error, got: {err}"
    );

    // 2. With allow_unmatched=true -> returns summary with explicit dropped_rating_count & sample keys.
    let partial = run_calibrate_files(&ratings_path, Some(&audit_path), None, true).unwrap();
    assert_eq!(partial.total_ratings_count, 2);
    assert_eq!(partial.dropped_rating_count, 1);
    assert_eq!(
        partial.dropped_role_keys,
        vec!["base-003::ai candidate".to_owned()]
    );

    // 3. Place sibling human-role-calibration-pool.json next to ratings -> auto-discovered & merged!
    let pool = HumanRoleCalibrationPool {
        pool_id: "test-pool".to_owned(),
        roles: vec![
            HumanRoleCalibrationPoolEntry {
                role_key: "base-002::shared role".to_owned(),
                model_composite100: 88.0,
            },
            HumanRoleCalibrationPoolEntry {
                role_key: "base-003::ai candidate".to_owned(),
                model_composite100: 91.0,
            },
        ],
    };
    let merged_map = build_calibration_model_map(Some(&audit), Some(&pool));
    assert_eq!(merged_map.get("base-001::canon only"), Some(&72.0));
    assert_eq!(
        merged_map.get("base-002::shared role"),
        Some(&88.0),
        "calibration pool score must take precedence on overlapping roles"
    );
    assert_eq!(merged_map.get("base-003::ai candidate"), Some(&91.0));

    let sibling_pool_path = tmp.path().join(CALIBRATION_POOL_FILENAME);
    write_json_atomically(&sibling_pool_path, &pool).unwrap();

    let full = run_calibrate_files(&ratings_path, Some(&audit_path), None, false).unwrap();
    assert_eq!(full.total_ratings_count, 3);
    assert_eq!(full.dropped_rating_count, 0);
    assert_eq!(full.dropped_role_keys, Vec::<String>::new());

    // 4. Explicit --pool from another directory works even when --audit is omitted if pool covers all ratings.
    let mut pool_only_store = HumanRoleRatingsStore::default();
    pool_only_store = upsert_human_role_rating(
        &pool_only_store,
        &UpsertHumanRatingInput {
            rater_name: "Mike",
            role_key: "base-003::ai candidate",
            card_id: "base-003",
            flat_name: "ai candidate",
            rating1_to5: 5,
            response_ms: None,
            now_iso: "2026-12-28T00:00:00Z",
        },
    )
    .unwrap();
    let other_dir = tmp.path().join("other");
    std::fs::create_dir_all(&other_dir).unwrap();
    let other_ratings = other_dir.join("ratings.json");
    write_json_atomically(&other_ratings, &pool_only_store).unwrap();
    let pool_only =
        run_calibrate_files(&other_ratings, None, Some(&sibling_pool_path), false).unwrap();
    assert_eq!(pool_only.total_ratings_count, 1);
    assert_eq!(pool_only.dropped_rating_count, 0);
}

#[cfg(unix)]
#[tokio::test]
async fn cli_judge_provider_timeout_kills_child_and_grandchild_process_group() {
    use lablife_jury::{CliJudgeProvider, JudgeProvider, JudgeRequest, JuryError};
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    let tmp = test_temp_dir("lablife-cli-pgid");

    let pid_file = tmp.path().join("grandchild.pid");
    let script_path = tmp.path().join("hang-with-grandchild.sh");
    let script = format!(
        "#!/bin/sh\nsleep 30 &\necho $! > \"{}\"\nsleep 30\n",
        pid_file.display()
    );
    std::fs::write(&script_path, script).unwrap();
    std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755)).unwrap();

    let provider = CliJudgeProvider::new("fake-cli", script_path.display().to_string(), Vec::new());
    let req = JudgeRequest {
        model: "test-model".to_owned(),
        system_prompt: String::new(),
        user_prompt: "ping".to_owned(),
        json_schema: None,
        max_tokens: 64,
        timeout_secs: 1,
    };

    let err = provider.judge_json(&req).await.unwrap_err();
    assert!(
        matches!(err, JuryError::ProviderFailed { ref detail, .. } if detail.contains("timed out")),
        "expected timeout error, got: {err}"
    );

    let pid_str = std::fs::read_to_string(&pid_file).expect("grandchild pid file written");
    let grandchild_pid: i32 = pid_str.trim().parse().expect("numeric grandchild pid");

    let mut alive = true;
    for _ in 0..20 {
        let status = std::process::Command::new("kill")
            .args(["-0", &grandchild_pid.to_string()])
            .status()
            .unwrap();
        if !status.success() {
            alive = false;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    if alive {
        let _ = std::process::Command::new("kill")
            .args(["-KILL", &grandchild_pid.to_string()])
            .status();
    }
    assert!(
        !alive,
        "grandchild process {grandchild_pid} must be terminated when CliJudgeProvider times out"
    );
}

#[test]
fn credible_band_kl_generalized_bregman_parity_and_monotonicity() {
    // working-baseline-v1 ontology 95% credible bands (cross-language golden parity with roleHealth.test.ts)
    let bands: HashMap<RoleOntology, (f64, f64)> = HashMap::from([
        (RoleOntology::HumanVocationalAspirational, (0.594, 0.706)),
        (RoleOntology::HumanRelationalPersona, (0.226, 0.332)),
        (RoleOntology::MythicCreatureOrOddity, (0.041, 0.101)),
    ]);

    let make_shares = |voc: f64, rel: f64, odd: f64| -> HashMap<RoleOntology, f64> {
        HashMap::from([
            (RoleOntology::HumanVocationalAspirational, voc),
            (RoleOntology::HumanRelationalPersona, rel),
            (RoleOntology::MythicCreatureOrOddity, odd),
        ])
    };

    // 1. Strictly in-band and exact lower edge both yield 0.0
    let in_band = credible_band_kl_divergence(&make_shares(0.65, 0.28, 0.07), &bands);
    let at_lo = credible_band_kl_divergence(&make_shares(0.659, 0.300, 0.041), &bands);
    assert_eq!(in_band, 0.0);
    assert_eq!(at_lo, 0.0);

    // 2. Under-represented oddities: 1/120 card (0 < p < lo) must be strictly positive (no negative-term reward)
    let one_oddity = credible_band_kl_divergence(
        &make_shares(80.0 / 120.0, 39.0 / 120.0, 1.0 / 120.0),
        &bands,
    );
    assert!(one_oddity > 0.0);
    assert!(
        (one_oddity - 0.019_389_095_579_131_53).abs() < 1e-12,
        "one_oddity mismatch: {one_oddity}"
    );

    // 3. Zero oddities (p = 0) equals continuous limit D_I(0 || lo) = lo = 0.041
    let zero_oddity =
        credible_band_kl_divergence(&make_shares(81.0 / 120.0, 39.0 / 120.0, 0.0), &bands);
    assert!(
        (zero_oddity - 0.041).abs() < 1e-12,
        "zero_oddity mismatch: {zero_oddity}"
    );

    // Strict monotonicity as oddities drop: lo -> 1/120 -> 0
    assert!(at_lo < one_oddity && one_oddity < zero_oddity);

    // 4. Over-represented oddities (p > hi)
    let over_oddity = credible_band_kl_divergence(
        &make_shares(72.0 / 120.0, 28.0 / 120.0, 20.0 / 120.0),
        &bands,
    );
    assert!(over_oddity > 0.0);
    assert!(
        (over_oddity - 0.017_812_548_818_803_74).abs() < 1e-12,
        "over_oddity mismatch: {over_oddity}"
    );

    // 5. Simultaneous over-rep (voc > hi) and under-rep (odd < lo): strictly additive, zero negative cancellation
    let both_out = credible_band_kl_divergence(
        &make_shares(0.75, 1.0 - 0.75 - 1.0 / 120.0, 1.0 / 120.0),
        &bands,
    );
    assert!(both_out > one_oddity);
    assert!(
        (both_out - 0.020_732_572_356_967_06).abs() < 1e-12,
        "both_out mismatch: {both_out}"
    );

    // 6. Zero lower bound (lo = 0, hi = 0): p = 0 yields 0.0; p > 0 yields strictly positive penalty
    let zero_band: HashMap<&str, (f64, f64)> = HashMap::from([("forbidden", (0.0, 0.0))]);
    assert_eq!(
        credible_band_kl_divergence(&HashMap::new(), &zero_band),
        0.0
    );
    let forbidden_hit =
        credible_band_kl_divergence(&HashMap::from([("forbidden", 0.05)]), &zero_band);
    assert!(forbidden_hit > 0.0);
}
