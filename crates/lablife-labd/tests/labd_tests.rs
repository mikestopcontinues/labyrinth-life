#![allow(clippy::unwrap_used)]

use lablife_labd::{LabdConfig, LabdState, build_router, ensure_pq_tls_provider};
use serde_json::{Value, json};
use std::path::PathBuf;
use tokio::net::TcpListener;

#[test]
fn pq_tls_provider_prefers_x25519_mlkem768() {
    ensure_pq_tls_provider();
    let provider = rustls::crypto::CryptoProvider::get_default().unwrap();
    assert_eq!(
        provider.kx_groups[0].name(),
        rustls::NamedGroup::X25519MLKEM768
    );
}

async fn spawn_test_server(data_dir: PathBuf) -> (String, tokio::task::JoinHandle<()>) {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = LabdConfig::from_env(Some(data_dir), repo_root, None);
    let state = LabdState::init(cfg).await.unwrap();
    let app = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), handle)
}

#[tokio::test]
async fn labd_serves_manifest_priority_sweep_rater_and_jobs_end_to_end() {
    let tmp = std::env::temp_dir().join(format!("lablife-labd-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("audience")).unwrap();
    std::fs::create_dir_all(tmp.join("pages")).unwrap();
    std::fs::write(
        tmp.join("pages/sample-note.json"),
        r#"{"slug":"sample-note","title":"Sample Note","section":"rules","body":"ok"}"#,
    )
    .unwrap();

    let (base, handle) = spawn_test_server(tmp.clone()).await;
    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    // 1. Health & Manifest
    let health: Value = client
        .get(format!("{base}/api/health"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["ok"], true);

    let manifest: Value = client
        .get(format!("{base}/api/manifest"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(manifest["screens"]["rules"].is_string());
    assert!(manifest["pages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["slug"] == "sample-note"));

    // 2. Dynamic page lookup
    let page: Value = client
        .get(format!("{base}/api/pages/sample-note"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(page["spec"]["title"], "Sample Note");

    // 3. Priority queue persistence + deduplication
    let prio_item = json!({
        "axes": {
            "board": "pm18",
            "turn_order": "choice",
            "hazards": "physical-only",
            "void_rule": "optional-swap",
            "hazard_move": "ricochet",
            "luck": "draw2-keep3",
            "sanctuary_slot": "none",
            "sanctuary_mode": "none",
            "command": "hijack3",
            "rules_weight": 5,
            "move_steps": "5",
            "power_use": "optional",
            "fresh_hex": "once-per-turn",
            "goal_swap": "crossroads3",
            "deck_exhaustion": "reshuffle"
        },
        "players": 4,
        "target": 18,
        "minGames": 16
    });
    let added: Value = client
        .post(format!("{base}/api/priority"))
        .json(&prio_item)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(added["deduplicated"], false);
    assert_eq!(added["pendingCount"], 1);

    let dedup: Value = client
        .post(format!("{base}/api/priority"))
        .json(&prio_item)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(dedup["deduplicated"], true);
    assert_eq!(dedup["pendingCount"], 1);

    // Reject 6P and incoherent rulesets (e.g. OpenMarket + Crossroads3) with HTTP 400
    let bad_6p = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": prio_item["axes"],
            "players": 6,
            "target": 18,
            "minGames": 16
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_6p.status(), reqwest::StatusCode::BAD_REQUEST);

    let mut bad_axes = prio_item["axes"].clone();
    bad_axes["market_mode"] = json!("open-3");
    let bad_combo = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": bad_axes,
            "players": 4,
            "target": 18,
            "minGames": 16
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_combo.status(), reqwest::StatusCode::BAD_REQUEST);

    // Reject Creativity=board-or-market without OpenMarket and unknown Wave-A/B strings (no silent coercion)
    let mut bad_creat = prio_item["axes"].clone();
    bad_creat["market_mode"] = json!("blind-deck");
    bad_creat["creativity_mode"] = json!("board-or-market");
    let resp_creat = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": bad_creat,
            "players": 4,
            "target": 18,
            "minGames": 16
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_creat.status(), reqwest::StatusCode::BAD_REQUEST);

    let mut bogus_mkt = prio_item["axes"].clone();
    bogus_mkt["market_mode"] = json!("bogus-market");
    let resp_bogus = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": bogus_mkt,
            "players": 4,
            "target": 18,
            "minGames": 16
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_bogus.status(), reqwest::StatusCode::BAD_REQUEST);

    let mut bad_sanc = prio_item["axes"].clone();
    bad_sanc["sanctuary_slot"] = json!("none");
    bad_sanc["sanctuary_mode"] = json!("self-only");
    let resp_sanc = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": bad_sanc,
            "players": 4,
            "target": 18,
            "minGames": 16
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_sanc.status(), reqwest::StatusCode::BAD_REQUEST);

    // 4. Sweep config atomic save
    let sweep_get: Value = client
        .get(format!("{base}/api/sweep"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let sweep_save: Value = client
        .post(format!("{base}/api/sweep"))
        .json(&sweep_get["config"])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(sweep_save["ok"], true);
    assert!(tmp.join("sweep-config.json").exists());

    // 5. Human role rater upsert + undo
    let rated: Value = client
        .post(format!("{base}/api/roles/rater"))
        .json(&json!({
            "raterName": "Mike",
            "roleKey": "base-001::a trapped solipsist",
            "cardId": "base-001",
            "flatName": "a trapped solipsist",
            "rating1To5": 5
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rated["store"]["ratings"].as_array().unwrap().len(), 1);

    let undone: Value = client
        .delete(format!("{base}/api/roles/rater"))
        .json(&json!({
            "raterName": "Mike",
            "roleKey": "base-001::a trapped solipsist"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(undone["store"]["ratings"].as_array().unwrap().len(), 0);

    // 6. Role jobs snapshot & strict cardId validation
    let jobs: Value = client
        .get(format!("{base}/api/roles/jobs"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(jobs["worker"]["alive"], true);

    let bad_eval_card = client
        .post(format!("{base}/api/roles/jobs/eval"))
        .json(&json!({ "cardId": "base-abc", "customText": "a sharp skeptic" }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_eval_card.status(), reqwest::StatusCode::BAD_REQUEST);

    let bad_gen_card = client
        .post(format!("{base}/api/roles/jobs/generate"))
        .json(&json!({ "cardIds": ["base-001", "base-xyz"], "ideasPerCard": 4 }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_gen_card.status(), reqwest::StatusCode::BAD_REQUEST);

    // 7. Sweep rejects invalid sampler config and writes canonical SweepConfig
    let mut bad_sweep = sweep_get["config"].clone();
    bad_sweep["sampler"]["batchGames"] = json!(0);
    let bad_sweep_resp = client
        .post(format!("{base}/api/sweep"))
        .json(&bad_sweep)
        .send()
        .await
        .unwrap();
    assert_eq!(bad_sweep_resp.status(), reqwest::StatusCode::BAD_REQUEST);

    let mut extra_sweep = sweep_get["config"].clone();
    extra_sweep["unexpectedField"] = json!("must-be-stripped");
    let clean_sweep: Value = client
        .post(format!("{base}/api/sweep"))
        .json(&extra_sweep)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(clean_sweep["config"].get("unexpectedField").is_none());
    let persisted_sweep: Value =
        serde_json::from_str(&std::fs::read_to_string(tmp.join("sweep-config.json")).unwrap())
            .unwrap();
    assert!(persisted_sweep.get("unexpectedField").is_none());

    // 8. CORS restricts to local UI origins
    let ok_cors = client
        .get(format!("{base}/api/health"))
        .header("Origin", "http://localhost:4174")
        .send()
        .await
        .unwrap();
    assert_eq!(
        ok_cors
            .headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok()),
        Some("http://localhost:4174")
    );
    let blocked_cors = client
        .get(format!("{base}/api/health"))
        .header("Origin", "https://untrusted.example")
        .send()
        .await
        .unwrap();
    assert!(
        blocked_cors
            .headers()
            .get("access-control-allow-origin")
            .is_none()
    );

    handle.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn solo_contract_parses_cqr_v3_calibration_common_axes_and_convergence() {
    use lablife_labd::solo::load_solo_dataset;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    let tmp = std::env::temp_dir().join(format!("lablife-solo-contract-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let aud_dir = tmp.join("audience");
    std::fs::create_dir_all(&aud_dir).unwrap();

    // Seed two chronological wave SQLite DBs (phase1 and v7)
    for (filename, run_id, total_score, tier, win_rate, vlap) in [
        ("solo-phase1.sqlite", "r-p1", 72.5_f64, "exp128", 0.55_f64, 0.22_f64),
        ("solo-v7-final.sqlite", "r-v7", 86.4_f64, "az", 0.68_f64, 0.08_f64),
    ] {
        let db_path = tmp.join(filename);
        let opts = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .unwrap();
        for ddl in [
            "CREATE TABLE solo_runs (run_id TEXT, started_at TEXT, git_sha TEXT, host TEXT, games_per_tier INTEGER, notes TEXT)",
            "CREATE TABLE solo_configs (config_id TEXT, archetype TEXT, label TEXT, is_control INTEGER, config_json TEXT)",
            "CREATE TABLE solo_scores (run_id TEXT, config_id TEXT, total REAL, sk REAL, dr REAL, tn REAL, ae REAL, sf REAL, mn REAL, pass_phase0 INTEGER, notes TEXT)",
            "CREATE TABLE solo_evaluations (run_id TEXT, config_id TEXT, agent_tier TEXT, num_games INTEGER, win_rate REAL, avg_turns REAL, avg_progress_norm REAL, zero_exit_rate REAL, pure_rotary_rate REAL, stall_rotary_rate REAL, unique_coord_ratio REAL, charm_cmd_pick_rate REAL, charm_cmd_offer_rate REAL, sanctuary_use_rate REAL, clutch_rate REAL, walking_dead_frac REAL, avg_q_gap REAL, avg_max_no_progress REAL, min_power_pick_rate REAL, defeat_reasons_json TEXT, power_offered_json TEXT, power_picked_json TEXT, mode_metrics_json TEXT)",
            "CREATE TABLE solo_ablations (run_id TEXT, base_config_id TEXT, ablation_config_id TEXT, ablation_kind TEXT, win_rate_delta REAL, progress_delta REAL, policy_jsd REAL, num_seeds INTEGER)",
        ] {
            sqlx::query(ddl).execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO solo_runs VALUES (?, '2026-12-27T00:00:00Z', 'abc123', 'local', 100, 'ok')")
            .bind(run_id)
            .execute(&pool)
            .await
            .unwrap();
        let cfg_json = json!({
            "common": {
                "board": "playmat-r3-pm9",
                "turn_order": "choice",
                "clock": { "deck-as-clock": { "deck_size": 120 } },
                "defense_slot": "sanctuary",
                "erosion": "wake-collapse",
                "charm_command": "mode-verb",
                "luck_mode": "draw2-keep3-return-bottom",
                "restless_labyrinth": true
            }
        });
        sqlx::query("INSERT INTO solo_configs VALUES ('cfg-1', 'usurpers-wake', 'v7-wake/champ', 0, ?)")
            .bind(cfg_json.to_string())
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO solo_scores VALUES (?, 'cfg-1', ?, 85.0, 90.0, 82.0, 88.0, 80.0, 84.0, 1, 'strong')")
            .bind(run_id)
            .bind(total_score)
            .execute(&pool)
            .await
            .unwrap();
        let mm = json!({ "victory_lap_frac": vlap }).to_string();
        sqlx::query("INSERT INTO solo_evaluations VALUES (?, 'cfg-1', ?, 100, ?, 28.0, 0.85, 0.01, 0.0, 0.0, 0.9, 0.5, 0.6, 0.4, 0.3, 0.05, 0.12, 2.0, 0.2, '{}', '[]', '[]', ?)")
            .bind(run_id)
            .bind(tier)
            .bind(win_rate)
            .bind(mm)
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
    }

    // Write schema-exact solo-cqr-v3-calibration.json fixture
    let cal_fixture = json!({
        "schemaVersion": "solo-cqr-v3.6.0",
        "validationSummary": {
            "pollRecPlusSlices": { "sharedBoxes2PPlus": { "n": 180, "mae": 0.06, "spearmanRho": 0.82 } },
            "ratingAndSplitConformalSlices": {
                "sharedBoxes2PPlus": { "n": 240, "r2": 0.74, "mae": 0.28, "weightedCoverage80": 0.81, "weightedCoverage90": 0.91 }
            },
            "simplexViolations": 0
        },
        "empiricalDecision2BenchmarkAnchor": {
            "loocvMetrics": { "n": 30, "r2": 0.78, "mae": 0.22, "pearsonR": 0.88, "spearmanRho": 0.86 }
        },
        "hypeImmunityNegativeControlAudit": {
            "neutralStrip91CalibratedBgg": 6.41,
            "hypedStrip91CalibratedBgg": 6.44,
            "hypeInflationBggDelta": 0.03,
            "bothStrictlyBelowAllFinalists": true
        },
        "all23Phase2QuantV2": [{
            "configId": "cfg-1",
            "label": "v7-wake/champ",
            "archetype": "usurpers-wake",
            "wave2Enhanced": true,
            "poll": { "pBest": 0.28, "pRecPlus": 0.84 },
            "mechHealth": { "mechDeltaBgg": 0.14 },
            "soloCqrV2": { "pointBgg": 7.82, "ci80": [7.52, 8.12] }
        }],
        "finalistUnifiedSummary": [{
            "modePrefix": "v7-wake",
            "engineLabel": "v7-wake/champ",
            "currentBaseline": {
                "quantSoloCqrV2Bgg": 7.65,
                "quantCi80": [7.35, 7.95],
                "poll1PRecPlus": 0.80,
                "poll1PBest": 0.24,
                "mechDeltaBgg": 0.10,
                "avatarD1To5": 4.1,
                "avatarCalibratedBgg": 7.70,
                "avatarRecPlus": 0.82,
                "avatarBounce": 0.08,
                "bySharedBoxCohortD1To5": { "C6_CozySpatial": 4.2 },
                "unifiedSoloBggV2": 7.68,
                "unifiedCi80": [7.40, 7.96]
            },
            "wave2ZeroComponentEnhanced": {
                "quantSoloCqrV2Bgg": 7.88,
                "quantCi80": [7.58, 8.18],
                "poll1PRecPlus": 0.86,
                "poll1PBest": 0.30,
                "mechDeltaBgg": 0.18,
                "avatarD1To5": 4.3,
                "avatarCalibratedBgg": 7.95,
                "avatarRecPlus": 0.88,
                "avatarBounce": 0.05,
                "bySharedBoxCohortD1To5": { "C6_CozySpatial": 4.4 },
                "unifiedSoloBggV2": 7.92,
                "unifiedCi80": [7.64, 8.20]
            },
            "wave2StructuralLiftBgg": 0.24,
            "wave2AvatarLiftBgg": 0.25
        }],
        "multiWaveTrajectory": {
            "perArchetypeConvergence": {
                "usurpers-wake": [
                    { "datasetKey": "phase1", "bestUnifiedEstBggV2": 7.31 },
                    { "datasetKey": "v7", "bestUnifiedEstBggV2": 7.92 }
                ]
            }
        },
        "pairwiseBradleyTerryTournament": {
            "leaderboard": [{
                "code": "UW",
                "engineLabel": "v7-wake/champ",
                "archetype": "usurpers-wake",
                "btLogStrength": 0.85,
                "meanPairwiseWinRate": 0.67,
                "stationarySingleCellAvatarBgg": 7.90,
                "btShrinkageAvatarBgg": 7.93
            }]
        },
        "multiModePortfolioAnalysis": [{
            "packageId": "pkg-2",
            "label": "2 Modes",
            "modeCount": 2,
            "soloRulebookPages": 4.0,
            "firstNightSmoothStartProb": 0.91,
            "directRecPlusProb": 0.88,
            "empiricalRulebookBloatDragBgg": -0.02,
            "portfolio1PSoloBggV3": 7.95,
            "projectedOverall1To6PBoxBgg": 7.89
        }]
    });
    std::fs::write(
        aud_dir.join("solo-cqr-v3-calibration.json"),
        serde_json::to_string_pretty(&cal_fixture).unwrap(),
    )
    .unwrap();

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = LabdConfig {
        data_dir: tmp.clone(),
        audience_dir: aud_dir.clone(),
        solo_dir: tmp.clone(),
        repo_root: repo_root.clone(),
        static_dir: None,
    };
    let payload = load_solo_dataset(&cfg, None).await.unwrap();
    assert_eq!(payload["ready"], true);
    assert_eq!(payload["audienceStudyLabel"], "SoloCQR v3");
    assert!(payload["audienceByArchetype"]["usurpers-wake"]["unifiedSoloBgg"].as_f64().unwrap() > 7.8);
    assert_eq!(payload["audienceByVariant"]["v7-wake/champ"]["isFinalistUnified"], true);
    assert_eq!(payload["audienceCalibration"]["finalists"].as_array().unwrap().len(), 1);
    assert_eq!(payload["audienceCalibration"]["btLeaderboard"].as_array().unwrap().len(), 1);
    assert_eq!(payload["audienceCalibration"]["portfolioPackages"].as_array().unwrap().len(), 1);
    let chips = payload["configs"][0]["commonAxes"].as_array().unwrap();
    assert!(chips.iter().any(|v| v == "Play Mat · 9 loops"));
    assert!(chips.iter().any(|v| v == "120-card deck clock"));
    assert!(chips.iter().any(|v| v == "Restless Labyrinth"));
    let conv = payload["convergenceByArchetype"]["usurpers-wake"].as_array().unwrap();
    assert_eq!(conv.len(), 2);
    assert_eq!(conv[0]["waveKey"], "phase1");
    assert_eq!(conv[0]["evalFamily"], "cpu");
    assert_eq!(conv[0]["bestBgg"], 7.31);
    assert_eq!(conv[1]["waveKey"], "v7");
    assert_eq!(conv[1]["evalFamily"], "neural");
    assert_eq!(conv[1]["bestBgg"], 7.92);

    // Also contract-verify against real solo-cqr-v3-calibration.json if present on this machine.
    let real_candidates = [
        repo_root.join("apps/lllab/.e2e-data/audience/solo-cqr-v3-calibration.json"),
        std::env::var("HOME")
            .map_or_default(PathBuf::from)
            .join(".local/share/lablife/audience/solo-cqr-v3-calibration.json"),
    ];
    for real_path in real_candidates {
        if real_path.is_file() {
            let empty_data = tmp.join("empty-real-data");
            std::fs::create_dir_all(&empty_data).unwrap();
            let real_dir = real_path.parent().unwrap().to_path_buf();
            let real_cfg = LabdConfig {
                data_dir: empty_data,
                audience_dir: real_dir,
                solo_dir: tmp.clone(),
                repo_root: repo_root.clone(),
                static_dir: None,
            };
            let real_overlay = lablife_labd::solo_overlay::load_solo_audience_overlay(&real_cfg);
            assert_eq!(real_overlay.study_label.as_deref(), Some("SoloCQR v3"));
            assert!(!real_overlay.by_archetype.as_object().unwrap().is_empty());
            assert!(!real_overlay.by_variant.as_object().unwrap().is_empty());
            assert_ne!(
                real_overlay.calibration["finalists"]
                    .as_array()
                    .unwrap()
                    .len(),
                0
            );
            assert_ne!(
                real_overlay.calibration["btLeaderboard"]
                    .as_array()
                    .unwrap()
                    .len(),
                0
            );
            break;
        }
    }

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn overview_audience_summary_parses_real_all_120_summary_and_working_baseline_objective() {
    use lablife_labd::audience_api::load_overview_audience_summary;
    use lablife_labd::manifest::load_manifest;

    let tmp = std::env::temp_dir().join(format!("lablife-aud-summary-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let data_dir = tmp.join("data");
    let custom_aud = tmp.join("ext-audience");
    std::fs::create_dir_all(data_dir.join("audience")).unwrap();
    std::fs::create_dir_all(&custom_aud).unwrap();

    std::fs::write(
        custom_aud.join("all-120-roles-deck-audit.json"),
        serde_json::to_string(&json!({
            "studyId": "all-120",
            "summary": {
                "totalCards": 120,
                "topClassicsCount": 25,
                "solidKeepersCount": 63,
                "borderlinePolishCount": 9,
                "consensusIterateCount": 23
            },
            "ranked120": [
                { "id": "base-001", "deckComposite100": 80.0 },
                { "id": "base-002", "deckComposite100": 70.0 }
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        custom_aud.join("working-baseline-v1-audit.json"),
        serde_json::to_string(&json!({
            "workingBaselineObjective": { "totalObjective100": 73.908 }
        }))
        .unwrap(),
    )
    .unwrap();

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = LabdConfig {
        data_dir,
        audience_dir: custom_aud.clone(),
        solo_dir: tmp.clone(),
        repo_root: repo_root.clone(),
        static_dir: None,
    };

    let summary = load_overview_audience_summary(&cfg);
    assert_eq!(summary["roles"]["tierCounts"]["top_classic"], 25);
    assert_eq!(summary["roles"]["tierCounts"]["solid_keeper"], 63);
    assert_eq!(summary["roles"]["tierCounts"]["borderline"], 9);
    assert_eq!(summary["roles"]["tierCounts"]["iterate"], 23);
    assert!((summary["roles"]["workingBaselineObjective"].as_f64().unwrap() - 73.908).abs() < 1e-6);

    // Manifest fingerprints must incorporate files inside custom cfg.audience_dir.
    let m1 = load_manifest(&cfg, false);
    assert!(m1["screens"]["roles"].as_str().unwrap().contains("all-120-roles-deck-audit.json"));
    assert_eq!(m1["screens"]["roleRate"], "empty");

    // Saving a rating writes into cfg.audience_dir and updates screens.roleRate fingerprint.
    lablife_labd::audience_api::save_human_role_rating(
        &cfg,
        &json!({
            "raterName": "Mike",
            "roleKey": "base-001::a calm judge",
            "cardId": "base-001",
            "flatName": "a calm judge",
            "rating1To5": 5
        }),
    )
    .unwrap();
    assert!(custom_aud.join("human-role-ratings.json").exists());
    let m2 = load_manifest(&cfg, false);
    assert!(m2["screens"]["roleRate"].as_str().unwrap().contains("human-role-ratings.json"));

    // Also contract-verify against real audience files if present on this machine.
    let real_aud_candidates = [
        repo_root.join("apps/lllab/.e2e-data/audience"),
        std::env::var("HOME")
            .map_or_default(PathBuf::from)
            .join(".local/share/lablife/audience"),
    ];
    for real_dir in real_aud_candidates {
        if real_dir.join("all-120-roles-deck-audit.json").is_file()
            && real_dir.join("working-baseline-v1-audit.json").is_file()
        {
            let empty_data = tmp.join("empty-aud-data");
            std::fs::create_dir_all(&empty_data).unwrap();
            let real_cfg = LabdConfig {
                data_dir: empty_data,
                audience_dir: real_dir,
                solo_dir: tmp.clone(),
                repo_root: repo_root.clone(),
                static_dir: None,
            };
            let real_sum = load_overview_audience_summary(&real_cfg);
            let tc = &real_sum["roles"]["tierCounts"];
            let total_tiers = tc["top_classic"].as_u64().unwrap_or(0)
                + tc["solid_keeper"].as_u64().unwrap_or(0)
                + tc["borderline"].as_u64().unwrap_or(0)
                + tc["iterate"].as_u64().unwrap_or(0);
            assert_eq!(total_tiers, 120);
            assert!(
                real_sum["roles"]["workingBaselineObjective"]
                    .as_f64()
                    .unwrap_or(0.0)
                    > 50.0
            );
            break;
        }
    }

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn role_job_manager_marks_orphans_preserves_heartbeat_and_cancels_active_child() {
    use lablife_labd::jobs::{JOBS_SQLITE_FILENAME, RoleJobManager};
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    let tmp = std::env::temp_dir().join(format!("lablife-jobs-life-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // Pre-seed an orphaned running job in SQLite before RoleJobManager::open()
    let db_path = tmp.join(JOBS_SQLITE_FILENAME);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&db_path).create_if_missing(true))
        .await
        .unwrap();
    sqlx::query(
        "CREATE TABLE jobs (
            id TEXT PRIMARY KEY, kind TEXT NOT NULL, status TEXT NOT NULL,
            priority INTEGER NOT NULL DEFAULT 0, dedupe_key TEXT, payload_json TEXT NOT NULL,
            progress_json TEXT, result_json TEXT, error TEXT, worker_pid INTEGER,
            created_at TEXT NOT NULL, started_at TEXT, updated_at TEXT NOT NULL, finished_at TEXT
        )",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO jobs (id, kind, status, priority, payload_json, created_at, updated_at)
         VALUES ('orphan-1', 'evaluate_custom_role', 'running', 10, '{}', '2026-12-27T00:00:00Z', '2026-12-27T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    let cfg = LabdConfig {
        data_dir: tmp.clone(),
        audience_dir: tmp.join("audience"),
        solo_dir: tmp.clone(),
        repo_root: tmp.clone(),
        static_dir: None,
    };

    // Place a fake executable `target/release/lablife-jury` inside `tmp` so we can test
    // real subprocess lifecycle, heartbeat preservation, and active child cancellation without
    // touching global environment variables.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let fake_dir = tmp.join("target/release");
        std::fs::create_dir_all(&fake_dir).unwrap();
        let fake_bin = fake_dir.join("lablife-jury");
        let args_log = tmp.join("jury-args.log");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\nexec sleep 30\n",
            args_log.display()
        );
        std::fs::write(&fake_bin, script).unwrap();
        std::fs::set_permissions(&fake_bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let mgr = RoleJobManager::open(cfg).await.unwrap();
    let snap = mgr.list_snapshot(10).await.unwrap();
    let orphan = snap["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["id"] == "orphan-1")
        .unwrap();
    assert_eq!(orphan["status"], "failed");
    assert!(orphan["error"].as_str().unwrap().contains("restart"));

    #[cfg(unix)]
    {
        // Enqueue an eval job with a leading-dash text value to verify `--text=<val>` + live cancellation
        let enq = mgr
            .enqueue_eval(&json!({
                "cardId": "base-007",
                "customText": "-leading dash role"
            }))
            .await
            .unwrap();
        let job_id = enq["job"]["id"].as_str().unwrap().to_owned();

        // Wait briefly for worker to enter 'running' and write args
        let mut saw_running = false;
        for _ in 0..40 {
            let s = mgr.list_snapshot(10).await.unwrap();
            let cur = s["worker"]["currentJobId"].as_str();
            let status = s["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|j| j["id"] == job_id)
                .and_then(|j| j["status"].as_str());
            if status == Some("running") && cur == Some(job_id.as_str()) {
                // Calling list_snapshot a second time must NOT clobber currentJobId!
                let s2 = mgr.list_snapshot(10).await.unwrap();
                assert_eq!(s2["worker"]["currentJobId"].as_str(), Some(job_id.as_str()));
                saw_running = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        assert!(saw_running, "job never transitioned to running with active heartbeat");

        let mut logged_args = String::new();
        for _ in 0..40 {
            if let Ok(content) = std::fs::read_to_string(tmp.join("jury-args.log"))
                && !content.is_empty()
            {
                logged_args = content;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        assert!(
            logged_args.contains("--text=-leading dash role"),
            "expected --text=<val> arg, got: {logged_args}"
        );

        let cancelled = mgr.cancel_job(&job_id).await.unwrap();
        assert_eq!(cancelled["status"], "cancelled");

        // Confirm child terminates promptly and heartbeat clears without overwriting 'cancelled'
        let mut cleared = false;
        for _ in 0..40 {
            let s = mgr.list_snapshot(10).await.unwrap();
            let st = s["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|j| j["id"] == job_id)
                .and_then(|j| j["status"].as_str());
            assert_eq!(st, Some("cancelled"));
            if s["worker"]["currentJobId"].is_null() {
                cleared = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        assert!(cleared, "cancelled child did not terminate promptly");
    }

    // Verify `should_trust_persisted_cqr` checks `cqrModelFingerprint == m.fingerprint()` strictly
    let model = lablife_audience::load_cqr_model_v3(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/audience/bgg-cqr-runtime-model.json"),
    )
    .unwrap();
    let mut meta = std::collections::HashMap::new();
    meta.insert("cqrFeatureSpecHash".to_owned(), model.feature_spec_hash.clone());
    assert!(!lablife_labd::rules::should_trust_persisted_cqr(&meta, Some(&model)));
    meta.insert("cqrModelFingerprint".to_owned(), "stale-fp".to_owned());
    assert!(!lablife_labd::rules::should_trust_persisted_cqr(&meta, Some(&model)));
    meta.insert("cqrModelFingerprint".to_owned(), model.fingerprint());
    assert!(lablife_labd::rules::should_trust_persisted_cqr(&meta, Some(&model)));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn synthesize_unmaterialized_uses_real_pm_se_max_p95_exact_bounds_and_loss_aversion() {
    use lablife_lab::store::LoadedSurrogateModel;
    use lablife_lab::surrogate::{
        FeaturePlanDomains, METRIC_NAMES, MetricId, RidgeFit, TargetRangeConfig,
        build_feature_plan_spec,
    };
    use lablife_lab::OnDemandSurrogateEngine;
    use lablife_labd::rules_synth::synthesize_unmaterialized_config;

    // Non-standard narrow target range (10..=14) that previously got distorted by `.clamp(12, 36)`
    let fp = build_feature_plan_spec(
        &FeaturePlanDomains::default(),
        TargetRangeConfig { min: 10, max: 14, coarse_step: 1 },
    );
    let dim = fp.dim;
    let make_const_fit = |val: f64, var: f64| -> RidgeFit {
        let mut beta = vec![0.0; dim];
        beta[0] = val;
        let mut cov_beta = vec![0.0; dim * dim];
        cov_beta[0] = var;
        RidgeFit {
            beta,
            cov_beta,
            dim,
            n_obs: 32,
            tau2: 0.0,
        }
    };

    let mut models = Vec::new();
    // Different P95 across 2P..=5P (52, 60, 68, 91) so max (91.0) != mean (67.75)!
    let p95_by_p = [52.0, 60.0, 68.0, 91.0];
    for (pi, &p) in [2i32, 3, 4, 5].iter().enumerate() {
        for (mi, &name) in METRIC_NAMES.iter().enumerate() {
            let (val, var) = if mi == MetricId::P95.index() {
                (p95_by_p[pi], 4.0)
            } else if mi == MetricId::Turns.index() {
                // Zero variance on turns so turns_se == 0.0, while other metrics have variance -> pm_se > 0!
                (38.0, 0.0)
            } else if mi == MetricId::SdPlusDraw.index() {
                (0.05, 0.0025)
            } else if mi == MetricId::ExpMinusClb.index() {
                (0.32, 0.01)
            } else {
                (lablife_lab::surrogate::METRIC_DEFAULTS[mi], 0.001)
            };
            models.push(LoadedSurrogateModel {
                players: p,
                metric: name.to_owned(),
                fit: make_const_fit(val, var),
                grand_mean: val,
            });
        }
    }
    // Load explicit `aud:lossAversion` model predicting 0.37 (distinct from fallback 0.12)
    models.push(LoadedSurrogateModel {
        players: 0,
        metric: "aud:lossAversion".to_owned(),
        fit: make_const_fit(0.37, 0.0001),
        grand_mean: 0.37,
    });

    let engine = OnDemandSurrogateEngine::try_from_parts(fp, models).unwrap();
    let ax = lablife_audience::RulesetAxes {
        board: "pm9".to_owned(),
        turn_order: "play-then-move".to_owned(),
        hazards: "physical-only".to_owned(),
        void_rule: "optional-swap".to_owned(),
        hazard_move: "ricochet".to_owned(),
        luck: "top-deck-power".to_owned(),
        sanctuary_slot: "deviance".to_owned(),
        sanctuary_mode: "perim-inhab".to_owned(),
        command: "hijack3".to_owned(),
        know_how_override: "remove-and-draw".to_owned(),
        deck_exhaustion: "no-reshuffle-sd".to_owned(),
        move_steps: "5".to_owned(),
        power_use: "optional".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "crossroads3".to_owned(),
        ..Default::default()
    };
    let key = lablife_lab::surrogate::format_opt_config_key(&ax);
    let (rec, detail) = synthesize_unmaterialized_config(&key, &engine, None).unwrap();

    // 1. Target range matches exact `fp.target_min..=fp.target_max` (10..=14, NOT clamped to 12)
    assert_eq!(detail["targetOpt"]["range"], json!([10, 14]));
    let targets: Vec<i64> = detail["targetCurves"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["players"] == 2)
        .map(|c| c["target"].as_i64().unwrap())
        .collect();
    assert_eq!(targets, vec![10, 11, 12, 13, 14]);

    // 2. `ai.p95` is MAX across player counts (91.0), NOT mean (67.75)
    assert!((rec["ai"]["p95"].as_f64().unwrap() - 91.0).abs() < 1e-6);

    // 3. `aud:lossAversion` model (0.37) is used instead of hardcoded 0.12
    assert!((rec["audience"]["lossAversion"].as_f64().unwrap() - 0.37).abs() < 1e-3);

    // 4. `pm_se` is propagated from non-turns metric variance even when `turns_se == 0`
    let first_cell_se = detail["cells"][0]["se"].as_f64().unwrap();
    assert!(
        first_cell_se > 0.1,
        "expected propagated pm_se > 0.1 when turns_se == 0, got {first_cell_se}"
    );
}
