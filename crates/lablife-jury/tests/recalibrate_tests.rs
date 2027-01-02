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

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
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

/// Constructs a card where `wit != appeal` on every judge so swapping `0.55`/`0.45` or
/// swapping any two judge slots alters the computed `pooled_norm_stats` means measurably.
#[allow(clippy::too_many_arguments)]
fn make_raw_card(
    id: &str,
    flat_name: &str,
    powers: [Power; 2],
    grok_pair: (f64, f64),
    fable_pair: (f64, f64),
    astra_pair: (f64, f64),
    carbon_pair: (f64, f64),
    d2_10: f64,
) -> (String, Rescore120CardResult) {
    let role_key = format!("{id}::{flat_name}");
    let blend = |(w, a): (f64, f64)| round2(0.55 * w + 0.45 * a);
    let voice1_to5 = ((d2_10 - 1.0) / 2.25 + 1.0).clamp(1.0, 5.0);
    let panel = FiveModelPanelResult {
        grok: Some(make_critic(grok_pair.0, grok_pair.1)),
        fable: make_critic(fable_pair.0, fable_pair.1),
        astra: make_critic(astra_pair.0, astra_pair.1),
        carbon: Some(make_critic(carbon_pair.0, carbon_pair.1)),
        decision2: Decision2SingleEvaluation {
            voice1_to5,
            agency1_to5: 4.5,
            score10_equiv: d2_10,
            voice_probabilities: None,
            agency_probabilities: None,
        },
        panel_models: Some(PanelModelIds::legacy_five()),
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
        // Intentionally store distinct rounded raw10 values matching the blend helper.
        raw10: lablife_jury::RawModelScores10 {
            grok: Some(blend(grok_pair)),
            fable: blend(fable_pair),
            astra: blend(astra_pair),
            carbon: Some(blend(carbon_pair)),
            decision2: round2(d2_10),
        },
        mean_punch10: (grok_pair.0 + fable_pair.0 + astra_pair.0 + carbon_pair.0) / 4.0,
        mean_appeal10: (grok_pair.1 + fable_pair.1 + astra_pair.1 + carbon_pair.1) / 4.0,
        inhabitable_agency10: 8.5,
    };
    (role_key, card)
}

type SpecTuple<'a> = (
    &'a str,
    &'a str,
    u8,
    u8,
    f64,
    &'a str,
    &'a str,
    &'a str,
    bool,
);

struct FixturePaths {
    dir: TempDir,
    raw_path: std::path::PathBuf,
    ratings_path: std::path::PathBuf,
    pool_path: std::path::PathBuf,
    roles_path: std::path::PathBuf,
    out_path: std::path::PathBuf,
}

fn build_fixture(include_last_rated: bool) -> FixturePaths {
    let dir = temp_dir("lablife-recal-cli");
    let raw_path = dir.path().join("raw.json");
    let ratings_path = dir.path().join("ratings.json");
    let pool_path = dir.path().join("pool.json");
    let roles_path = dir.path().join("base.json");
    let out_path = dir.path().join("report.json");

    // 8 rated pool roles across 6 distinct cardIds (tests duplicate cardId grouping + base-025 alias)
    // + 2 unlabeled pool roles + 1 extra non-pool canonical role.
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
            true,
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
            false,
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
            false,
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
            false,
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
            false,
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
            false,
        ),
        (
            "base-025",
            "the last misogynist standing",
            4,
            3,
            40.0,
            "deadpan_meta_restraint",
            "human_vocational_aspirational",
            "life_navigation_metaphor",
            true,
        ),
        (
            "base-025",
            "alternate non-canon",
            2,
            1,
            80.0,
            "highbrow_intellectual_wit",
            "human_relational_persona",
            "universal_human_mosaic",
            false,
        ),
    ];

    let mut cards = BTreeMap::new();
    let mut pool_roles = Vec::new();
    let mut ratings = Vec::new();

    for (idx, (cid, flat, mike_r, alv_r, bad_baseline, reg, ont, wl, is_canon)) in
        specs.iter().enumerate()
    {
        let role_key = format!("{cid}::{flat}");
        // Asymmetric `wit != appeal` on every critic so 0.55/0.45 and slot order are pinned!
        let true_signal = 0.6 * f64::from(*mike_r) + 0.4 * f64::from(*alv_r);
        let grok = (9.5 - true_signal, 5.5 - true_signal);
        let fable = (3.5 + 1.5 * true_signal, 0.5 + 1.5 * true_signal);
        let astra = (4.8 + 1.1 * true_signal, 1.2 + 1.1 * true_signal);
        let carbon = (
            7.2 + 0.3 * ((idx % 3) as f64),
            3.0 + 0.3 * ((idx % 3) as f64),
        );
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
            "isCanonicalOriginal": is_canon,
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
            (7.0, 3.0),
            (9.0, 5.0),
            (8.5, 4.5),
            (8.0, 4.0),
            6.0,
        );
        cards.insert(k, card);
        pool_roles.push(json!({
            "roleKey": rk,
            "cardId": cid,
            "powers": ["logic", "wit"],
            "flatName": flat,
            "printName": flat,
            "isCanonicalOriginal": false,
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
        (8.0, 4.0),
        (9.5, 5.5),
        (9.2, 5.2),
        (8.8, 4.8),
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
        panel_models: PanelModelIds::legacy_five(),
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
    // Includes `base-025` with the `base.json` `mysogynist` spelling to prove alias resolution!
    write_json_atomically(
        &roles_path,
        &json!({
            "version": 1,
            "roles": [
                { "id": "base-001", "powers": ["brawn", "command"], "name": "role 1", "canon": true },
                { "id": "base-025", "powers": ["brawn", "command"], "name": "the last \nmysogynist \nstanding", "canon": true },
                { "id": "base-099", "powers": ["faith", "luck"], "name": "extra canon", "canon": true }
            ]
        }),
    )
    .unwrap();

    FixturePaths {
        dir,
        raw_path,
        ratings_path,
        pool_path,
        roles_path,
        out_path,
    }
}

#[test]
fn recalibrate_panel_pins_blend_slot_order_alias_and_beats_inverted_baseline() {
    let f = build_fixture(true);
    let report = run_recalibrate_panel(&RecalibratePanelInput {
        raw_path: f.raw_path.clone(),
        ratings_path: f.ratings_path,
        pool_path: f.pool_path,
        roles_path: Some(f.roles_path),
        out_path: f.out_path.clone(),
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
    assert_eq!(report.coverage.canonical_total_roles, Some(3));
    assert_eq!(report.coverage.canonical_present_in_raw, Some(3));
    assert_eq!(
        report.coverage.canonical_aliases_used,
        vec![
            "base-025::the last mysogynist standing -> base-025::the last misogynist standing"
                .to_owned()
        ]
    );
    assert_eq!(report.register_report.n_groups, 6);
    assert_eq!(report.ontology_ppi_residuals.len(), 3);
    assert_eq!(report.world_layer_ppi_residuals.len(), 3);

    // Pin exact judge slot order and exact 0.55*wit + 0.45*appeal blend against raw checkpoint!
    let raw_ckpt: Rescore120Checkpoint =
        serde_json::from_str(&std::fs::read_to_string(&f.raw_path).unwrap()).unwrap();
    let expected_names = [
        "grok-4.7",
        "claude-fable-5-2",
        "openai/gpt-6.3-astra",
        "gemini-4-helium",
        "gemini-decision-2",
    ];
    let n = raw_ckpt.cards.len() as f64;
    let expected_means = [
        raw_ckpt
            .cards
            .values()
            .map(|c| {
                let g = c.panel.grok.as_ref().unwrap();
                round2(0.55 * g.labyrinth_wit10 + 0.45 * g.deck_fit_and_appeal10)
            })
            .sum::<f64>()
            / n,
        raw_ckpt
            .cards
            .values()
            .map(|c| {
                round2(
                    0.55 * c.panel.fable.labyrinth_wit10
                        + 0.45 * c.panel.fable.deck_fit_and_appeal10,
                )
            })
            .sum::<f64>()
            / n,
        raw_ckpt
            .cards
            .values()
            .map(|c| {
                round2(
                    0.55 * c.panel.astra.labyrinth_wit10
                        + 0.45 * c.panel.astra.deck_fit_and_appeal10,
                )
            })
            .sum::<f64>()
            / n,
        raw_ckpt
            .cards
            .values()
            .map(|c| {
                let cb = c.panel.carbon.as_ref().unwrap();
                round2(0.55 * cb.labyrinth_wit10 + 0.45 * cb.deck_fit_and_appeal10)
            })
            .sum::<f64>()
            / n,
        raw_ckpt
            .cards
            .values()
            .map(|c| round2(c.panel.decision2.score10_equiv))
            .sum::<f64>()
            / n,
    ];
    for (idx, (&name, &exp_mean)) in expected_names.iter().zip(&expected_means).enumerate() {
        let st = &report.all_scored_norm_stats[idx];
        assert_eq!(st.judge_name, name);
        assert_eq!(st.n_items, 11);
        assert!(
            (st.mean - exp_mean).abs() < 1e-3,
            "slot {idx} ({name}) mean mismatch: got {}, expected {exp_mean}",
            st.mean
        );
    }
    // Verify 0.45/0.55 swap on grok differs by ~0.40 pts (so a blend swap cannot pass!).
    let swapped_grok_mean = raw_ckpt
        .cards
        .values()
        .map(|c| {
            let g = c.panel.grok.as_ref().unwrap();
            round2(0.45 * g.labyrinth_wit10 + 0.55 * g.deck_fit_and_appeal10)
        })
        .sum::<f64>()
        / n;
    assert!((report.all_scored_norm_stats[0].mean - swapped_grok_mean).abs() > 0.3);

    // Equal-weight baseline weights converge to 1/5 = 0.2 per judge.
    for &w in &report.equal_weight_baseline.weights {
        assert!(
            (w - 0.2).abs() < 1e-4,
            "expected uniform weight 0.2, got {w}"
        );
    }
    let cmp = report.register_report.paired_comparator.as_ref().unwrap();
    assert!(
        cmp.delta_concordance_pct > 50.0,
        "expected large positive delta vs inverted baseline, got {}",
        cmp.delta_concordance_pct
    );

    let saved: RecalibratePanelReport =
        serde_json::from_str(&std::fs::read_to_string(&f.out_path).unwrap()).unwrap();
    assert_eq!(saved.coverage.canonical_aliases_used.len(), 1);
    let summary = format_recalibrate_summary(&report);
    assert!(summary.contains("Canonical spelling aliases resolved:"));
    assert!(summary.contains("Equal-weight (1/K) LOCO"));
    assert!(summary.contains("Paired delta vs baseline"));
}

#[test]
fn recalibrate_panel_fails_closed_on_missing_rated_canonical_or_unknown_rater() {
    // 1. Missing rated pool role fails closed unless `--allow-partial` is set.
    let f = build_fixture(false);
    let err = run_recalibrate_panel(&RecalibratePanelInput {
        raw_path: f.raw_path.clone(),
        ratings_path: f.ratings_path.clone(),
        pool_path: f.pool_path.clone(),
        roles_path: None,
        out_path: f.out_path.clone(),
        alignment: RecalibrateAlignArg::MeanOffset,
        mike_weight: 0.6,
        allow_partial: false,
    })
    .unwrap_err();
    assert!(
        matches!(err, JuryError::InvalidInput(ref msg) if msg.contains("base-025::alternate non-canon")),
        "expected fail-loud error naming missing rated role, got: {err}"
    );
    assert!(!f.out_path.exists());

    let partial = run_recalibrate_panel(&RecalibratePanelInput {
        raw_path: f.raw_path.clone(),
        ratings_path: f.ratings_path.clone(),
        pool_path: f.pool_path.clone(),
        roles_path: None,
        out_path: f.out_path.clone(),
        alignment: RecalibrateAlignArg::ZScore,
        mike_weight: 0.5,
        allow_partial: true,
    })
    .unwrap();
    assert_eq!(partial.align_mode, RaterAlignMode::ZScore);
    assert_eq!(
        partial.coverage.missing_rated_role_keys,
        vec!["base-025::alternate non-canon".to_owned()]
    );
    assert_eq!(partial.coverage.matched_ratings_used, 14);
    assert!(f.out_path.exists());

    // 2. Missing canonical role in `--roles` fails closed when `--allow-partial` is false!
    let f_canon = build_fixture(true);
    let missing_canon_roles = f_canon.dir.path().join("roles-with-missing.json");
    write_json_atomically(
        &missing_canon_roles,
        &json!({
            "version": 1,
            "roles": [
                { "id": "base-001", "powers": ["brawn", "command"], "name": "role 1", "canon": true },
                { "id": "base-120", "powers": ["deviance", "logic"], "name": "missing robot", "canon": true }
            ]
        }),
    )
    .unwrap();
    let canon_err = run_recalibrate_panel(&RecalibratePanelInput {
        raw_path: f_canon.raw_path.clone(),
        ratings_path: f_canon.ratings_path.clone(),
        pool_path: f_canon.pool_path.clone(),
        roles_path: Some(missing_canon_roles),
        out_path: f_canon.out_path.clone(),
        alignment: RecalibrateAlignArg::MeanOffset,
        mike_weight: 0.6,
        allow_partial: false,
    })
    .unwrap_err();
    assert!(
        matches!(canon_err, JuryError::InvalidInput(ref msg) if msg.contains("base-120::missing robot")),
        "expected fail-closed error for missing canonical role, got: {canon_err}"
    );

    // 3. Unexpected/typo `raterSlug` fails loudly instead of silently sharing `(1 - mike_weight)`.
    let mut bad_ratings: HumanRoleRatingsStore =
        serde_json::from_str(&std::fs::read_to_string(&f_canon.ratings_path).unwrap()).unwrap();
    bad_ratings.ratings.push(HumanRoleRatingEntry {
        rater_name: "Typo".to_owned(),
        rater_slug: "alvro".to_owned(),
        role_key: "base-001::role 1".to_owned(),
        card_id: "base-001".to_owned(),
        flat_name: "role 1".to_owned(),
        rating1_to5: 3,
        response_ms: Some(900),
        rated_at: "2026-12-24T00:00:00Z".to_owned(),
    });
    let bad_ratings_path = f_canon.dir.path().join("bad-ratings.json");
    write_json_atomically(&bad_ratings_path, &bad_ratings).unwrap();
    let rater_err = run_recalibrate_panel(&RecalibratePanelInput {
        raw_path: f_canon.raw_path,
        ratings_path: bad_ratings_path,
        pool_path: f_canon.pool_path,
        roles_path: None,
        out_path: f_canon.out_path,
        alignment: RecalibrateAlignArg::MeanOffset,
        mike_weight: 0.6,
        allow_partial: false,
    })
    .unwrap_err();
    assert!(
        matches!(rater_err, JuryError::InvalidInput(ref msg) if msg.contains("alvro")),
        "expected unexpected raterSlug error naming `alvro`, got: {rater_err}"
    );
}
