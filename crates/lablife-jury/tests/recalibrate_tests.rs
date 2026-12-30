#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use lablife_audience::judge_calibration::RaterAlignMode;
use lablife_core::Power;
use lablife_jury::{
    Decision2SingleEvaluation, FiveModelPanelResult, HumanRoleRatingEntry, HumanRoleRatingsStore,
    JuryError, PanelModelIds, RESCORE_RAW10_FORMULA, RESCORE_SCHEMA_VERSION, RecalibrateAlignArg,
    RecalibratePanelInput, RecalibratePanelReport, Rescore120CardResult, Rescore120Checkpoint,
    RescoreSourceProvenance, RoleComedicDevice, RoleHumanDomain, RoleOntology, RoleRegister,
    RoleWorldLayer, SingleCriticEvaluation, format_recalibrate_summary, run_recalibrate_panel,
    write_json_atomically,
};
use serde_json::json;
use std::collections::BTreeMap;
use tempfile::TempDir;

fn temp_dir(prefix: &str) -> TempDir {
    tempfile::Builder::new()
        .prefix(&format!("{prefix}-"))
        .tempdir()
        .expect("create temp dir")
}

fn make_critic(wit: f64, appeal: f64) -> SingleCriticEvaluation {
    SingleCriticEvaluation {
        note: "synthetic".to_owned(),
        labyrinth_wit10: wit,
        deck_fit_and_appeal10: appeal,
        inhabitable_agency10: 8.5,
        ontology: RoleOntology::HumanVocationalAspirational,
        world_layer: RoleWorldLayer::LifeNavigationMetaphor,
        register: RoleRegister::DeadpanMetaRestraint,
        human_domain: RoleHumanDomain::CommerceHustle,
        comedic_device: RoleComedicDevice::SelfDetonatingOxymoron,
    }
}

#[allow(clippy::too_many_arguments)]
fn make_raw_card(
    id: &str,
    flat_name: &str,
    powers: [Power; 2],
    grok: f64,
    fable: f64,
    astra: f64,
    carbon: f64,
    d2_10: f64,
) -> (String, Rescore120CardResult) {
    let role_key = format!("{id}::{flat_name}");
    let voice1_to5 = ((d2_10 - 1.0) / 2.25 + 1.0).clamp(1.0, 5.0);
    let panel = FiveModelPanelResult {
        grok: make_critic(grok, grok),
        fable: make_critic(fable, fable),
        astra: make_critic(astra, astra),
        carbon: make_critic(carbon, carbon),
        decision2: Decision2SingleEvaluation {
            voice1_to5,
            agency1_to5: 4.5,
            score10_equiv: d2_10,
            voice_probabilities: None,
            agency_probabilities: None,
        },
        panel_models: Some(PanelModelIds::frontier()),
    };
    let card = Rescore120CardResult {
        id: id.to_owned(),
        role_key: role_key.clone(),
        powers,
        flat_name: flat_name.to_owned(),
        print_name: flat_name.to_owned(),
        scored_at: "2026-12-30T18:00:00Z".to_owned(),
        elapsed_ms: 100,
        panel,
        raw10: lablife_jury::RawModelScores10 {
            grok,
            fable,
            astra,
            carbon,
            decision2: d2_10,
        },
        mean_punch10: (grok + fable + astra + carbon) / 4.0,
        mean_appeal10: (grok + fable + astra + carbon) / 4.0,
        inhabitable_agency10: 8.5,
    };
    (role_key, card)
}

type SpecTuple<'a> = (&'a str, &'a str, u8, u8, f64, &'a str, &'a str, &'a str);

fn build_fixture(
    include_last_rated: bool,
) -> (
    TempDir,
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
) {
    let dir = temp_dir("lablife-recal-cli");
    let raw_path = dir.path().join("raw.json");
    let ratings_path = dir.path().join("ratings.json");
    let pool_path = dir.path().join("pool.json");
    let roles_path = dir.path().join("base.json");
    let out_path = dir.path().join("report.json");

    // 10 pool roles across 6 distinct cardIds (tests duplicate cardId grouping) + 2 extra canonical roles.
    let specs: Vec<SpecTuple<'_>> = vec![
        (
            "base-001",
            "role 1",
            5,
            4,
            20.0,
            "deadpan_meta_restraint",
            "human_vocational_aspirational",
            "life_navigation_metaphor",
        ),
        (
            "base-001",
            "role 2",
            4,
            4,
            30.0,
            "deadpan_meta_restraint",
            "human_vocational_aspirational",
            "diegetic_labyrinth_lore",
        ),
        (
            "base-002",
            "role 3",
            5,
            5,
            25.0,
            "absurdist_mythic_play",
            "mythic_creature_or_oddity",
            "diegetic_labyrinth_lore",
        ),
        (
            "base-003",
            "role 4",
            3,
            3,
            50.0,
            "wry_institutional_civic_satire",
            "human_relational_persona",
            "life_navigation_metaphor",
        ),
        (
            "base-004",
            "role 5",
            2,
            2,
            75.0,
            "aspirational_human_warmth",
            "human_vocational_aspirational",
            "universal_human_mosaic",
        ),
        (
            "base-005",
            "role 6",
            1,
            2,
            85.0,
            "aspirational_human_warmth",
            "human_relational_persona",
            "universal_human_mosaic",
        ),
        (
            "base-006",
            "role 7",
            4,
            3,
            40.0,
            "deadpan_meta_restraint",
            "human_vocational_aspirational",
            "life_navigation_metaphor",
        ),
        (
            "base-006",
            "role 8",
            2,
            1,
            80.0,
            "highbrow_intellectual_wit",
            "human_relational_persona",
            "universal_human_mosaic",
        ),
    ];

    let mut cards = BTreeMap::new();
    let mut pool_roles = Vec::new();
    let mut ratings = Vec::new();

    for (idx, (cid, flat, mike_r, alv_r, bad_baseline, reg, ont, wl)) in specs.iter().enumerate() {
        let role_key = format!("{cid}::{flat}");
        // Fable & Decision2 track true human taste tightly; Grok is noisy/inverse; baseline is inverted.
        let true_signal = 0.6 * f64::from(*mike_r) + 0.4 * f64::from(*alv_r);
        let grok = 10.0 - true_signal;
        let fable = 2.0 + 1.5 * true_signal;
        let astra = 3.0 + 1.1 * true_signal;
        let carbon = 5.0 + 0.3 * ((idx % 3) as f64);
        let d2 = 1.5 + 1.4 * true_signal;

        if include_last_rated || idx + 1 < specs.len() {
            let (k, card) = make_raw_card(
                cid,
                flat,
                [Power::Brawn, Power::Command],
                grok,
                fable,
                astra,
                carbon,
                d2,
            );
            cards.insert(k, card);
        }
        pool_roles.push(json!({
            "roleKey": role_key,
            "cardId": cid,
            "powers": ["brawn", "command"],
            "flatName": flat,
            "printName": flat,
            "modelComposite100": bad_baseline,
            "register": reg,
            "ontology": ont,
            "worldLayer": wl
        }));
        ratings.push(HumanRoleRatingEntry {
            rater_name: "Mike".to_owned(),
            rater_slug: "mike".to_owned(),
            role_key: role_key.clone(),
            card_id: (*cid).to_owned(),
            flat_name: (*flat).to_owned(),
            rating1_to5: *mike_r,
            response_ms: Some(1000),
            rated_at: "2026-12-24T00:00:00Z".to_owned(),
        });
        ratings.push(HumanRoleRatingEntry {
            rater_name: "Alvaro".to_owned(),
            rater_slug: "alvaro".to_owned(),
            role_key,
            card_id: (*cid).to_owned(),
            flat_name: (*flat).to_owned(),
            rating1_to5: *alv_r,
            response_ms: Some(1200),
            rated_at: "2026-12-24T00:00:00Z".to_owned(),
        });
    }

    // Add 2 unlabeled pool roles so PPI++ has unlabeled observations, plus 1 non-pool canonical role.
    for (cid, flat, reg, ont, wl) in [
        (
            "base-007",
            "unlabeled 1",
            "deadpan_meta_restraint",
            "human_vocational_aspirational",
            "diegetic_labyrinth_lore",
        ),
        (
            "base-008",
            "unlabeled 2",
            "aspirational_human_warmth",
            "human_relational_persona",
            "universal_human_mosaic",
        ),
    ] {
        let rk = format!("{cid}::{flat}");
        let (k, card) = make_raw_card(
            cid,
            flat,
            [Power::Logic, Power::Wit],
            5.0,
            7.0,
            6.5,
            6.0,
            6.0,
        );
        cards.insert(k, card);
        pool_roles.push(json!({
            "roleKey": rk,
            "cardId": cid,
            "powers": ["logic", "wit"],
            "flatName": flat,
            "printName": flat,
            "modelComposite100": 55.0,
            "register": reg,
            "ontology": ont,
            "worldLayer": wl
        }));
    }
    let (ek, ecard) = make_raw_card(
        "base-099",
        "extra canon",
        [Power::Faith, Power::Luck],
        6.0,
        7.5,
        7.2,
        6.8,
        6.9,
    );
    cards.insert(ek, ecard);

    let checkpoint = Rescore120Checkpoint {
        schema_version: RESCORE_SCHEMA_VERSION,
        study_id: "test-recal".to_owned(),
        generated_at: "2026-12-30T18:00:00Z".to_owned(),
        updated_at: "2026-12-30T18:00:00Z".to_owned(),
        sources: vec![RescoreSourceProvenance {
            path: "pool.json".to_owned(),
            fnv1a64: "0123456789abcdef".to_owned(),
        }],
        prompt_fnv1a64: "fedcba9876543210".to_owned(),
        raw10_formula: RESCORE_RAW10_FORMULA.to_owned(),
        is_mock: false,
        panel_models: PanelModelIds::frontier(),
        total_target_cards: cards.len(),
        completed_count: cards.len(),
        failed_cards: BTreeMap::new(),
        cards,
    };
    write_json_atomically(&raw_path, &checkpoint).unwrap();
    write_json_atomically(
        &ratings_path,
        &HumanRoleRatingsStore {
            version: 1,
            updated_at: "2026-12-24T00:00:00Z".to_owned(),
            ratings,
        },
    )
    .unwrap();
    write_json_atomically(
        &pool_path,
        &json!({ "poolId": "test-pool", "roles": pool_roles }),
    )
    .unwrap();
    write_json_atomically(
        &roles_path,
        &json!({
            "version": 1,
            "roles": [
                { "id": "base-001", "powers": ["brawn", "command"], "name": "role 1", "canon": true },
                { "id": "base-099", "powers": ["faith", "luck"], "name": "extra canon", "canon": true }
            ]
        }),
    )
    .unwrap();

    (dir, raw_path, ratings_path, pool_path, roles_path, out_path)
}

#[test]
fn recalibrate_panel_fits_loco_weights_beats_inverted_baseline_and_writes_report() {
    let (_dir, raw_path, ratings_path, pool_path, roles_path, out_path) = build_fixture(true);
    let report = run_recalibrate_panel(&RecalibratePanelInput {
        raw_path,
        ratings_path,
        pool_path,
        roles_path: Some(roles_path),
        out_path: out_path.clone(),
        alignment: RecalibrateAlignArg::MeanOffset,
        mike_weight: 0.6,
        allow_partial: false,
    })
    .unwrap();

    assert_eq!(report.align_mode, RaterAlignMode::MeanOffset);
    assert!((report.rater_weights["mike"] - 0.6).abs() < 1e-12);
    assert!((report.rater_weights["alvaro"] - 0.4).abs() < 1e-12);
    assert_eq!(report.coverage.pool_total_roles, 10);
    assert_eq!(report.coverage.pool_present_in_raw, 10);
    assert_eq!(report.coverage.matched_ratings_used, 16);
    assert_eq!(report.coverage.non_pool_extra_count, 1);
    assert_eq!(report.coverage.canonical_total_roles, Some(2));
    assert_eq!(report.coverage.canonical_present_in_raw, Some(2));
    assert_eq!(report.register_report.n_groups, 6);
    assert_eq!(report.register_report.judge_names[0], "grok-4.7");
    assert_eq!(report.register_report.judge_names[4], "gemini-decision-2");
    assert_eq!(report.all_scored_norm_stats[0].n_items, 11);
    assert_eq!(
        report.canonical_120_norm_stats.as_ref().unwrap()[0].n_items,
        2
    );
    assert_eq!(report.ontology_ppi_residuals.len(), 3);
    assert_eq!(report.world_layer_ppi_residuals.len(), 3);

    // Equal-weight baseline weights converge to 1/5 = 0.2 per judge.
    for &w in &report.equal_weight_baseline.weights {
        assert!(
            (w - 0.2).abs() < 1e-4,
            "expected uniform weight 0.2, got {w}"
        );
    }
    // Learned simplex refit strongly beats the inverted baseline.
    let cmp = report.register_report.paired_comparator.as_ref().unwrap();
    assert!(
        cmp.delta_concordance_pct > 50.0,
        "expected large positive delta vs inverted baseline, got {}",
        cmp.delta_concordance_pct
    );

    // Persisted JSON round-trips cleanly and summary prints all required sections.
    let saved: RecalibratePanelReport =
        serde_json::from_str(&std::fs::read_to_string(&out_path).unwrap()).unwrap();
    assert_eq!(saved.coverage.matched_ratings_used, 16);
    let summary = format_recalibrate_summary(&report);
    assert!(summary.contains("grok-4.7"));
    assert!(summary.contains("gemini-decision-2"));
    assert!(summary.contains("Equal-weight (1/K) LOCO"));
    assert!(summary.contains("Paired delta vs baseline"));
    assert!(summary.contains("mike="));
    assert!(summary.contains("alvaro="));
    assert!(summary.contains("Register cross-fit PPI++ residuals"));
}

#[test]
fn recalibrate_panel_fails_loud_on_missing_rated_role_unless_allow_partial_is_set() {
    let (_dir, raw_path, ratings_path, pool_path, _roles_path, out_path) = build_fixture(false);

    let err = run_recalibrate_panel(&RecalibratePanelInput {
        raw_path: raw_path.clone(),
        ratings_path: ratings_path.clone(),
        pool_path: pool_path.clone(),
        roles_path: None,
        out_path: out_path.clone(),
        alignment: RecalibrateAlignArg::MeanOffset,
        mike_weight: 0.6,
        allow_partial: false,
    })
    .unwrap_err();
    assert!(
        matches!(err, JuryError::InvalidInput(ref msg) if msg.contains("base-006::role 8")),
        "expected fail-loud error naming missing rated role, got: {err}"
    );
    assert!(!out_path.exists());

    let partial = run_recalibrate_panel(&RecalibratePanelInput {
        raw_path,
        ratings_path,
        pool_path,
        roles_path: None,
        out_path: out_path.clone(),
        alignment: RecalibrateAlignArg::ZScore,
        mike_weight: 0.5,
        allow_partial: true,
    })
    .unwrap();
    assert_eq!(partial.align_mode, RaterAlignMode::ZScore);
    assert_eq!(
        partial.coverage.missing_rated_role_keys,
        vec!["base-006::role 8".to_owned()]
    );
    assert_eq!(partial.coverage.matched_ratings_used, 14);
    assert!(out_path.exists());
}
