#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use lablife_core::Power;
use lablife_jury::provider::BoxFuture;
use lablife_jury::{
    BENCHMARK_SCHEMA_VERSION, BenchmarkCheckpoint, BenchmarkPanelInput, BenchmarkProviders,
    BenchmarkReportInput, CriticVendor, CriticWithUsageFn, Decision2ExpandedEvaluation,
    Decision2ScoreAnswer, Decision2SingleEvaluation, DecisionRequest,
    ExpandedDecisionJudgeProvider, FiveModelPanelResult, JuryError, JuryResult, PanelModelIds,
    RoleComedicDevice, RoleHumanDomain, RoleOntology, RoleRegister, RoleWorldLayer,
    SingleCriticEvaluation, aggregate_panel, extract_decision2_expected_score_1_to_5,
    run_benchmark_panel_with_providers, run_benchmark_report, wrap_critic_no_usage,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tempfile::TempDir;

fn temp_dir(prefix: &str) -> TempDir {
    tempfile::Builder::new()
        .prefix(&format!("{prefix}-"))
        .tempdir()
        .expect("create temp dir")
}

fn sample_pool_json(n: usize) -> Value {
    let roles: Vec<Value> = (0..n)
        .map(|i| {
            let cid = format!("base-{:03}", (i / 2) + 1);
            let name = format!("role option {i}");
            json!({
                "roleKey": format!("{cid}::{name}"),
                "cardId": cid,
                "powers": ["logic", "wit"],
                "flatName": name,
                "printName": name,
                "modelComposite100": 60.0 + (i as f64),
                "isCanonicalOriginal": i % 2 == 0,
                "ontology": "human_vocational_aspirational",
                "worldLayer": "universal_human_mosaic",
                "register": "deadpan_meta_restraint"
            })
        })
        .collect();
    json!({
        "poolId": "mock-pool",
        "roles": roles
    })
}

fn mock_critic_value(wit: f64, appeal: f64, agency: f64, reg: &str) -> Value {
    json!({
        "note": "Solid line.",
        "labyrinthWit10": wit,
        "deckFitAndAppeal10": appeal,
        "inhabitableAgency10": agency,
        "ontology": "human_vocational_aspirational",
        "worldLayer": "universal_human_mosaic",
        "register": reg,
        "humanDomain": "commerce_hustle",
        "comedicDevice": "deflating_qualifier"
    })
}

fn mock_d2_expanded_eval(base: f64) -> Decision2ExpandedEvaluation {
    let mut scores = BTreeMap::new();
    for (idx, k) in lablife_jury::EXPANDED_SCORE_KEYS.iter().enumerate() {
        let v = (base + (idx as f64) * 0.05).clamp(1.0, 5.0);
        scores.insert(
            (*k).to_owned(),
            Decision2ScoreAnswer {
                expected1_to5: v,
                probabilities: None,
            },
        );
    }
    Decision2ExpandedEvaluation {
        scores,
        agency: Decision2ScoreAnswer {
            expected1_to5: 4.5,
            probabilities: None,
        },
        equal_mean_1_to5: base,
        equal_mean_10_equiv: 1.0 + 2.25 * (base - 1.0),
        choices: BTreeMap::new(),
        usage: Some(json!({ "total_input_tokens": 1200, "total_output_tokens": 0 })),
    }
}

struct MockExpandedD2 {
    calls: Arc<AtomicUsize>,
}

impl ExpandedDecisionJudgeProvider for MockExpandedD2 {
    fn provider_name(&self) -> &'static str {
        "mock-d2-exp"
    }

    fn evaluate_decision_expanded<'a>(
        &'a self,
        _req: &'a DecisionRequest,
        _include_choices: bool,
    ) -> BoxFuture<'a, JuryResult<Decision2ExpandedEvaluation>> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Ok(mock_d2_expanded_eval(3.0 + (n as f64) * 0.1)) })
    }
}

#[tokio::test]
async fn benchmark_resumes_flushes_partial_captures_usage_and_fails_closed_on_mismatch() {
    let dir = temp_dir("jury-bench-resume");
    let pool_path = dir.path().join("pool.json");
    let out_path = dir.path().join("out.json");
    std::fs::write(
        &pool_path,
        serde_json::to_string_pretty(&sample_pool_json(2)).unwrap(),
    )
    .unwrap();

    let d2_calls = Arc::new(AtomicUsize::new(0));
    let fail_second = Arc::new(AtomicBool::new(true));
    let critic_calls = Arc::new(AtomicUsize::new(0));
    let critic_fn: CriticWithUsageFn = {
        let fail_second = Arc::clone(&fail_second);
        let critic_calls = Arc::clone(&critic_calls);
        Arc::new(move |req| {
            let idx = critic_calls.fetch_add(1, Ordering::SeqCst);
            let fail = fail_second.load(Ordering::SeqCst);
            Box::pin(async move {
                if fail && idx == 1 {
                    return Err(JuryError::ProviderFailed {
                        provider: "xai".to_owned(),
                        detail: format!("transient failure on {}", req.model),
                    });
                }
                Ok((
                    mock_critic_value(7.5, 7.0, 8.8, "deadpan_meta_restraint"),
                    Some(json!({
                        "prompt_tokens": 900,
                        "completion_tokens": 110,
                        "completion_tokens_details": { "reasoning_tokens": 250 }
                    })),
                ))
            })
        })
    };

    let mut providers = BenchmarkProviders {
        decision2_exp: Some(Arc::new(MockExpandedD2 {
            calls: Arc::clone(&d2_calls),
        })),
        critics: BTreeMap::new(),
    };
    providers.critics.insert(
        ("xai".to_owned(), "grok-5-beta".to_owned()),
        Arc::clone(&critic_fn),
    );

    let input = BenchmarkPanelInput {
        pool_path: pool_path.clone(),
        out_path: out_path.clone(),
        limit: None,
        concurrency: 1,
        run_decision2_exp: true,
        decision2_model: "gemini-decision-2".to_owned(),
        include_choices: false,
        extra_critics: vec![(CriticVendor::Xai, "grok-5-beta".to_owned())],
    };

    // Run 1: fails on second critic call, but partial progress MUST already be flushed on disk (L9).
    let err = run_benchmark_panel_with_providers(&input, &providers)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("failed"));
    let partial: BenchmarkCheckpoint =
        serde_json::from_str(&std::fs::read_to_string(&out_path).unwrap()).unwrap();
    assert_eq!(partial.schema_version, BENCHMARK_SCHEMA_VERSION);
    assert_eq!(
        partial.decision2_model.as_deref(),
        Some("gemini-decision-2")
    );
    assert_eq!(
        partial
            .extra_critic_vendors
            .get("grok-5-beta")
            .map(String::as_str),
        Some("xai")
    );
    assert_eq!(partial.failed_tasks.len(), 1);
    let saved_xai = partial
        .cards
        .values()
        .find_map(|c| c.extra_critics.get("grok-5-beta"))
        .expect("card 0 xai result flushed");
    assert!(saved_xai.usage.is_some());

    // Run 2: resumes and finishes only the failed critic call without re-calling d2 or card 0.
    fail_second.store(false, Ordering::SeqCst);
    let out = run_benchmark_panel_with_providers(&input, &providers)
        .await
        .unwrap();
    assert!(out.ok);
    assert_eq!(out.decision2_exp_completed, 2);
    assert_eq!(out.extra_critic_completed["grok-5-beta"], 2);
    assert_eq!(d2_calls.load(Ordering::SeqCst), 2);
    assert_eq!(critic_calls.load(Ordering::SeqCst), 3);

    // M5 fail-closed: mismatched decision2 model MUST fail.
    let bad_d2 = BenchmarkPanelInput {
        decision2_model: "gemini-decision-1".to_owned(),
        ..input.clone()
    };
    let e_d2 = run_benchmark_panel_with_providers(&bad_d2, &providers)
        .await
        .unwrap_err();
    assert!(e_d2.to_string().contains("decision2 model mismatch"));

    // M5 fail-closed: same model name with switched vendor MUST fail.
    let bad_vendor = BenchmarkPanelInput {
        extra_critics: vec![(CriticVendor::OpenRouter, "grok-5-beta".to_owned())],
        ..input
    };
    let e_v = run_benchmark_panel_with_providers(&bad_vendor, &providers)
        .await
        .unwrap_err();
    assert!(e_v.to_string().contains("critic vendor mismatch"));
}

#[tokio::test]
async fn benchmark_rejects_out_of_range_critic_scores() {
    let dir = temp_dir("jury-bench-range");
    let pool_path = dir.path().join("pool.json");
    let out_path = dir.path().join("out.json");
    std::fs::write(
        &pool_path,
        serde_json::to_string_pretty(&sample_pool_json(1)).unwrap(),
    )
    .unwrap();

    let bad_mock = Arc::new(lablife_jury::MockJudgeProvider::new(
        "bad-critic",
        mock_critic_value(10.5, 7.0, 8.0, "deadpan_meta_restraint"),
    ));
    let mut providers = BenchmarkProviders::default();
    providers.critics.insert(
        ("gemini".to_owned(), "gemini-4-neon".to_owned()),
        wrap_critic_no_usage(bad_mock),
    );
    let input = BenchmarkPanelInput {
        pool_path,
        out_path,
        limit: None,
        concurrency: 1,
        run_decision2_exp: false,
        decision2_model: "gemini-decision-2".to_owned(),
        include_choices: false,
        extra_critics: vec![(CriticVendor::Gemini, "gemini-4-neon".to_owned())],
    };
    let err = run_benchmark_panel_with_providers(&input, &providers)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("1 call(s) failed"));
}

#[test]
fn decision2_pmf_mass_check_requires_098_to_102() {
    let low_mass_no_score = json!({
        "probabilities": { "0": 0.1, "1": 0.2, "2": 0.4 }
    });
    assert!(extract_decision2_expected_score_1_to_5(&low_mass_no_score, "q").is_err());

    let high_mass_even_with_score = json!({
        "score": 2.0,
        "probabilities": { "0": 0.4, "1": 0.4, "2": 0.3 }
    });
    assert!(extract_decision2_expected_score_1_to_5(&high_mass_even_with_score, "q").is_err());

    let valid_mass = json!({
        "probabilities": { "0": 0.0, "1": 0.0, "2": 0.2, "3": 0.5, "4": 0.29 }
    });
    let (exp, _) = extract_decision2_expected_score_1_to_5(&valid_mass, "q").unwrap();
    assert!((exp - 4.0909).abs() < 1e-3);
}

#[test]
fn shared_n_judge_aggregator_handles_pruned_3_model_and_omits_dead_slots() {
    let make_ev = |w: f64, a: f64, ag: f64, reg: RoleRegister| SingleCriticEvaluation {
        note: "Note.".to_owned(),
        labyrinth_wit10: w,
        deck_fit_and_appeal10: a,
        inhabitable_agency10: ag,
        ontology: RoleOntology::HumanVocationalAspirational,
        world_layer: RoleWorldLayer::UniversalHumanMosaic,
        register: reg,
        human_domain: RoleHumanDomain::CommerceHustle,
        comedic_device: RoleComedicDevice::DeflatingQualifier,
    };
    let panel = FiveModelPanelResult {
        grok: None,
        fable: make_ev(8.0, 6.0, 9.0, RoleRegister::DeadpanMetaRestraint),
        astra: make_ev(6.0, 8.0, 6.0, RoleRegister::AbsurdistMythicPlay),
        carbon: None,
        decision2: Decision2SingleEvaluation {
            voice1_to5: 4.0,
            agency1_to5: 5.0, // maps to 10.0
            score10_equiv: 7.75,
            voice_probabilities: None,
            agency_probabilities: None,
        },
        panel_models: Some(PanelModelIds::frontier()),
    };
    let agg = aggregate_panel(&panel);
    assert_eq!(agg.active_critic_count, 2);
    assert_eq!(agg.active_total_judge_count, 3);
    assert!((agg.mean_punch10 - 7.0).abs() < 1e-6);
    assert!((agg.mean_appeal10 - 7.0).abs() < 1e-6);
    // (9.0 + 6.0 + 10.0) / 3 = 8.33
    assert!((agg.inhabitable_agency10 - 8.33).abs() < 1e-6);
    // Deterministic 2-way tie-break favors `fable`
    assert_eq!(agg.register, RoleRegister::DeadpanMetaRestraint);
    assert_eq!(agg.raw10.grok, None);
    assert_eq!(agg.raw10.carbon, None);
    let raw_json = serde_json::to_value(agg.raw10).unwrap();
    assert!(raw_json.get("grok").is_none());
    assert!(raw_json.get("carbon").is_none());
    let notes_json = serde_json::to_value(agg.notes).unwrap();
    assert!(notes_json.get("grok").is_none());
    assert!(notes_json.get("carbon").is_none());
}

#[test]
fn benchmark_report_runs_end_to_end_with_sha256_and_lean_contrasts() {
    let dir = temp_dir("jury-bench-report");
    let pool_val = sample_pool_json(8);
    let roles = pool_val["roles"].as_array().unwrap();
    let mut ratings = Vec::new();
    let mut v3_cards = serde_json::Map::new();
    let mut v4_cards = serde_json::Map::new();

    for (i, r) in roles.iter().enumerate() {
        let rk = r["roleKey"].as_str().unwrap();
        let cid = r["cardId"].as_str().unwrap();
        let flat = r["flatName"].as_str().unwrap();
        let s = 3.0 + (i as f64) * 0.8;
        let hr = (1 + (i % 5)) as u8;
        ratings.push(json!({
            "raterName": "Mike", "raterSlug": "mike", "roleKey": rk,
            "cardId": cid, "flatName": flat, "rating1To5": hr, "ratedAt": "2026-12-30T00:00:00Z"
        }));
        ratings.push(json!({
            "raterName": "Alvaro", "raterSlug": "alvaro", "roleKey": rk,
            "cardId": cid, "flatName": flat, "rating1To5": ((i + 1) % 5 + 1) as u8, "ratedAt": "2026-12-30T00:00:00Z"
        }));
        let ev = mock_critic_value(s, s, 8.0, "deadpan_meta_restraint");
        v3_cards.insert(
            rk.to_owned(),
            json!({
                "id": cid, "roleKey": rk, "powers": [Power::Logic, Power::Wit],
                "flatName": flat, "printName": flat,
                "scoredAt": "2026-12-30T00:00:00Z", "elapsedMs": 100,
                "panel": {
                    "grok": ev, "fable": ev, "astra": ev, "carbon": ev,
                    "decision2": { "voice1To5": 1.0 + (s - 1.0) / 2.25, "agency1To5": 4.5, "score10Equiv": s },
                    "panelModels": PanelModelIds::legacy_five()
                },
                "raw10": { "grok": s, "fable": s, "astra": s, "carbon": s, "decision2": s },
                "meanPunch10": s, "meanAppeal10": s, "inhabitableAgency10": 8.0
            }),
        );
        v4_cards.insert(
            rk.to_owned(),
            json!({
                "id": cid, "roleKey": rk, "powers": [Power::Logic, Power::Wit],
                "flatName": flat, "printName": flat,
                "decision2Expanded": {
                    "model": "gemini-decision-2", "includeChoices": false,
                    "scoredAt": "2027-01-02T00:00:00Z", "elapsedMs": 180,
                    "eval": mock_d2_expanded_eval((1.0 + (s - 1.0) / 2.25).clamp(1.0, 5.0))
                },
                "extraCritics": {
                    "grok-5-beta": {
                        "model": "grok-5-beta", "provider": "xai",
                        "scoredAt": "2027-01-02T00:00:00Z", "elapsedMs": 950,
                        "raw10": s, "eval": ev,
                        "usage": { "prompt_tokens": 500, "completion_tokens": 100 }
                    }
                }
            }),
        );
    }

    let pool_path = dir.path().join("pool.json");
    let ratings_path = dir.path().join("ratings.json");
    let v3_path = dir.path().join("v3.json");
    let v4_path = dir.path().join("v4.json");
    let out_path = dir.path().join("report.json");
    let pool_bytes = serde_json::to_vec(&pool_val).unwrap();
    let pool_hash = format!("{:016x}", lablife_core::fnv1a_64_bytes(&pool_bytes));
    std::fs::write(&pool_path, &pool_bytes).unwrap();
    std::fs::write(
        &ratings_path,
        serde_json::to_string(&json!({ "version": 1, "updatedAt": "", "ratings": ratings }))
            .unwrap(),
    )
    .unwrap();
    std::fs::write(
        &v3_path,
        serde_json::to_string(&json!({
            "schemaVersion": 2, "studyId": "s", "generatedAt": "", "updatedAt": "",
            "sources": [], "promptFnv1a64": "0", "raw10Formula": "f", "isMock": false,
            "panelModels": PanelModelIds::legacy_five(), "totalTargetCards": 8,
            "completedCount": 8, "failedCards": {}, "cards": v3_cards
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        &v4_path,
        serde_json::to_string(&json!({
            "schemaVersion": 1, "generatedAt": "", "updatedAt": "",
            "poolPath": "", "poolFnv1a64": pool_hash, "raw10Formula": "f", "isMock": false,
            "totalPoolCards": 8, "failedTasks": {}, "cards": v4_cards
        }))
        .unwrap(),
    )
    .unwrap();

    let rep = run_benchmark_report(&BenchmarkReportInput {
        v4_raw_path: v4_path.clone(),
        v3_raw_path: v3_path.clone(),
        pool_path: pool_path.clone(),
        ratings_path: ratings_path.clone(),
        out_path: out_path.clone(),
        bootstrap_draws: 50,
        bootstrap_seed: 123,
    })
    .unwrap();
    assert_eq!(
        rep.evaluation_cohort,
        "development_set_120_not_final_holdout"
    );
    assert_eq!(rep.bootstrap_draws, 50);
    assert_eq!(rep.bootstrap_seed, 123);
    assert_eq!(rep.inputs.len(), 4);
    for prov in rep.inputs.values() {
        assert_eq!(prov.sha256.len(), 64);
    }
    assert!(
        rep.paired_contrasts
            .iter()
            .any(|c| c.label.contains("[LEAN-PANEL 1]"))
    );
    assert!(
        rep.paired_contrasts
            .iter()
            .any(|c| c.label.contains("[LEAN-PANEL 2]"))
    );
    assert_eq!(
        rep.models["nested-v3-5model"].mean_fold_weights, None,
        "v3 fullFitWeights must never be mislabeled as meanFoldWeights"
    );
    assert!(rep.models["nested-v3-5model"].full_fit_weights.is_some());
    assert_eq!(
        rep.models["nested-v3-5model"].inner_cv_criterion,
        "inner group-CV (concordance, rho, -RMSE)"
    );
    assert_eq!(
        rep.models["nested-v3-5model"].lambda_grid,
        vec![0.05, 0.25, 1.0, 4.0, 16.0, 64.0]
    );
    assert!(
        rep.models["baseline-3w"]
            .name
            .contains("fixed-weight dev-pool baseline")
    );
    assert_eq!(rep.usage_summary["grok-5-beta"].total_input_tokens, 4000);

    // Negative controls: mock v3, mock v4, and mismatched poolFnv1a64 MUST fail loud.
    let v3_mock_path = dir.path().join("v3_mock.json");
    let v3_mock = std::fs::read_to_string(&v3_path)
        .unwrap()
        .replace("\"isMock\":false", "\"isMock\":true");
    std::fs::write(&v3_mock_path, v3_mock).unwrap();
    let e_v3 = run_benchmark_report(&BenchmarkReportInput {
        v4_raw_path: v4_path.clone(),
        v3_raw_path: v3_mock_path,
        pool_path: pool_path.clone(),
        ratings_path: ratings_path.clone(),
        out_path: out_path.clone(),
        bootstrap_draws: 10,
        bootstrap_seed: 1,
    })
    .unwrap_err();
    assert!(e_v3.to_string().contains("mock v3"));

    let v4_mock_path = dir.path().join("v4_mock.json");
    let v4_mock = std::fs::read_to_string(&v4_path)
        .unwrap()
        .replace("\"isMock\":false", "\"isMock\":true");
    std::fs::write(&v4_mock_path, v4_mock).unwrap();
    let e_v4 = run_benchmark_report(&BenchmarkReportInput {
        v4_raw_path: v4_mock_path,
        v3_raw_path: v3_path.clone(),
        pool_path: pool_path.clone(),
        ratings_path: ratings_path.clone(),
        out_path: out_path.clone(),
        bootstrap_draws: 10,
        bootstrap_seed: 1,
    })
    .unwrap_err();
    assert!(e_v4.to_string().contains("mock v4"));

    let v4_bad_hash_path = dir.path().join("v4_bad_hash.json");
    let v4_bad_hash = std::fs::read_to_string(&v4_path)
        .unwrap()
        .replace(&pool_hash, "0000000000000000");
    std::fs::write(&v4_bad_hash_path, v4_bad_hash).unwrap();
    let e_hash = run_benchmark_report(&BenchmarkReportInput {
        v4_raw_path: v4_bad_hash_path,
        v3_raw_path: v3_path,
        pool_path,
        ratings_path,
        out_path,
        bootstrap_draws: 10,
        bootstrap_seed: 1,
    })
    .unwrap_err();
    assert!(e_hash.to_string().contains("poolFnv1a64"));
}
