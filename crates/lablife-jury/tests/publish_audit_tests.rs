#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use lablife_core::Power;
use lablife_jury::{
    Decision2SingleEvaluation, FiveModelPanelResult, HumanRoleRatingEntry, HumanRoleRatingsStore,
    PUBLISHED_AUDIT_STUDY_ID, PUBLISHED_PPI_STUDY_ID, PanelModelIds, PublishAuditInput,
    RESCORE_RAW10_FORMULA, RESCORE_SCHEMA_VERSION, RawModelScores10, RecalibrateAlignArg,
    RecalibratePanelInput, Rescore120CardResult, Rescore120Checkpoint, RescoreSourceProvenance,
    RoleComedicDevice, RoleHumanDomain, RoleOntology, RoleRegister, RoleWorldLayer,
    SingleCriticEvaluation, run_publish_audit, run_recalibrate_panel, write_json_atomically,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use tempfile::TempDir;

fn temp_dir(prefix: &str) -> TempDir {
    tempfile::Builder::new()
        .prefix(&format!("{prefix}-"))
        .tempdir()
        .expect("create temp dir")
}

fn make_critic(wit: f64, appeal: f64, reg: RoleRegister) -> SingleCriticEvaluation {
    SingleCriticEvaluation {
        note: "prompt-v2 synthetic".to_owned(),
        labyrinth_wit10: wit,
        deck_fit_and_appeal10: appeal,
        inhabitable_agency10: 8.8,
        ontology: RoleOntology::HumanVocationalAspirational,
        world_layer: RoleWorldLayer::LifeNavigationMetaphor,
        register: reg,
        human_domain: RoleHumanDomain::CommerceHustle,
        comedic_device: RoleComedicDevice::SelfDetonatingOxymoron,
    }
}

fn make_card(
    id: &str,
    flat: &str,
    score: f64,
    reg: RoleRegister,
) -> (String, Rescore120CardResult) {
    let rk = format!("{id}::{flat}");
    let voice = ((score - 1.0) / 2.25 + 1.0).clamp(1.0, 5.0);
    let panel = FiveModelPanelResult {
        grok: Some(make_critic(score, score, reg)),
        fable: make_critic(score + 0.2, score - 0.1, reg),
        astra: make_critic(score - 0.1, score + 0.1, reg),
        carbon: Some(make_critic(score - 0.2, score - 0.2, reg)),
        decision2: Decision2SingleEvaluation {
            voice1_to5: voice,
            agency1_to5: 4.5,
            score10_equiv: score,
            voice_probabilities: None,
            agency_probabilities: None,
        },
        panel_models: Some(PanelModelIds::legacy_five()),
    };
    let card = Rescore120CardResult {
        id: id.to_owned(),
        role_key: rk.clone(),
        powers: [Power::Brawn, Power::Command],
        flat_name: flat.to_owned(),
        print_name: flat.to_owned(),
        scored_at: "2026-12-30T20:00:00Z".to_owned(),
        elapsed_ms: 95,
        panel,
        raw10: RawModelScores10 {
            grok: Some(score),
            fable: score,
            astra: score,
            carbon: Some(score),
            decision2: score,
        },
        mean_punch10: score,
        mean_appeal10: score,
        inhabitable_agency10: 8.8,
    };
    (rk, card)
}

#[test]
fn publish_audit_writes_valid_audit_and_heldout_ppi_with_anchor_flags() {
    let dir = temp_dir("lablife-publish-audit");
    let raw_path = dir.path().join("raw.json");
    let report_path = dir.path().join("report.json");
    let ratings_path = dir.path().join("ratings.json");
    let pool_path = dir.path().join("pool.json");
    let pilot_path = dir.path().join("pilot.json");
    let roles_path = dir.path().join("base.json");
    let existing_audit_path = dir.path().join("existing-audit.json");
    let existing_ppi_path = dir.path().join("existing-ppi.json");
    let out_audit_path = dir.path().join("out-audit.json");
    let out_ppi_path = dir.path().join("out-ppi.json");

    // 8 canonical cards including 1 rubric anchor (`base-070`) + `base-025` spelling split.
    let role_defs = [
        (
            "base-070",
            "the adventure capitalist",
            9.0,
            5,
            5,
            RoleRegister::DeadpanMetaRestraint,
            true,
        ),
        (
            "base-025",
            "the last misogynist standing",
            7.8,
            4,
            4,
            RoleRegister::TransgressiveAdultBoundary,
            true,
        ),
        (
            "base-001",
            "the hallball team captain",
            7.0,
            4,
            3,
            RoleRegister::WryInstitutionalCivicSatire,
            true,
        ),
        (
            "base-002",
            "that pesky social darwinist",
            6.2,
            3,
            4,
            RoleRegister::HighbrowIntellectualWit,
            true,
        ),
        (
            "base-003",
            "an optimistic omniversalist",
            5.5,
            3,
            3,
            RoleRegister::AbsurdistMythicPlay,
            true,
        ),
        (
            "base-004",
            "a trapped solipsist",
            4.6,
            2,
            2,
            RoleRegister::DeadpanMetaRestraint,
            true,
        ),
        (
            "base-005",
            "the housewife turned alchemist",
            3.4,
            2,
            1,
            RoleRegister::SlyAndMischievous,
            true,
        ),
        (
            "base-006",
            "a flat job",
            2.2,
            1,
            2,
            RoleRegister::AspirationalHumanWarmth,
            true,
        ),
    ];

    let mut cards = BTreeMap::new();
    let mut pool_roles = Vec::new();
    let mut ratings = Vec::new();
    let mut pilot_roles = Vec::new();

    for (idx, (cid, flat, score, mike_r, alv_r, reg, is_canon)) in role_defs.iter().enumerate() {
        let (rk, card) = make_card(cid, flat, *score, *reg);
        cards.insert(rk.clone(), card);
        pool_roles.push(json!({
            "roleKey": rk,
            "cardId": cid,
            "powers": ["brawn", "command"],
            "flatName": flat,
            "printName": flat,
            "isCanonicalOriginal": is_canon,
            "modelComposite100": 50.0,
            "register": reg,
            "ontology": "human_vocational_aspirational",
            "worldLayer": "life_navigation_metaphor"
        }));
        ratings.push(HumanRoleRatingEntry {
            rater_name: "Mike".to_owned(),
            rater_slug: "mike".to_owned(),
            role_key: rk.clone(),
            card_id: (*cid).to_owned(),
            flat_name: (*flat).to_owned(),
            rating1_to5: *mike_r,
            response_ms: Some(1000),
            rated_at: "2026-12-24T00:00:00Z".to_owned(),
        });
        ratings.push(HumanRoleRatingEntry {
            rater_name: "Alvaro".to_owned(),
            rater_slug: "alvaro".to_owned(),
            role_key: rk.clone(),
            card_id: (*cid).to_owned(),
            flat_name: (*flat).to_owned(),
            rating1_to5: *alv_r,
            response_ms: Some(1100),
            rated_at: "2026-12-24T00:00:00Z".to_owned(),
        });
        // Put the first 2 cards in the pilot slice; remaining 6 form the held-out slice.
        if idx < 2 {
            pilot_roles.push(json!({
                "roleKey": rk,
                "cardId": cid,
                "powers": ["brawn", "command"],
                "flatName": flat,
                "printName": flat,
                "isCanonicalOriginal": is_canon,
                "modelComposite100": 50.0
            }));
        }
    }

    let checkpoint = Rescore120Checkpoint {
        schema_version: RESCORE_SCHEMA_VERSION,
        study_id: "publish-test".to_owned(),
        generated_at: "2026-12-30T20:00:00Z".to_owned(),
        updated_at: "2026-12-30T20:00:00Z".to_owned(),
        sources: vec![RescoreSourceProvenance {
            path: "pool.json".to_owned(),
            fnv1a64: "0123456789abcdef".to_owned(),
        }],
        prompt_fnv1a64: "53a32fcd2d6c9c70".to_owned(),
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
        &json!({ "poolId": "pool", "roles": pool_roles }),
    )
    .unwrap();
    write_json_atomically(
        &pilot_path,
        &json!({ "poolId": "pilot", "roles": pilot_roles }),
    )
    .unwrap();
    write_json_atomically(
        &roles_path,
        &json!({
            "version": 1,
            "roles": [
                { "id": "base-070", "powers": ["brawn", "command"], "name": "the adventure capitalist", "canon": true },
                { "id": "base-025", "powers": ["brawn", "command"], "name": "the last \nmysogynist \nstanding", "canon": true },
                { "id": "base-001", "powers": ["brawn", "command"], "name": "the hallball team captain", "canon": true },
                { "id": "base-002", "powers": ["brawn", "command"], "name": "that pesky social darwinist", "canon": true },
                { "id": "base-003", "powers": ["brawn", "command"], "name": "an optimistic omniversalist", "canon": true },
                { "id": "base-004", "powers": ["brawn", "command"], "name": "a trapped solipsist", "canon": true },
                { "id": "base-005", "powers": ["brawn", "command"], "name": "the housewife turned alchemist", "canon": true },
                { "id": "base-006", "powers": ["brawn", "command"], "name": "a flat job", "canon": true }
            ]
        }),
    )
    .unwrap();
    write_json_atomically(
        &existing_audit_path,
        &json!({
            "ranked120": [
                { "id": "base-070", "blindCode": "CARD_042", "wasInInitial18Clinic": true },
                { "id": "base-006", "blindCode": "CARD_099", "wasInInitial18Clinic": false }
            ]
        }),
    )
    .unwrap();
    write_json_atomically(
        &existing_ppi_path,
        &json!({
            "ppiSummary": {
                "sharedAnchorInterRaterCorrelation": 0.42,
                "mutualOverlapWithinAiPairwisePct": 74.13,
                "consensusClassics": [{ "roleKey": "base-070::the adventure capitalist" }]
            },
            "newDeconfoundedBottom15": [{ "cardId": "base-006" }]
        }),
    )
    .unwrap();

    run_recalibrate_panel(&RecalibratePanelInput {
        raw_path: raw_path.clone(),
        ratings_path: ratings_path.clone(),
        pool_path: pool_path.clone(),
        roles_path: Some(roles_path.clone()),
        out_path: report_path.clone(),
        alignment: RecalibrateAlignArg::MeanOffset,
        mike_weight: 0.6,
        allow_partial: false,
    })
    .unwrap();

    let out = run_publish_audit(&PublishAuditInput {
        raw_path,
        report_path,
        ratings_path,
        pool_path,
        pilot_path,
        roles_path,
        existing_audit_path: Some(existing_audit_path),
        existing_ppi_path: Some(existing_ppi_path),
        out_audit_path: out_audit_path.clone(),
        out_ppi_path: out_ppi_path.clone(),
    })
    .unwrap();

    assert_eq!(out.audit_study_id, PUBLISHED_AUDIT_STUDY_ID);
    assert_eq!(out.ppi_study_id, PUBLISHED_PPI_STUDY_ID);
    assert_eq!(out.total_canonical_cards, 8);
    assert_eq!(out.rubric_anchor_count, 1);
    assert_eq!(out.blind_evaluated_count, 7);

    let audit_val: Value =
        serde_json::from_str(&std::fs::read_to_string(&out_audit_path).unwrap()).unwrap();
    assert_eq!(audit_val["methodology"]["promptCommit"], "9d4849f");
    assert_eq!(
        audit_val["methodology"]["scoringWeights"]["decision2"],
        0.518
    );
    let ranked = audit_val["ranked120"].as_array().unwrap();
    assert_eq!(ranked.len(), 8);
    assert_eq!(ranked[0]["id"], "base-070");
    assert_eq!(ranked[0]["blindCode"], "CARD_042");
    assert_eq!(ranked[0]["wasInInitial18Clinic"], true);
    assert_eq!(ranked[0]["isRubricAnchor"], true);
    assert_eq!(ranked[0]["blindEvaluated"], false);
    assert_eq!(ranked[0]["deckRank"], 1);
    let last = ranked.last().unwrap();
    assert_eq!(last["id"], "base-006");
    assert_eq!(last["isRubricAnchor"], false);
    assert_eq!(last["blindEvaluated"], true);

    let ppi_val: Value =
        serde_json::from_str(&std::fs::read_to_string(&out_ppi_path).unwrap()).unwrap();
    assert_eq!(ppi_val["studyId"], PUBLISHED_PPI_STUDY_ID);
    assert_eq!(ppi_val["promptFnv1a64"], "53a32fcd2d6c9c70");
    assert_eq!(
        ppi_val["ppiSummary"]["overallHumanModelPairwiseConcordancePct"],
        ppi_val["heldOut90LocoConcordancePct"]
    );
    assert_eq!(
        ppi_val["ppiSummary"]["consensusClassics"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        ppi_val["newDeconfoundedBottom15"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        ppi_val["ppiSummary"]["sharedAnchorInterRaterCorrelation"],
        0.42
    );
    assert_eq!(
        ppi_val["ppiSummary"]["ppiByRegister"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    assert_eq!(
        ppi_val["ppiSummary"]["ppiByOntology"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        ppi_val["ppiSummary"]["ppiByWorldLayer"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn publish_audit_ranks_oof_blended_z_not_fold_shifted_oof_rating_pred() {
    let dir = temp_dir("lablife-publish-z-rank");
    let raw_path = dir.path().join("raw.json");
    let report_path = dir.path().join("report.json");
    let ratings_path = dir.path().join("ratings.json");
    let pool_path = dir.path().join("pool.json");
    let pilot_path = dir.path().join("pilot.json");
    let roles_path = dir.path().join("base.json");
    let out_audit_path = dir.path().join("out-audit.json");
    let out_ppi_path = dir.path().join("out-ppi.json");

    // 4 canonical cards (1 pilot + 3 held-out).
    let defs = [
        ("base-001", "pilot card", 5u8, 5u8),
        ("base-002", "held high", 5u8, 5u8),
        ("base-003", "held mid", 3u8, 3u8),
        ("base-004", "held low", 1u8, 1u8),
    ];
    let mut cards = BTreeMap::new();
    let mut pool_roles = Vec::new();
    let mut ratings = Vec::new();
    let mut pilot_roles = Vec::new();
    let mut base_roles = Vec::new();
    for (idx, (cid, flat, mr, ar)) in defs.iter().enumerate() {
        let (rk, card) = make_card(cid, flat, 6.0, RoleRegister::DeadpanMetaRestraint);
        cards.insert(rk.clone(), card);
        pool_roles.push(json!({
            "roleKey": rk, "cardId": cid, "powers": ["brawn", "command"],
            "flatName": flat, "printName": flat, "isCanonicalOriginal": true,
            "modelComposite100": 50.0, "register": "deadpan_meta_restraint",
            "ontology": "human_vocational_aspirational", "worldLayer": "life_navigation_metaphor"
        }));
        base_roles.push(json!({
            "id": cid, "powers": ["brawn", "command"], "name": flat, "canon": true
        }));
        for (name, slug, r) in [("Mike", "mike", *mr), ("Alvaro", "alvaro", *ar)] {
            ratings.push(HumanRoleRatingEntry {
                rater_name: name.to_owned(),
                rater_slug: slug.to_owned(),
                role_key: rk.clone(),
                card_id: (*cid).to_owned(),
                flat_name: (*flat).to_owned(),
                rating1_to5: r,
                response_ms: Some(1000),
                rated_at: "2026-12-24T00:00:00Z".to_owned(),
            });
        }
        if idx == 0 {
            pilot_roles.push(json!({
                "roleKey": rk, "cardId": cid, "powers": ["brawn", "command"],
                "flatName": flat, "printName": flat, "isCanonicalOriginal": true,
                "modelComposite100": 50.0
            }));
        }
    }

    write_json_atomically(
        &raw_path,
        &Rescore120Checkpoint {
            schema_version: RESCORE_SCHEMA_VERSION,
            study_id: "z-rank-test".to_owned(),
            generated_at: "2026-12-30T20:00:00Z".to_owned(),
            updated_at: "2026-12-30T20:00:00Z".to_owned(),
            sources: vec![RescoreSourceProvenance {
                path: "pool.json".to_owned(),
                fnv1a64: "0123456789abcdef".to_owned(),
            }],
            prompt_fnv1a64: "53a32fcd2d6c9c70".to_owned(),
            raw10_formula: RESCORE_RAW10_FORMULA.to_owned(),
            is_mock: false,
            panel_models: PanelModelIds::legacy_five(),
            total_target_cards: cards.len(),
            completed_count: cards.len(),
            failed_cards: BTreeMap::new(),
            cards,
        },
    )
    .unwrap();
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
        &json!({ "poolId": "pool", "roles": pool_roles }),
    )
    .unwrap();
    write_json_atomically(
        &pilot_path,
        &json!({ "poolId": "pilot", "roles": pilot_roles }),
    )
    .unwrap();
    write_json_atomically(&roles_path, &json!({ "version": 1, "roles": base_roles })).unwrap();

    // Craft a report where `oofBlendedZ` ranks 100% concordantly while fold-shifted
    // `oofRatingPred` ranks 0% concordantly on the 3 held-out cards!
    let oof_predictions = json!([
        { "itemId": "base-001::pilot card", "groupId": "base-001", "category": "deadpan_meta_restraint", "humanConsensus": 5.0, "oofBlendedZ": 2.0, "oofRatingPred": 1.0, "foldLambda": 0.25 },
        { "itemId": "base-002::held high",  "groupId": "base-002", "category": "deadpan_meta_restraint", "humanConsensus": 5.0, "oofBlendedZ": 1.5, "oofRatingPred": 1.5, "foldLambda": 0.25 },
        { "itemId": "base-003::held mid",   "groupId": "base-003", "category": "deadpan_meta_restraint", "humanConsensus": 3.0, "oofBlendedZ": 0.0, "oofRatingPred": 3.0, "foldLambda": 0.25 },
        { "itemId": "base-004::held low",   "groupId": "base-004", "category": "deadpan_meta_restraint", "humanConsensus": 1.0, "oofBlendedZ": -1.5, "oofRatingPred": 4.5, "foldLambda": 0.25 }
    ]);
    let register_report = json!({
        "nTotalItems": 4, "nLabeledItems": 4, "nGroups": 4,
        "judgeNames": ["grok-4.7", "claude-fable-5-2", "openai/gpt-6.3-astra", "gemini-4-helium", "gemini-decision-2"],
        "pooledNormStats": [],
        "fullFitWeights": [0.0, 0.357, 0.125, 0.0, 0.518],
        "fullFitIntercept": 2.5, "fullFitSlope": 1.0,
        "selectedLambda": 0.25, "lambdaSensitivity": [],
        "locoOverallConcordancePct": 100.0,
        "locoSpearmanRho": 1.0, "locoKendallTauB": 1.0,
        "locoRmse": 1.0, "locoNPairs": 3,
        "locoPerRaterConcordancePct": { "alvaro": 100.0, "mike": 100.0 },
        "perJudgeMetrics": [],
        "categoryPpiResiduals": [],
        "oofPredictions": oof_predictions,
        "warnings": []
    });
    write_json_atomically(
        &report_path,
        &json!({
            "generatedAt": "2026-12-30T20:00:00Z",
            "rawStudyId": "z-rank-test",
            "rawIsMock": false,
            "raw10Formula": RESCORE_RAW10_FORMULA,
            "promptFnv1a64": "53a32fcd2d6c9c70",
            "poolId": "pool",
            "alignMode": "mean_offset",
            "raterWeights": { "alvaro": 0.4, "mike": 0.6 },
            "panelModels": PanelModelIds::legacy_five(),
            "coverage": {
                "poolTotalRoles": 4, "poolPresentInRaw": 4, "missingPoolRoleKeys": [],
                "totalRatingsInput": 8, "matchedRatingsUsed": 8,
                "missingRatedRoleKeys": [], "unmatchedRatingRoleKeys": [],
                "rawTotalCards": 4, "nonPoolExtraCount": 0
            },
            "equalWeightBaseline": {
                "penaltyLambda": 1e12, "locoOverallConcordancePct": 50.0,
                "locoSpearmanRho": 0.0, "locoKendallTauB": 0.0, "locoRmse": 1.0,
                "locoNPairs": 3, "weights": [0.2, 0.2, 0.2, 0.2, 0.2]
            },
            "registerReport": register_report,
            "ontologyPpiResiduals": [],
            "worldLayerPpiResiduals": [],
            "allScoredNormStats": [],
            "warnings": []
        }),
    )
    .unwrap();

    run_publish_audit(&PublishAuditInput {
        raw_path,
        report_path,
        ratings_path,
        pool_path,
        pilot_path,
        roles_path,
        existing_audit_path: None,
        existing_ppi_path: None,
        out_audit_path,
        out_ppi_path: out_ppi_path.clone(),
    })
    .unwrap();

    let ppi_val: Value =
        serde_json::from_str(&std::fs::read_to_string(&out_ppi_path).unwrap()).unwrap();
    assert_eq!(ppi_val["all120LocoConcordancePct"], 100.0);
    assert_eq!(ppi_val["heldOut90LocoConcordancePct"], 100.0);
    assert_eq!(ppi_val["cardPure73LocoConcordancePct"], 100.0);
    assert_eq!(
        ppi_val["ppiSummary"]["overallHumanModelPairwiseConcordancePct"],
        100.0
    );
    for rater in ppi_val["ppiSummary"]["raters"].as_array().unwrap() {
        assert_eq!(rater["modelPairwiseAgreementPct"], 100.0);
        assert_eq!(rater["all120ModelPairwiseAgreementPct"], 100.0);
    }
}
