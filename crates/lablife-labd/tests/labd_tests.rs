#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use lablife_labd::{LabdConfig, LabdState, build_router};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Once;
use tokio::net::TcpListener;

static TEST_PQ_TLS_INIT: Once = Once::new();

fn ensure_pq_tls_provider() {
    TEST_PQ_TLS_INIT.call_once(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
}

fn make_tempdir(prefix: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .expect("create test tempdir")
}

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
    let tmp = make_tempdir("lablife-labd-test");
    std::fs::create_dir_all(tmp.path().join("audience")).unwrap();
    std::fs::create_dir_all(tmp.path().join("pages")).unwrap();
    std::fs::write(
        tmp.path().join("pages/sample-note.json"),
        r#"{"slug":"sample-note","title":"Sample Note","section":"rules","body":"ok"}"#,
    )
    .unwrap();

    let (base, handle) = spawn_test_server(tmp.path().to_path_buf()).await;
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
    assert!(
        manifest["pages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["slug"] == "sample-note")
    );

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
            "hazard_move": "ricochet",
            "fresh_hex": "once-per-turn",
            "goal_swap": "draw2-pick1",
            "sanctuary_slot": "none",
            "sanctuary_mode": "none",
            "luck": "draw2-keep3",
            "philosophy_mode": "discard-blind-top",
            "command": "hijack3",
            "stealth_mode": "white-only",
            "charm_mode": "flip-only",
            "chapters_mode": "off",
            "side_hustle_mode": "off",
            "greed_reinvention": "on",
            "rules_weight": 5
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

    // Reject 6P and incoherent v13 rulesets with HTTP 400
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
    bad_axes["sanctuary_slot"] = json!("luck");
    bad_axes["sanctuary_mode"] = json!("self-or-perim");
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

    // Reject Philosophy=sanctuary without sanctuary_slot=philosophy and unknown stealth_mode strings
    let mut bad_phil = prio_item["axes"].clone();
    bad_phil["philosophy_mode"] = json!("sanctuary");
    let resp_creat = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": bad_phil,
            "players": 4,
            "target": 18,
            "minGames": 16
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_creat.status(), reqwest::StatusCode::BAD_REQUEST);

    let mut bogus_stealth = prio_item["axes"].clone();
    bogus_stealth["stealth_mode"] = json!("bogus-stealth");
    let resp_bogus = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": bogus_stealth,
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
    bad_sanc["sanctuary_mode"] = json!("self-or-perim");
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
    assert!(tmp.path().join("sweep-config.json").exists());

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
    let persisted_sweep: Value = serde_json::from_str(
        &std::fs::read_to_string(tmp.path().join("sweep-config.json")).unwrap(),
    )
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

    let tmp = make_tempdir("lablife-solo-contract");
    let aud_dir = tmp.path().join("audience");
    std::fs::create_dir_all(&aud_dir).unwrap();

    // Seed two chronological wave SQLite DBs (phase1 and v7)
    for (filename, run_id, total_score, tier, win_rate, vlap) in [
        (
            "solo-phase1.sqlite",
            "r-p1",
            72.5_f64,
            "exp128",
            0.55_f64,
            0.22_f64,
        ),
        (
            "solo-v7-final.sqlite",
            "r-v7",
            86.4_f64,
            "az",
            0.68_f64,
            0.08_f64,
        ),
    ] {
        let db_path = tmp.path().join(filename);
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
        sqlx::query(
            "INSERT INTO solo_configs VALUES ('cfg-1', 'usurpers-wake', 'v7-wake/champ', 0, ?)",
        )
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
        data_dir: tmp.path().to_path_buf(),
        audience_dir: aud_dir.clone(),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: repo_root.clone(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let payload = load_solo_dataset(&cfg, None).await.unwrap();
    assert_eq!(payload["ready"], true);
    assert_eq!(payload["audienceStudyLabel"], "SoloCQR v3");
    assert_eq!(payload["liveSharedBoxSummary"]["bestConfigId"], "cfg-1");
    assert_eq!(
        payload["liveSharedBoxSummary"]["baseMpBggSource"],
        "studio-baseline"
    );
    assert!(
        payload["configs"][0]["liveAudience"]["soloBgg"]
            .as_f64()
            .is_some_and(|v| v > 3.0 && v < 9.5)
    );
    assert!(
        payload["configs"][0]["liveAudience"]["combinedBoxBgg"]
            .as_f64()
            .is_some_and(|v| v > 3.0 && v < 9.5)
    );
    assert!(payload["configs"][0]["liveAudience"]["recommended1POnBox"].is_boolean());
    assert!(payload["liveSharedBoxSummary"]["recommended1POnBox"].is_boolean());
    assert!(
        payload["audienceByArchetype"]["usurpers-wake"]["unifiedSoloBgg"]
            .as_f64()
            .unwrap()
            > 7.8
    );
    assert_eq!(
        payload["audienceByVariant"]["v7-wake/champ"]["isFinalistUnified"],
        true
    );
    assert_eq!(
        payload["audienceCalibration"]["finalists"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        payload["audienceCalibration"]["btLeaderboard"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        payload["audienceCalibration"]["portfolioPackages"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let chips = payload["configs"][0]["commonAxes"].as_array().unwrap();
    assert!(chips.iter().any(|v| v == "Play Mat · 9 loops"));
    assert!(chips.iter().any(|v| v == "120-card deck clock"));
    assert!(chips.iter().any(|v| v == "Restless Labyrinth"));
    let conv = payload["convergenceByArchetype"]["usurpers-wake"]
        .as_array()
        .unwrap();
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
            let empty_data = tmp.path().join("empty-real-data");
            std::fs::create_dir_all(&empty_data).unwrap();
            let real_dir = real_path.parent().unwrap().to_path_buf();
            let real_cfg = LabdConfig {
                data_dir: empty_data,
                audience_dir: real_dir,
                solo_dir: tmp.path().to_path_buf(),
                repo_root: repo_root.clone(),
                static_dir: None,
                solo_cosmo_host: None,
            };
            let real_overlay = lablife_labd::solo::overlay::load_solo_audience_overlay(&real_cfg);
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
    use lablife_labd::api::audience::load_overview_audience_summary;
    use lablife_labd::manifest::load_manifest;

    let tmp = make_tempdir("lablife-aud-summary");
    let data_dir = tmp.path().join("data");
    let custom_aud = tmp.path().join("ext-audience");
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
        solo_dir: tmp.path().to_path_buf(),
        repo_root: repo_root.clone(),
        static_dir: None,
        solo_cosmo_host: None,
    };

    let summary = load_overview_audience_summary(&cfg);
    assert_eq!(summary["roles"]["tierCounts"]["top_classic"], 25);
    assert_eq!(summary["roles"]["tierCounts"]["solid_keeper"], 63);
    assert_eq!(summary["roles"]["tierCounts"]["borderline"], 9);
    assert_eq!(summary["roles"]["tierCounts"]["iterate"], 23);
    assert!(
        (summary["roles"]["workingBaselineObjective"]
            .as_f64()
            .unwrap()
            - 73.908)
            .abs()
            < 1e-6
    );

    // Manifest fingerprints must incorporate files inside custom cfg.audience_dir.
    let m1 = load_manifest(&cfg, false);
    assert!(
        m1["screens"]["roles"]
            .as_str()
            .unwrap()
            .contains("all-120-roles-deck-audit.json")
    );
    let role_rate_fp1 = m1["screens"]["roleRate"].as_str().unwrap();
    assert!(role_rate_fp1.starts_with("base-roles:base.json:"));
    assert!(!role_rate_fp1.contains("human-role-ratings.json"));

    // Saving a rating writes into cfg.audience_dir and updates screens.roleRate fingerprint.
    lablife_labd::api::audience::save_human_role_rating(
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
    assert!(
        m2["screens"]["roleRate"]
            .as_str()
            .unwrap()
            .contains("human-role-ratings.json")
    );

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
            let empty_data = tmp.path().join("empty-aud-data");
            std::fs::create_dir_all(&empty_data).unwrap();
            let real_cfg = LabdConfig {
                data_dir: empty_data,
                audience_dir: real_dir,
                solo_dir: tmp.path().to_path_buf(),
                repo_root: repo_root.clone(),
                static_dir: None,
                solo_cosmo_host: None,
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

    let tmp = make_tempdir("lablife-jobs-life");

    // Pre-seed an orphaned running job in SQLite before RoleJobManager::open()
    let db_path = tmp.path().join(JOBS_SQLITE_FILENAME);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&db_path)
                .create_if_missing(true),
        )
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
        data_dir: tmp.path().to_path_buf(),
        audience_dir: tmp.path().join("audience"),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };

    // Place a fake executable `target/release/lablife-jury` inside `tmp` so we can test
    // real subprocess lifecycle, heartbeat preservation, and active child cancellation without
    // touching global environment variables.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let fake_dir = tmp.path().join("target/release");
        std::fs::create_dir_all(&fake_dir).unwrap();
        let fake_bin = fake_dir.join("lablife-jury");
        let args_log = tmp.path().join("jury-args.log");
        let args_tmp = tmp.path().join("jury-args.log.tmp");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\" && mv \"{}\" \"{}\"\nexec sleep 30\n",
            args_tmp.display(),
            args_tmp.display(),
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
        assert!(
            saw_running,
            "job never transitioned to running with active heartbeat"
        );

        let mut logged_args = String::new();
        for _ in 0..40 {
            if let Ok(content) = std::fs::read_to_string(tmp.path().join("jury-args.log"))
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
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/audience/bgg-cqr-runtime-model.json"),
    )
    .unwrap();
    let mut meta = std::collections::HashMap::new();
    meta.insert(
        "cqrFeatureSpecHash".to_owned(),
        model.feature_spec_hash.clone(),
    );
    assert!(!lablife_labd::rules::should_trust_persisted_cqr(
        &meta,
        Some(&model)
    ));
    meta.insert("cqrModelFingerprint".to_owned(), "stale-fp".to_owned());
    assert!(!lablife_labd::rules::should_trust_persisted_cqr(
        &meta,
        Some(&model)
    ));
    meta.insert("cqrModelFingerprint".to_owned(), model.fingerprint());
    assert!(lablife_labd::rules::should_trust_persisted_cqr(
        &meta,
        Some(&model)
    ));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn synthesize_unmaterialized_uses_real_pm_se_max_p95_exact_bounds_and_loss_aversion() {
    use lablife_lab::LoadedSurrogateModel;
    use lablife_lab::OnDemandSurrogateEngine;
    use lablife_lab::surrogate::{
        FeaturePlanDomains, METRIC_NAMES, MetricId, RidgeFit, TargetRangeConfig,
        build_feature_plan_spec,
    };
    use lablife_labd::rules::synth::synthesize_unmaterialized_config;

    // Non-standard narrow target range (10..=14) that previously got distorted by `.clamp(12, 36)`
    let fp = build_feature_plan_spec(
        &FeaturePlanDomains::default(),
        TargetRangeConfig {
            min: 10,
            max: 14,
            coarse_step: 1,
        },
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
        board: "pm18".to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw1-pick-hand".to_owned(),
        sanctuary_slot: "philosophy".to_owned(),
        sanctuary_mode: "self-or-card".to_owned(),
        luck: "draw3-keep3".to_owned(),
        philosophy_mode: "sanctuary".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "local-teleport".to_owned(),
        charm_mode: "peek-and-swap".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "on".to_owned(),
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

    // 5. Verify target curve points from `predict_ridge_target_curve_exact` match `evaluate_cell`
    for pt in detail["targetCurves"].as_array().unwrap() {
        let p = pt["players"].as_u64().unwrap() as usize;
        let t = pt["target"].as_i64().unwrap() as i16;
        let slow = engine.evaluate_cell(&ax, p, t);
        let fast_pm = pt["pm"].as_f64().unwrap();
        let slow_pm = (slow.ai.pm * 100.0).round() / 100.0;
        assert!(
            (fast_pm - slow_pm).abs() <= 0.01,
            "target curve pm mismatch at p={p} t={t}: fast={fast_pm} slow={slow_pm}"
        );
    }
}

#[tokio::test]
async fn labd_cache_invalidates_on_atomic_json_overwrite_candidate_priority_and_publish_seq() {
    use lablife_lab::surrogate::{
        FeaturePlanDomains, METRIC_DEFAULTS, METRIC_NAMES, MetricId, TargetRangeConfig,
        build_feature_plan_spec, format_opt_config_key, pack_beta_f32, pack_cov_upper_f32,
    };
    use lablife_store::mp::{SqliteConfigRow, SqliteSurrogateRow, SweepSqliteWriter};

    let tmp = make_tempdir("lablife-cache-inval");
    let data_dir = tmp.path().join("data");
    let lower_aud = tmp.path().join("ext-aud");
    std::fs::create_dir_all(data_dir.join("audience")).unwrap();
    std::fs::create_dir_all(&lower_aud).unwrap();

    // Seed initial JSON artifacts
    let icon_path = data_dir.join("audience/icon-permutation-study.json");
    lablife_labd::config::write_json_atomic(
        &icon_path,
        &json!({
            "generatedAt": "2026-01-01T00:00:00Z",
            "totalCandidates": 1,
            "candidates": [{ "id": "lust-1", "power": "lust", "title": "Initial Flame", "svgPathD": "M0 0", "totalScore100": 80.0, "rankWithinPower": 1 }],
            "mikeWorkingSelection": { "lust": "lust-1" },
            "rankedSets": []
        }),
    )
    .unwrap();
    let wr_path = data_dir.join("audience/role-writers-room-32.json");
    lablife_labd::config::write_json_atomic(
        &wr_path,
        &json!({ "generatedAt": "2026-01-01T00:00:00Z", "cards": [], "priorClinicCards": [] }),
    )
    .unwrap();
    // Seed lower-priority pool in `audience_dir` (not yet in `data_dir/audience`)
    let low_pool_path = lower_aud.join("human-role-calibration-pool.json");
    lablife_labd::config::write_json_atomic(
        &low_pool_path,
        &json!({ "version": 1, "roles": [{ "roleKey": "low-1" }] }),
    )
    .unwrap();

    // Seed mp-sweep.sqlite with publishSeq = 1 and surrogate models
    let db_path = data_dir.join("mp-sweep.sqlite");
    let fp = build_feature_plan_spec(
        &FeaturePlanDomains::default(),
        TargetRangeConfig {
            min: 14,
            max: 18,
            coarse_step: 1,
        },
    );
    let dim = fp.dim;
    let fp_json = serde_json::to_string(&fp).unwrap();
    let make_surrogates = |p95_val: f64| -> Vec<SqliteSurrogateRow> {
        let mut out = Vec::new();
        for p in [2i32, 3, 4, 5] {
            for (mi, &name) in METRIC_NAMES.iter().enumerate() {
                let val = if mi == MetricId::P95.index() {
                    p95_val
                } else {
                    METRIC_DEFAULTS[mi]
                };
                let mut beta = vec![0.0; dim];
                beta[0] = val;
                let cov = vec![0.0; dim * dim];
                out.push(SqliteSurrogateRow {
                    players: p,
                    metric: name.to_owned(),
                    dim: dim as i32,
                    n_obs: 20,
                    tau2: 0.01,
                    grand_mean: val,
                    beta_f32: pack_beta_f32(&beta),
                    cov_upper_f32: Some(pack_cov_upper_f32(&cov, dim)),
                });
            }
        }
        out
    };
    let base_axes = lablife_audience::RulesetAxes {
        board: "open".to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        ..Default::default()
    };
    let mat_key = format_opt_config_key(&base_axes);
    let mut synth_axes = base_axes.clone();
    synth_axes.board = "pm18".to_owned();
    let synth_key = format_opt_config_key(&synth_axes);

    let make_row = |label: &str| {
        SqliteConfigRow {
        key: mat_key.clone(),
        id: "cfg-1".to_owned(),
        label: label.to_owned(),
        board: "open".to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        target_seg: "opt".to_owned(),
        source: "measured",
        coherent: 1,
        ok_all: 1,
        joint_pareto_std: 1,
        avg_n: 32,
        eb246: 82.0,
        eb5: 84.0,
        raw_ai: 84.0,
        coalition: 7.6,
        joint_score: 85.0,
        joint_score_5p: 85.0,
        loss_pct: 8.0,
        ded: 0.1,
        teach_min: 5.0,
        acq_score: 0.5,
        tags_json: "[]".to_owned(),
        axes_json: serde_json::to_string(&base_axes).unwrap(),
        ai_json: json!({ "eb5": 84.0, "avgN": 32.0, "turns": 38.0, "p95": 58.0 }).to_string(),
        audience_summary_json: json!({ "coalition": 7.6, "cqrBgg": 7.6, "cqr80": [7.3, 7.9], "cqr90": [7.2, 8.0], "probBgg750": 0.65, "probBgg785": 0.25, "bggNorm100": 92.0 }).to_string(),
        bayes_json: json!({ "source": "measured" }).to_string(),
        detail_json: json!({ "key": mat_key, "cells": [] }).to_string(),
    }
    };

    let mut writer = SweepSqliteWriter::open(&db_path).await.unwrap();
    writer
        .publish_snapshot(
            &[
                ("featurePlanJson", fp_json.clone()),
                ("model", "v1".to_owned()),
            ],
            &[make_row("Config V1")],
            &make_surrogates(55.0),
            &[],
            false,
        )
        .await
        .unwrap();

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = LabdConfig {
        data_dir: data_dir.clone(),
        audience_dir: lower_aud.clone(),
        solo_dir: data_dir.clone(),
        repo_root,
        static_dir: None,
        solo_cosmo_host: None,
    };
    let state = LabdState::init(cfg).await.unwrap();
    let app = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let base = format!("http://{addr}");
    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    // Warm caches with V1 reads (twice each to exercise warm hit path)
    for _ in 0..2 {
        let icons: Value = client
            .get(format!("{base}/api/icons/candidates/lust"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(icons["candidates"][0]["title"], "Initial Flame");
        let roles: Value = client
            .get(format!("{base}/api/roles/studio"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(roles["writersRoom"]["generatedAt"], "2026-01-01T00:00:00Z");
        let rater: Value = client
            .get(format!("{base}/api/roles/rater"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(rater["pool"]["roles"][0]["roleKey"], "low-1");
        let rules: Value = client
            .get(format!("{base}/api/rules"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(rules["records"][0]["label"], "Config V1");
        let tuner: Value = client
            .post(format!("{base}/api/rules/tuner"))
            .json(&json!({ "focusKeys": [synth_key] }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(
            (tuner["details"][&synth_key]["cells"][0]["p95"]
                .as_f64()
                .unwrap()
                - 55.0)
                .abs()
                < 1e-3
        );
    }

    // 1. Atomic JSON overwrites + higher-priority candidate appearing must invalidate immediately
    lablife_labd::config::write_json_atomic(
        &icon_path,
        &json!({
            "generatedAt": "2026-12-27T12:00:00Z",
            "totalCandidates": 1,
            "candidates": [{ "id": "lust-1", "power": "lust", "title": "Updated Ember", "svgPathD": "M1 1", "totalScore100": 90.0, "rankWithinPower": 1 }],
            "mikeWorkingSelection": { "lust": "lust-1" },
            "rankedSets": []
        }),
    )
    .unwrap();
    lablife_labd::config::write_json_atomic(
        &wr_path,
        &json!({ "generatedAt": "2026-12-27T12:00:00Z", "cards": [], "priorClinicCards": [] }),
    )
    .unwrap();
    lablife_labd::config::write_json_atomic(
        &data_dir.join("audience/human-role-calibration-pool.json"),
        &json!({ "version": 2, "roles": [{ "roleKey": "high-priority-1" }] }),
    )
    .unwrap();

    // 2. Increment publishSeq in SQLite (same inode, WAL write) -> invalidates RulesSnapshot + Surrogate
    writer
        .publish_snapshot(
            &[
                ("featurePlanJson", fp_json.clone()),
                ("model", "v2".to_owned()),
            ],
            &[make_row("Config V2")],
            &make_surrogates(77.0),
            &[],
            false,
        )
        .await
        .unwrap();
    writer.close(true).await;

    let icons2: Value = client
        .get(format!("{base}/api/icons/candidates/lust"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(icons2["candidates"][0]["title"], "Updated Ember");
    let roles2: Value = client
        .get(format!("{base}/api/roles/studio"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(roles2["writersRoom"]["generatedAt"], "2026-12-27T12:00:00Z");
    let rater2: Value = client
        .get(format!("{base}/api/roles/rater"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rater2["pool"]["roles"][0]["roleKey"], "high-priority-1");
    let rules2: Value = client
        .get(format!("{base}/api/rules"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rules2["records"][0]["label"], "Config V2");
    let ov2: Value = client
        .get(format!("{base}/api/overview"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ov2["ruleset"]["candidates"][0]["label"], "Config V2");
    let tuner2: Value = client
        .post(format!("{base}/api/rules/tuner"))
        .json(&json!({ "focusKeys": [synth_key] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        (tuner2["details"][&synth_key]["cells"][0]["p95"]
            .as_f64()
            .unwrap()
            - 77.0)
            .abs()
            < 1e-3
    );

    // 3. Atomic SQLite file swap (new inode) -> PoolCache evicts old pool and serves new DB
    let swapped_tmp = data_dir.join("mp-sweep.sqlite.new");
    let mut swap_writer = SweepSqliteWriter::open(&swapped_tmp).await.unwrap();
    swap_writer
        .publish_snapshot(
            &[
                ("featurePlanJson", fp_json),
                ("model", "v3-swapped".to_owned()),
            ],
            &[make_row("Config Swapped")],
            &make_surrogates(63.0),
            &[],
            false,
        )
        .await
        .unwrap();
    swap_writer.close(true).await;
    let _ = std::fs::remove_file(data_dir.join("mp-sweep.sqlite-wal"));
    let _ = std::fs::remove_file(data_dir.join("mp-sweep.sqlite-shm"));
    std::fs::rename(&swapped_tmp, &db_path).unwrap();

    let rules3: Value = client
        .get(format!("{base}/api/rules"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rules3["records"][0]["label"], "Config Swapped");

    handle.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}

fn minimal_solo_cqr_calibration_fixture(schema_version: &str, point_bgg: f64) -> Value {
    json!({
        "schemaVersion": schema_version,
        "validationSummary": {
            "pollRecPlusSlices": { "sharedBoxes2PPlus": { "n": 100, "mae": 0.05, "spearmanRho": 0.80 } },
            "ratingAndSplitConformalSlices": {
                "sharedBoxes2PPlus": { "n": 100, "r2": 0.70, "mae": 0.25, "weightedCoverage80": 0.80, "weightedCoverage90": 0.90 }
            },
            "simplexViolations": 0
        },
        "empiricalDecision2BenchmarkAnchor": {
            "loocvMetrics": { "n": 20, "r2": 0.75, "mae": 0.20, "pearsonR": 0.85, "spearmanRho": 0.84 }
        },
        "hypeImmunityNegativeControlAudit": {
            "neutralStrip91CalibratedBgg": 6.30,
            "hypedStrip91CalibratedBgg": 6.32,
            "hypeInflationBggDelta": 0.02,
            "bothStrictlyBelowAllFinalists": true
        },
        "all23Phase2QuantV2": [{
            "configId": "cfg-1",
            "label": "v7-wake/champ",
            "archetype": "usurpers-wake",
            "wave2Enhanced": true,
            "poll": { "pBest": 0.25, "pRecPlus": 0.82 },
            "mechHealth": { "mechDeltaBgg": 0.12 },
            "soloCqrV2": { "pointBgg": point_bgg, "ci80": [point_bgg - 0.3, point_bgg + 0.3] }
        }],
        "finalistUnifiedSummary": []
    })
}

async fn seed_minimal_solo_db(db_path: &std::path::Path) {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(db_path)
                .create_if_missing(true),
        )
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
    sqlx::query(
        "INSERT INTO solo_runs VALUES ('r1', '2026-12-27T00:00:00Z', 'sha', 'host', 64, 'ok')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO solo_configs VALUES ('cfg-1', 'usurpers-wake', 'v7-wake/champ', 0, '{\"common\":{}}')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO solo_scores VALUES ('r1', 'cfg-1', 82.0, 80.0, 80.0, 80.0, 80.0, 80.0, 80.0, 1, 'ok')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO solo_evaluations VALUES ('r1', 'cfg-1', 'az', 64, 0.65, 30.0, 0.8, 0.01, 0.0, 0.0, 0.9, 0.4, 0.5, 0.3, 0.2, 0.05, 0.1, 2.0, 0.2, '{}', '[]', '[]', '{}')")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
}

#[tokio::test]
async fn corrupt_v3_solo_calibration_falls_back_to_v2_and_recovers_when_repaired() {
    use lablife_labd::cache::LabdCache;
    use lablife_labd::solo::overlay::load_solo_audience_overlay_cached;

    let tmp = make_tempdir("lablife-solo-fallback");
    let aud_dir = tmp.path().join("audience");
    std::fs::create_dir_all(&aud_dir).unwrap();
    seed_minimal_solo_db(&tmp.path().join("solo-v7-final.sqlite")).await;

    // Higher-priority v3 file is corrupt JSON; lower-priority v2 file is valid.
    let v3_path = aud_dir.join("solo-cqr-v3-calibration.json");
    let v2_path = aud_dir.join("solo-cqr-v2-calibration.json");
    std::fs::write(&v3_path, "{corrupt v3 calibration").unwrap();
    lablife_labd::config::write_json_atomic(
        &v2_path,
        &minimal_solo_cqr_calibration_fixture("solo-cqr-v2.0.0", 7.42),
    )
    .unwrap();

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = LabdConfig {
        data_dir: tmp.path().to_path_buf(),
        audience_dir: aud_dir.clone(),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: repo_root.clone(),
        static_dir: None,
        solo_cosmo_host: None,
    };

    // Direct cached helper falls through cleanly on cold + warm calls.
    let cache = LabdCache::new();
    for _ in 0..2 {
        let ov = load_solo_audience_overlay_cached(&cfg, &cache).await;
        assert_eq!(ov.study_label.as_deref(), Some("SoloCQR v2"));
        assert!(
            (ov.by_archetype["usurpers-wake"]["unifiedSoloBgg"]
                .as_f64()
                .unwrap()
                - 7.42)
                .abs()
                < 1e-6
        );
    }

    // End-to-end via HTTP GET /api/solo
    let state = LabdState::init(cfg).await.unwrap();
    let app = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let base = format!("http://{addr}");
    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    for _ in 0..2 {
        let resp: Value = client
            .get(format!("{base}/api/solo"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(resp["ready"], true);
        assert_eq!(resp["audienceStudyLabel"], "SoloCQR v2");
        assert!(
            (resp["audienceByArchetype"]["usurpers-wake"]["unifiedSoloBgg"]
                .as_f64()
                .unwrap()
                - 7.42)
                .abs()
                < 1e-6
        );
    }

    // Once v3 is atomically repaired, cache immediately invalidates and promotes to SoloCQR v3.
    lablife_labd::config::write_json_atomic(
        &v3_path,
        &minimal_solo_cqr_calibration_fixture("solo-cqr-v3.6.0", 7.91),
    )
    .unwrap();
    let repaired: Value = client
        .get(format!("{base}/api/solo"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(repaired["audienceStudyLabel"], "SoloCQR v3");
    assert!(
        (repaired["audienceByArchetype"]["usurpers-wake"]["unifiedSoloBgg"]
            .as_f64()
            .unwrap()
            - 7.91)
            .abs()
            < 1e-6
    );

    handle.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn rules_wire_models_tolerate_explicit_json_null_arrays_and_skip_corrupt_rows() {
    use lablife_labd::rules::model::{AudienceSummaryWire, JointConfigDetailRecord};
    use lablife_store::mp::{SqliteConfigRow, SweepSqliteWriter};

    // 1. Direct unit check on explicit JSON `null` arrays
    let aud: AudienceSummaryWire = serde_json::from_str(
        r#"{"coalition": 7.5, "frictions": null, "cohorts": null, "poll": null}"#,
    )
    .unwrap();
    assert_eq!(aud.coalition, Some(7.5));
    assert!(aud.frictions.is_empty() && aud.cohorts.is_empty() && aud.poll.is_empty());

    let det: JointConfigDetailRecord = serde_json::from_str(
        r#"{"key": "k1", "cells": null, "cohorts": null, "poll": null, "frictions": null}"#,
    )
    .unwrap();
    assert_eq!(det.key, "k1");
    assert!(
        det.cells.is_empty()
            && det.cohorts.is_empty()
            && det.poll.is_empty()
            && det.frictions.is_empty()
    );

    // 2. End-to-end SQLite + HTTP `/api/rules` + `/api/rules/details`
    let tmp = make_tempdir("lablife-null-arrays");

    let base_axes = lablife_audience::RulesetAxes {
        board: "open".to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        ..Default::default()
    };
    let good_key = lablife_lab::surrogate::format_opt_config_key(&base_axes);
    let make_base =
        |key: &str, axes_json: String, aud_json: String, det_json: String| SqliteConfigRow {
            key: key.to_owned(),
            id: key.to_owned(),
            label: format!("Row {key}"),
            board: "open".to_owned(),
            hazard_move: "ricochet".to_owned(),
            fresh_hex: "once-per-turn".to_owned(),
            goal_swap: "draw2-pick1".to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: "self-or-perim".to_owned(),
            luck: "draw2-keep3".to_owned(),
            philosophy_mode: "discard-blind-top".to_owned(),
            command: "hijack3".to_owned(),
            stealth_mode: "white-only".to_owned(),
            charm_mode: "flip-only".to_owned(),
            chapters_mode: "off".to_owned(),
            side_hustle_mode: "off".to_owned(),
            greed_reinvention: "off".to_owned(),
            target_seg: "opt".to_owned(),
            source: "measured",
            coherent: 1,
            ok_all: 1,
            joint_pareto_std: 1,
            avg_n: 24,
            eb246: 82.0,
            eb5: 82.0,
            raw_ai: 82.0,
            coalition: 7.6,
            joint_score: 84.0,
            joint_score_5p: 84.0,
            loss_pct: 8.0,
            ded: 0.1,
            teach_min: 5.0,
            acq_score: 0.5,
            tags_json: "null".to_owned(),
            axes_json,
            ai_json: json!({ "eb5": 82.0, "avgN": 24.0 }).to_string(),
            audience_summary_json: aud_json,
            bayes_json: json!({ "source": "measured" }).to_string(),
            detail_json: det_json,
        };

    let good_row = make_base(
        &good_key,
        serde_json::to_string(&base_axes).unwrap(),
        r#"{"coalition":7.6,"cqrBgg":7.6,"cqr80":[7.3,7.9],"cqr90":[7.2,8.0],"probBgg750":0.6,"probBgg785":0.2,"frictions":null,"cohorts":null,"poll":null}"#.to_owned(),
        r#"{"cells":null,"cohorts":null,"poll":null,"frictions":null}"#.to_owned(),
    );
    let corrupt_row = make_base(
        "corrupt-row-key",
        "{broken axes".to_owned(),
        "{}".to_owned(),
        "{broken detail".to_owned(),
    );

    let db_path = tmp.path().join("mp-sweep.sqlite");
    let mut writer = SweepSqliteWriter::open(&db_path).await.unwrap();
    writer
        .publish_snapshot(
            &[("model", "null-test".to_owned())],
            &[good_row, corrupt_row],
            &[],
            &[],
            false,
        )
        .await
        .unwrap();
    writer.close(true).await;

    let (base, handle) = spawn_test_server(tmp.path().to_path_buf()).await;
    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    let rules: Value = client
        .get(format!("{base}/api/rules"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let recs = rules["records"].as_array().unwrap();
    assert_eq!(
        recs.len(),
        1,
        "null-array row must survive while corrupt row is skipped"
    );
    assert_eq!(recs[0]["key"], good_key);
    assert_eq!(recs[0]["audience"]["frictions"], json!([]));
    assert_eq!(recs[0]["audience"]["cohorts"], json!([]));
    assert_eq!(recs[0]["audience"]["poll"], json!([]));

    let details: Value = client
        .post(format!("{base}/api/rules/details"))
        .json(&json!({ "keys": [good_key, "corrupt-row-key"] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(details[&good_key]["cells"], json!([]));
    assert_eq!(details[&good_key]["frictions"], json!([]));
    assert!(details.get("corrupt-row-key").is_none());

    handle.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn corrupt_priority_queue_preserves_backup_instead_of_silently_destroying_entries() {
    let tmp = make_tempdir("lablife-prio-corrupt");

    let prio_path = tmp.path().join("priority-requests.json");
    let corrupt_raw = "{truncated-priority-queue-payload";
    std::fs::write(&prio_path, corrupt_raw).unwrap();

    let (base, handle) = spawn_test_server(tmp.path().to_path_buf()).await;
    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    // GET /api/priority stays read-only and returns empty array without deleting the corrupt file
    let got: Value = client
        .get(format!("{base}/api/priority"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(got, json!([]));
    assert_eq!(std::fs::read_to_string(&prio_path).unwrap(), corrupt_raw);

    // POST /api/priority/batch preserves `.corrupt.bak` before writing the fresh queue
    let valid_item = json!({
        "axes": {
            "board": "pm18",
            "hazard_move": "ricochet",
            "fresh_hex": "once-per-turn",
            "goal_swap": "draw2-pick1",
            "sanctuary_slot": "none",
            "sanctuary_mode": "none",
            "luck": "draw2-keep3",
            "philosophy_mode": "discard-blind-top",
            "command": "hijack3",
            "stealth_mode": "white-only",
            "charm_mode": "flip-only",
            "chapters_mode": "off",
            "side_hustle_mode": "off",
            "greed_reinvention": "on",
            "rules_weight": 5
        },
        "players": 4,
        "target": 18,
        "minGames": 16
    });
    let res = client
        .post(format!("{base}/api/priority/batch"))
        .json(&json!([valid_item]))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::OK);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["addedCount"], 1);
    assert_eq!(body["pendingCount"], 1);

    let find_corrupt_backups = || -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = std::fs::read_dir(&tmp)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name().and_then(|s| s.to_str()).is_some_and(|n| {
                    n.starts_with("priority-requests.json.corrupt.")
                        && std::path::Path::new(n)
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("bak"))
                })
            })
            .collect();
        out.sort();
        out
    };

    let backups_after_first = find_corrupt_backups();
    assert_eq!(
        backups_after_first.len(),
        1,
        "corrupt priority queue must be preserved to timestamped .corrupt.<ms>.bak"
    );
    assert_eq!(
        std::fs::read_to_string(&backups_after_first[0]).unwrap(),
        corrupt_raw
    );

    // Second corruption with invalid UTF-8 bytes must succeed without 500 AND preserve BOTH backups
    let non_utf8_bytes: &[u8] = &[0xFF, 0xFE, 0x00, 0x7B, 0x80, 0x99];
    std::fs::write(&prio_path, non_utf8_bytes).unwrap();
    let got_non_utf8: Value = client
        .get(format!("{base}/api/priority"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(got_non_utf8, json!([]));
    assert_eq!(std::fs::read(&prio_path).unwrap(), non_utf8_bytes);

    let res_non_utf8 = client
        .post(format!("{base}/api/priority/batch"))
        .json(&json!([valid_item]))
        .send()
        .await
        .unwrap();
    assert_eq!(res_non_utf8.status(), reqwest::StatusCode::OK);
    let backups_after_second = find_corrupt_backups();
    assert_eq!(
        backups_after_second.len(),
        2,
        "second corruption must create a new non-overwriting .corrupt.<ms>.bak sibling"
    );
    let second_backup = backups_after_second
        .iter()
        .find(|p| *p != &backups_after_first[0])
        .unwrap();
    assert_eq!(
        std::fs::read(&backups_after_first[0]).unwrap(),
        corrupt_raw.as_bytes()
    );
    assert_eq!(std::fs::read(second_backup).unwrap(), non_utf8_bytes);

    let after: Value = client
        .get(format!("{base}/api/priority"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(after.as_array().unwrap().len(), 1);

    handle.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn labd_handles_concurrent_cold_cache_requests_and_wal_truncation_invalidation() {
    use lablife_store::mp::{SqliteConfigRow, SweepSqliteWriter};

    let tmp = make_tempdir("lablife-wal-cold");
    std::fs::create_dir_all(tmp.path().join("audience")).unwrap();
    seed_minimal_solo_db(&tmp.path().join("solo-v7-final.sqlite")).await;
    lablife_labd::config::write_json_atomic(
        &tmp.path().join("audience/icon-permutation-study.json"),
        &json!({
            "generatedAt": "2026-12-27T00:00:00Z",
            "totalCandidates": 1,
            "candidates": [{ "id": "lust-1", "power": "lust", "title": "Cold Flame", "svgPathD": "M0 0", "totalScore100": 80.0, "rankWithinPower": 1 }],
            "mikeWorkingSelection": { "lust": "lust-1" },
            "rankedSets": []
        }),
    )
    .unwrap();

    let base_axes = lablife_audience::RulesetAxes {
        board: "open".to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        ..Default::default()
    };
    let key = lablife_lab::surrogate::format_opt_config_key(&base_axes);
    let make_row = |label: &str| {
        SqliteConfigRow {
        key: key.clone(),
        id: "c1".to_owned(),
        label: label.to_owned(),
        board: "open".to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        target_seg: "opt".to_owned(),
        source: "measured",
        coherent: 1,
        ok_all: 1,
        joint_pareto_std: 1,
        avg_n: 20,
        eb246: 80.0,
        eb5: 80.0,
        raw_ai: 80.0,
        coalition: 7.5,
        joint_score: 80.0,
        joint_score_5p: 80.0,
        loss_pct: 9.0,
        ded: 0.1,
        teach_min: 5.0,
        acq_score: 0.5,
        tags_json: "[]".to_owned(),
        axes_json: serde_json::to_string(&base_axes).unwrap(),
        ai_json: json!({ "eb5": 80.0, "avgN": 20.0 }).to_string(),
        audience_summary_json: json!({ "coalition": 7.5, "cqrBgg": 7.5, "cqr80": [7.2, 7.8], "cqr90": [7.1, 7.9], "probBgg750": 0.5, "probBgg785": 0.2 }).to_string(),
        bayes_json: json!({ "source": "measured" }).to_string(),
        detail_json: json!({ "key": key, "cells": [] }).to_string(),
    }
    };

    let db_path = tmp.path().join("mp-sweep.sqlite");
    let mut writer = SweepSqliteWriter::open(&db_path).await.unwrap();
    writer
        .publish_snapshot(
            &[("model", "m1".to_owned())],
            &[make_row("Cold V1")],
            &[],
            &[],
            false,
        )
        .await
        .unwrap();

    let (base, handle) = spawn_test_server(tmp.path().to_path_buf()).await;
    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    // Concurrent cold-cache fan-out via tokio::join!
    let (r1, r2, ov, icons, solo, manifest) = tokio::join!(
        client.get(format!("{base}/api/rules")).send(),
        client.get(format!("{base}/api/rules")).send(),
        client.get(format!("{base}/api/overview")).send(),
        client
            .get(format!("{base}/api/icons/candidates/lust"))
            .send(),
        client.get(format!("{base}/api/solo")).send(),
        client.get(format!("{base}/api/manifest")).send(),
    );
    let r1_j: Value = r1.unwrap().json().await.unwrap();
    let r2_j: Value = r2.unwrap().json().await.unwrap();
    let ov_j: Value = ov.unwrap().json().await.unwrap();
    let icons_j: Value = icons.unwrap().json().await.unwrap();
    let solo_j: Value = solo.unwrap().json().await.unwrap();
    let manifest_j: Value = manifest.unwrap().json().await.unwrap();
    assert_eq!(r1_j["records"][0]["label"], "Cold V1");
    assert_eq!(r2_j["records"][0]["label"], "Cold V1");
    assert_eq!(ov_j["ruleset"]["candidates"][0]["label"], "Cold V1");
    assert_eq!(icons_j["candidates"][0]["title"], "Cold Flame");
    assert_eq!(solo_j["ready"], true);
    assert!(manifest_j["fingerprint"].is_string());

    // Write V2 + explicit WAL checkpoint truncation -> invalidates cached RulesSnapshot
    writer
        .publish_snapshot(
            &[("model", "m2".to_owned())],
            &[make_row("Checkpointed V2")],
            &[],
            &[],
            true,
        )
        .await
        .unwrap();
    writer.close(true).await;

    let r_v2: Value = client
        .get(format!("{base}/api/rules"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r_v2["records"][0]["label"], "Checkpointed V2");

    // Atomic file replacement (new inode, no WAL file) -> evicts PoolCache and serves V3
    let swap_path = tmp.path().join("mp-sweep.sqlite.replacement");
    let mut w3 = SweepSqliteWriter::open(&swap_path).await.unwrap();
    w3.publish_snapshot(
        &[("model", "m3".to_owned())],
        &[make_row("Replaced V3")],
        &[],
        &[],
        true,
    )
    .await
    .unwrap();
    w3.close(true).await;
    let _ = std::fs::remove_file(tmp.path().join("mp-sweep.sqlite-wal"));
    let _ = std::fs::remove_file(tmp.path().join("mp-sweep.sqlite-shm"));
    std::fs::rename(&swap_path, &db_path).unwrap();

    let r_v3: Value = client
        .get(format!("{base}/api/rules"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r_v3["records"][0]["label"], "Replaced V3");

    handle.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn labd_http_error_paths_and_anti_clobber_table() {
    use reqwest::{Method, StatusCode};

    let tmp = make_tempdir("lablife-http-errors");
    std::fs::create_dir_all(tmp.path().join("audience")).unwrap();
    std::fs::create_dir_all(tmp.path().join("pages")).unwrap();
    // Place a secret file outside `pages/` to verify `..%2Fsecret` path traversal is blocked
    std::fs::write(
        tmp.path().join("secret.json"),
        r#"{"secret":"do-not-leak"}"#,
    )
    .unwrap();

    let (base, handle) = spawn_test_server(tmp.path().to_path_buf()).await;
    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    // Table-driven negative HTTP status assertions
    let cases: &[(&str, Method, &str, Option<&str>, StatusCode)] = &[
        (
            "unknown api route",
            Method::GET,
            "/api/nope",
            None,
            StatusCode::NOT_FOUND,
        ),
        (
            "cancel unknown job",
            Method::POST,
            "/api/roles/jobs/no-such-job/cancel",
            None,
            StatusCode::NOT_FOUND,
        ),
        (
            "rater missing raterName",
            Method::POST,
            "/api/roles/rater",
            Some(r#"{"roleKey":"k","cardId":"base-001","flatName":"x","rating1To5":4}"#),
            StatusCode::BAD_REQUEST,
        ),
        (
            "rater rating 0",
            Method::POST,
            "/api/roles/rater",
            Some(
                r#"{"raterName":"Mike","roleKey":"k","cardId":"base-001","flatName":"x","rating1To5":0}"#,
            ),
            StatusCode::BAD_REQUEST,
        ),
        (
            "rater rating 6",
            Method::POST,
            "/api/roles/rater",
            Some(
                r#"{"raterName":"Mike","roleKey":"k","cardId":"base-001","flatName":"x","rating1To5":6}"#,
            ),
            StatusCode::BAD_REQUEST,
        ),
        (
            "rater delete missing roleKey",
            Method::DELETE,
            "/api/roles/rater",
            Some(r#"{"raterName":"Mike"}"#),
            StatusCode::BAD_REQUEST,
        ),
        (
            "browser-state non-object",
            Method::POST,
            "/api/roles/browser-state",
            Some("[]"),
            StatusCode::BAD_REQUEST,
        ),
        (
            "priority batch empty",
            Method::POST,
            "/api/priority/batch",
            Some("[]"),
            StatusCode::BAD_REQUEST,
        ),
        (
            "priority batch wrong type",
            Method::POST,
            "/api/priority/batch",
            Some("{}"),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            "priority batch missing axes",
            Method::POST,
            "/api/priority/batch",
            Some(r#"[{"players":4,"target":18}]"#),
            StatusCode::BAD_REQUEST,
        ),
        (
            "rules details missing keys field",
            Method::POST,
            "/api/rules/details",
            Some("{}"),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            "rules details malformed json",
            Method::POST,
            "/api/rules/details",
            Some("{bad"),
            StatusCode::BAD_REQUEST,
        ),
        (
            "rules tuner missing focusKeys",
            Method::POST,
            "/api/rules/tuner",
            Some("{}"),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            "rules tuner malformed json",
            Method::POST,
            "/api/rules/tuner",
            Some("{bad"),
            StatusCode::BAD_REQUEST,
        ),
    ];

    for (name, method, path, body, expected) in cases {
        let mut req = client.request(method.clone(), format!("{base}{path}"));
        if let Some(raw) = body {
            req = req
                .header("content-type", "application/json")
                .body((*raw).to_owned());
        }
        let resp = req.send().await.unwrap();
        assert_eq!(
            resp.status(),
            *expected,
            "case `{name}` ({method} {path}) expected {expected}, got {}",
            resp.status()
        );
    }

    // Browser-state anti-empty + anti-clobber protection
    let empty_bs: Value = client
        .post(format!("{base}/api/roles/browser-state"))
        .json(&json!({ "chosenOption": {}, "chosenFlatName": {}, "customPrint": {}, "queuedMap": {} }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(empty_bs["skippedEmpty"], true);

    let full_choices: serde_json::Map<String, Value> = (1..=10)
        .map(|i| (format!("base-{i:03}"), json!(2)))
        .collect();
    let saved_bs: Value = client
        .post(format!("{base}/api/roles/browser-state"))
        .json(&json!({ "chosenOption": full_choices }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(saved_bs["ok"], true);
    assert!(saved_bs.get("skippedClobber").is_none());

    let clobber_bs: Value = client
        .post(format!("{base}/api/roles/browser-state"))
        .json(&json!({ "chosenOption": { "base-001": 1, "base-002": 1 } }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(clobber_bs["skippedClobber"], true);
    let persisted_bs: Value = serde_json::from_str(
        &std::fs::read_to_string(tmp.path().join("audience/user-role-selections-live.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(persisted_bs["chosenOption"].as_object().unwrap().len(), 10);

    // Path traversal `/api/pages/..%2Fsecret` must return null spec (never leak `secret.json`)
    let trav: Value = client
        .get(format!("{base}/api/pages/..%2Fsecret"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(trav["spec"], Value::Null);

    // Nonexistent icon power & nonexistent solo dataset degrade cleanly without 500
    let no_icon: Value = client
        .get(format!("{base}/api/icons/candidates/nonexistent"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(no_icon["power"], "nonexistent");
    assert_eq!(no_icon["candidates"], json!([]));

    let no_solo: Value = client
        .get(format!("{base}/api/solo?dataset=nonexistent"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(no_solo["ready"], false);
    assert_eq!(no_solo["configs"], json!([]));

    handle.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[cfg(unix)]
#[tokio::test]
async fn role_job_manager_fault_injection_timeout_garbage_stdout_dedupe_and_corrupt_db_row() {
    use lablife_labd::LabdError;
    use lablife_labd::jobs::{JOBS_SQLITE_FILENAME, RoleJobManager};
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    let tmp = make_tempdir("lablife-jobs-faults");
    let fake_dir = tmp.path().join("target/release");
    std::fs::create_dir_all(&fake_dir).unwrap();

    // Pre-seed SQLite with 1 valid row and 1 row with corrupt `payload_json`
    let db_path = tmp.path().join(JOBS_SQLITE_FILENAME);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&db_path)
                .create_if_missing(true),
        )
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
         VALUES ('corrupt-payload-row', 'evaluate_custom_role', 'succeeded', 0, '{corrupt', '2026-12-27T00:00:00Z', '2026-12-27T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO jobs (id, kind, status, priority, payload_json, created_at, updated_at)
         VALUES ('valid-history-row', 'evaluate_custom_role', 'succeeded', 0, '{\"cardId\":\"base-001\",\"customText\":\"ok\"}', '2026-12-27T00:00:01Z', '2026-12-27T00:00:01Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    // Multi-behavior fake `lablife-jury` script driven by `--text=<mode>` or `gen-roles`
    let fake_bin = fake_dir.join("lablife-jury");
    let script = r#"#!/bin/sh
if [ "$1" = "gen-roles" ]; then
  STATUS_FILE=""
  while [ $# -gt 0 ]; do
    if [ "$1" = "--status" ]; then STATUS_FILE="$2"; shift 2; continue; fi
    shift
  done
  if [ -n "$STATUS_FILE" ]; then
    printf '{"stage":"writing","done":1,"total":1}\n' > "$STATUS_FILE"
  fi
  sleep 0.5
  printf '{"generated":2}\n'
  exit 0
fi
for arg in "$@"; do
  case "$arg" in
    --text=hang-timeout) exec sleep 30 ;;
    --text=quick-ok) printf '{"ok":true,"score":91}\n'; exit 0 ;;
    --text=empty-stdout) exit 0 ;;
    --text=garbage-stdout) printf 'non-json diagnostic noise\n'; exit 0 ;;
    --text=truncated-json) printf '{"score":91'; exit 0 ;;
    --text=cancel-race) exec sleep 10 ;;
  esac
done
printf '{"ok":true}\n'
"#;
    std::fs::write(&fake_bin, script).unwrap();
    std::fs::set_permissions(&fake_bin, std::fs::Permissions::from_mode(0o755)).unwrap();

    let cfg = LabdConfig {
        data_dir: tmp.path().to_path_buf(),
        audience_dir: tmp.path().join("audience"),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let mgr = RoleJobManager::open_with_timeout(cfg, Duration::from_millis(950))
        .await
        .unwrap();

    // 1. Corrupt `payload_json` DB row is tolerated while valid history rows survive
    let initial = mgr.list_snapshot(20).await.unwrap();
    let init_jobs = initial["jobs"].as_array().unwrap();
    assert!(init_jobs.iter().any(|j| j["id"] == "valid-history-row"));
    assert!(!init_jobs.iter().any(|j| j["id"] == "corrupt-payload-row"));

    // 2. Unknown job ID cancellation returns 404 NotFound
    let not_found = mgr.cancel_job("missing-job-404").await;
    assert!(matches!(not_found, Err(LabdError::NotFound(_))));

    // 3. Timeout kills hung child, refreshes heartbeat while running, and releases `exec_lock`
    //    so a queued follow-up job runs immediately and succeeds.
    let initial_hb = initial["worker"]["heartbeatAt"]
        .as_str()
        .unwrap()
        .to_owned();
    let j_hang = mgr
        .enqueue_eval(&json!({ "cardId": "base-001", "customText": "hang-timeout" }))
        .await
        .unwrap();
    let hang_id = j_hang["job"]["id"].as_str().unwrap().to_owned();
    let j_next = mgr
        .enqueue_eval(&json!({ "cardId": "base-002", "customText": "quick-ok" }))
        .await
        .unwrap();
    let next_id = j_next["job"]["id"].as_str().unwrap().to_owned();

    let mut saw_refreshed_hb = false;
    let mut hang_done = None;
    let mut next_done = None;
    for _ in 0..100 {
        let s = mgr.list_snapshot(20).await.unwrap();
        if s["worker"]["currentJobId"].as_str() == Some(hang_id.as_str())
            && s["worker"]["heartbeatAt"].as_str() > Some(initial_hb.as_str())
        {
            saw_refreshed_hb = true;
        }
        let arr = s["jobs"].as_array().unwrap();
        if let Some(j) = arr.iter().find(|j| j["id"] == hang_id)
            && matches!(j["status"].as_str(), Some("failed" | "succeeded"))
        {
            hang_done = Some(j.clone());
        }
        if let Some(j) = arr.iter().find(|j| j["id"] == next_id)
            && matches!(j["status"].as_str(), Some("failed" | "succeeded"))
        {
            next_done = Some(j.clone());
        }
        if hang_done.is_some() && next_done.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        saw_refreshed_hb,
        "heartbeat must refresh during active subprocess"
    );
    let hang_job = hang_done.expect("hung job must finish on timeout");
    assert_eq!(hang_job["status"], "failed");
    assert!(hang_job["error"].as_str().unwrap().contains("timed out"));
    let next_job = next_done.expect("queued job must run after timeout releases exec_lock");
    assert_eq!(next_job["status"], "succeeded");
    assert_eq!(next_job["result"]["score"], 91);

    // 4. Exit-0 empty, garbage, and truncated JSON stdout all fail cleanly (never invent `{}`)
    let mut bad_ids = Vec::new();
    for (idx, text) in [
        (3, "empty-stdout"),
        (4, "garbage-stdout"),
        (5, "truncated-json"),
    ] {
        let r = mgr
            .enqueue_eval(&json!({ "cardId": format!("base-{idx:03}"), "customText": text }))
            .await
            .unwrap();
        bad_ids.push(r["job"]["id"].as_str().unwrap().to_owned());
    }
    for bad_id in &bad_ids {
        let mut finished = None;
        for _ in 0..80 {
            let s = mgr.list_snapshot(30).await.unwrap();
            if let Some(j) = s["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|j| j["id"] == *bad_id)
                && matches!(j["status"].as_str(), Some("failed" | "succeeded"))
            {
                finished = Some(j.clone());
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let job = finished.expect("exit-0 malformed stdout job must finalize");
        assert_eq!(
            job["status"], "failed",
            "malformed exit-0 job must fail: {job}"
        );
        assert!(job["result"].is_null());
        assert!(job["error"].as_str().is_some_and(|e| !e.is_empty()));
    }

    // 5. Generate job polls progress off blocking threads and succeeds cleanly
    let gen_enq = mgr
        .enqueue_generate(&json!({ "cardIds": ["base-010"], "ideasPerCard": 2 }))
        .await
        .unwrap();
    let gen_id = gen_enq["job"]["id"].as_str().unwrap().to_owned();
    let mut gen_final = None;
    for _ in 0..80 {
        let s = mgr.list_snapshot(30).await.unwrap();
        if let Some(j) = s["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|j| j["id"] == gen_id)
            && matches!(j["status"].as_str(), Some("failed" | "succeeded"))
        {
            gen_final = Some(j.clone());
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let gen_job = gen_final.expect("gen-roles job must complete");
    assert_eq!(gen_job["status"], "succeeded");
    assert_eq!(gen_job["result"]["generated"], 2);

    // 6. Deduplication (`deduplicated: true`) + concurrent cancel-vs-enqueue race safety
    let race_payload = json!({ "cardId": "base-020", "customText": "cancel-race" });
    let r_first = mgr.enqueue_eval(&race_payload).await.unwrap();
    assert_eq!(r_first["deduplicated"], false);
    let first_id = r_first["job"]["id"].as_str().unwrap().to_owned();

    let r_dup = mgr
        .enqueue_eval(&json!({ "cardId": "base-020", "customText": "CANCEL-RACE" }))
        .await
        .unwrap();
    assert_eq!(r_dup["deduplicated"], true);
    assert_eq!(r_dup["job"]["id"], first_id);

    let (cancel_res, enq_race_res) =
        tokio::join!(mgr.cancel_job(&first_id), mgr.enqueue_eval(&race_payload),);
    let cancelled = cancel_res.unwrap();
    assert_eq!(cancelled["status"], "cancelled");
    let raced = enq_race_res.unwrap();
    if let Some(rid) = raced["job"]["id"].as_str() {
        let _ = mgr.cancel_job(rid).await;
    }

    // Ensure worker heartbeat clears cleanly after cancellation
    let mut cleared = false;
    for _ in 0..60 {
        let s = mgr.list_snapshot(30).await.unwrap();
        if s["worker"]["currentJobId"].is_null() {
            cleared = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(cleared, "worker heartbeat did not clear after cancel race");

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn corrupt_ratings_and_browser_state_refuse_writes_and_preserve_live_and_backup_files() {
    let tmp = make_tempdir("lablife-corrupt-stores");
    let aud_dir = tmp.path().join("audience");
    std::fs::create_dir_all(&aud_dir).unwrap();

    // 1. Seed corrupt live human-role-ratings.json alongside valid human-role-ratings.bak.json
    let ratings_live = aud_dir.join("human-role-ratings.json");
    let ratings_bak = aud_dir.join("human-role-ratings.bak.json");
    let corrupt_ratings_bytes: &[u8] =
        b"{\"version\":1,\"ratings\":[{\"raterName\":\"Mike\",TRUNCATED";
    let valid_ratings_bak_bytes = serde_json::to_vec(&json!({
        "version": 1,
        "updatedAt": "2026-12-27T00:00:00Z",
        "ratings": [{
            "raterName": "Mike",
            "raterSlug": "mike",
            "roleKey": "base-001::a trapped solipsist",
            "cardId": "base-001",
            "flatName": "a trapped solipsist",
            "rating1To5": 5,
            "ratedAt": "2026-12-27T00:00:00Z"
        }]
    }))
    .unwrap();
    std::fs::write(&ratings_live, corrupt_ratings_bytes).unwrap();
    std::fs::write(&ratings_bak, &valid_ratings_bak_bytes).unwrap();

    // 2. Seed corrupt live user-role-selections-live.json alongside valid .bak.json
    let bs_live = aud_dir.join("user-role-selections-live.json");
    let bs_bak = aud_dir.join("user-role-selections-live.bak.json");
    let corrupt_bs_bytes: &[u8] = &[0xFF, 0xFE, b'{', b'"', b'c'];
    let valid_bs_bak_bytes = serde_json::to_vec(&json!({
        "savedAt": "2026-12-27T00:00:00Z",
        "chosenOption": {
            "base-001": 1, "base-002": 2, "base-003": 1,
            "base-004": 2, "base-005": 1, "base-006": 2,
            "base-007": 1, "base-008": 2
        }
    }))
    .unwrap();
    std::fs::write(&bs_live, corrupt_bs_bytes).unwrap();
    std::fs::write(&bs_bak, &valid_bs_bak_bytes).unwrap();

    let (base, handle) = spawn_test_server(tmp.path().to_path_buf()).await;
    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    // Read-only GET /api/roles/rater stays safe and leaves disk untouched
    let get_rater = client
        .get(format!("{base}/api/roles/rater"))
        .send()
        .await
        .unwrap();
    assert_eq!(get_rater.status(), reqwest::StatusCode::OK);
    let rater_body: Value = get_rater.json().await.unwrap();
    assert_eq!(rater_body["store"]["ratings"], json!([]));
    assert_eq!(std::fs::read(&ratings_live).unwrap(), corrupt_ratings_bytes);
    assert_eq!(
        std::fs::read(&ratings_bak).unwrap(),
        valid_ratings_bak_bytes
    );

    // POST /api/roles/rater MUST refuse write (409) and keep BOTH live + .bak.json byte-identical
    let post_rater = client
        .post(format!("{base}/api/roles/rater"))
        .json(&json!({
            "raterName": "Mike",
            "roleKey": "base-002::a calm judge",
            "cardId": "base-002",
            "flatName": "a calm judge",
            "rating1To5": 4
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(post_rater.status(), reqwest::StatusCode::CONFLICT);
    assert_eq!(std::fs::read(&ratings_live).unwrap(), corrupt_ratings_bytes);
    assert_eq!(
        std::fs::read(&ratings_bak).unwrap(),
        valid_ratings_bak_bytes
    );

    // DELETE /api/roles/rater MUST refuse write (409) and keep BOTH live + .bak.json byte-identical
    let del_rater = client
        .delete(format!("{base}/api/roles/rater"))
        .json(&json!({
            "raterName": "Mike",
            "roleKey": "base-001::a trapped solipsist"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(del_rater.status(), reqwest::StatusCode::CONFLICT);
    assert_eq!(std::fs::read(&ratings_live).unwrap(), corrupt_ratings_bytes);
    assert_eq!(
        std::fs::read(&ratings_bak).unwrap(),
        valid_ratings_bak_bytes
    );

    // POST /api/roles/browser-state MUST refuse write (409) and keep BOTH live + .bak.json byte-identical
    let post_bs = client
        .post(format!("{base}/api/roles/browser-state"))
        .json(&json!({
            "chosenOption": { "base-001": 1 }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(post_bs.status(), reqwest::StatusCode::CONFLICT);
    assert_eq!(std::fs::read(&bs_live).unwrap(), corrupt_bs_bytes);
    assert_eq!(std::fs::read(&bs_bak).unwrap(), valid_bs_bak_bytes);

    handle.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn stat_file_cache_negative_caches_corrupt_files_and_invalidates_on_repair_or_new_candidate()
{
    use lablife_labd::cache::{StatFileCache, read_json_value_blocking};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let tmp = make_tempdir("lablife-neg-cache");

    // 1. `get_or_load_candidates`: all-corrupt negative cache + repair + new candidate invalidation
    let c1 = tmp.path().join("cand-1.json");
    let c2 = tmp.path().join("cand-2.json");
    std::fs::write(&c1, "{corrupt-1").unwrap();
    let candidates = vec![("drop", c1.clone()), ("sims-worktree", c2.clone())];

    let cache = StatFileCache::<Value>::new();
    let parse_calls = Arc::new(AtomicUsize::new(0));
    let make_parser = || {
        let counter = Arc::clone(&parse_calls);
        move |p: &std::path::Path| {
            counter.fetch_add(1, Ordering::SeqCst);
            read_json_value_blocking(p)
        }
    };

    assert!(
        cache
            .get_or_load_candidates("neg-key", &candidates, make_parser())
            .await
            .is_none()
    );
    assert_eq!(parse_calls.load(Ordering::SeqCst), 1);

    // Repeated calls with unchanged corrupt stamp hit negative cache (ZERO additional parser runs)
    for _ in 0..4 {
        assert!(
            cache
                .get_or_load_candidates("neg-key", &candidates, make_parser())
                .await
                .is_none()
        );
    }
    assert_eq!(parse_calls.load(Ordering::SeqCst), 1);

    // A new lower-priority valid candidate appears -> immediately invalidates negative cache
    lablife_labd::config::write_json_atomic(&c2, &json!({ "ok": "from-c2" })).unwrap();
    let (v_c2, src_c2, _) = cache
        .get_or_load_candidates("neg-key", &candidates, make_parser())
        .await
        .expect("new valid candidate must invalidate negative cache");
    assert_eq!(v_c2["ok"], "from-c2");
    assert_eq!(src_c2, "sims-worktree");
    assert_eq!(parse_calls.load(Ordering::SeqCst), 3); // tried c1 (corrupt) + c2 (valid)

    // Make c2 corrupt too so ALL candidates are corrupt again
    lablife_labd::config::write_json_atomic(&c2, &json!({})).unwrap();
    std::fs::write(&c2, "{corrupt-2").unwrap();
    assert!(
        cache
            .get_or_load_candidates("neg-key", &candidates, make_parser())
            .await
            .is_none()
    );
    let calls_all_corrupt = parse_calls.load(Ordering::SeqCst);
    assert!(
        cache
            .get_or_load_candidates("neg-key", &candidates, make_parser())
            .await
            .is_none()
    );
    assert_eq!(
        parse_calls.load(Ordering::SeqCst),
        calls_all_corrupt,
        "all-corrupt multi-candidate set must stay negative-cached"
    );

    // Repair c1 atomically -> immediately invalidates negative cache and loads repaired value
    lablife_labd::config::write_json_atomic(&c1, &json!({ "ok": "repaired-c1" })).unwrap();
    let (v_c1, src_c1, _) = cache
        .get_or_load_candidates("neg-key", &candidates, make_parser())
        .await
        .expect("repaired candidate must invalidate negative cache");
    assert_eq!(v_c1["ok"], "repaired-c1");
    assert_eq!(src_c1, "drop");

    // 2. `get_or_load_path`: single-path negative cache + repair invalidation
    let single = tmp.path().join("single.json");
    std::fs::write(&single, "{bad-single").unwrap();
    let single_calls = Arc::new(AtomicUsize::new(0));
    let make_single_parser = || {
        let counter = Arc::clone(&single_calls);
        move |p: &std::path::Path| {
            counter.fetch_add(1, Ordering::SeqCst);
            read_json_value_blocking(p)
        }
    };

    assert!(
        cache
            .get_or_load_path(&single, make_single_parser())
            .await
            .is_none()
    );
    assert_eq!(single_calls.load(Ordering::SeqCst), 1);

    for _ in 0..4 {
        assert!(
            cache
                .get_or_load_path(&single, make_single_parser())
                .await
                .is_none()
        );
    }
    assert_eq!(
        single_calls.load(Ordering::SeqCst),
        1,
        "get_or_load_path must negative-cache unchanged corrupt file"
    );

    lablife_labd::config::write_json_atomic(&single, &json!({ "repaired": true })).unwrap();
    let (v_single, _) = cache
        .get_or_load_path(&single, make_single_parser())
        .await
        .expect("repaired single path must invalidate negative cache");
    assert_eq!(v_single["repaired"], true);
    assert_eq!(single_calls.load(Ordering::SeqCst), 2);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn labd_live_reloads_cqr_model_preserves_solo_r10_tracks_overview_pages_and_pins_top_config()
{
    use lablife_store::mp::{SqliteConfigRow, SweepSqliteWriter};

    let tmp = make_tempdir("lablife-p5-labd");
    let data_dir = tmp.path().join("data");
    let aud_dir = data_dir.join("audience");
    let pages_dir = data_dir.join("pages");
    std::fs::create_dir_all(&aud_dir).unwrap();
    std::fs::create_dir_all(&pages_dir).unwrap();

    // 1. Live stat-validated CQR model reload without restarting LabdState!
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let canonical_cqr_raw =
        std::fs::read_to_string(repo_root.join("data/audience/bgg-cqr-runtime-model.json"))
            .unwrap();
    let mut cqr_v1: Value = serde_json::from_str(&canonical_cqr_raw).unwrap();
    cqr_v1["generatedAt"] = json!("2026-01-01T00:00:00Z");
    let cqr_path = aud_dir.join("bgg-cqr-runtime-model.json");
    lablife_labd::config::write_json_atomic(&cqr_path, &cqr_v1).unwrap();

    // 2. Seed SQLite with 260 Pareto configs where `topConfigKey` sits at index 255 (> 240!).
    let db_path = data_dir.join("mp-sweep.sqlite");
    let mut rows = Vec::with_capacity(260);
    for idx in 0..260usize {
        let key = format!("cfg-pareto-{idx:03}");
        let ax = lablife_audience::RulesetAxes {
            board: "open".to_owned(),
            hazard_move: "ricochet".to_owned(),
            fresh_hex: "once-per-turn".to_owned(),
            goal_swap: "draw2-pick1".to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: "self-or-perim".to_owned(),
            luck: "draw2-keep3".to_owned(),
            philosophy_mode: "discard-blind-top".to_owned(),
            command: "hijack3".to_owned(),
            stealth_mode: "white-only".to_owned(),
            charm_mode: "flip-only".to_owned(),
            chapters_mode: "off".to_owned(),
            side_hustle_mode: "off".to_owned(),
            greed_reinvention: "off".to_owned(),
            ..Default::default()
        };
        // Strictly descending eb5 paired with strictly ascending cqrBgg -> all 260 are Pareto!
        let eb5 = 95.0 - (idx as f64) * 0.05;
        let bgg = 7.10 + (idx as f64) * 0.003;
        rows.push(SqliteConfigRow {
            key: key.clone(),
            id: format!("id-{idx:03}"),
            label: format!("Pareto {idx:03}"),
            board: "open".to_owned(),
            hazard_move: "ricochet".to_owned(),
            fresh_hex: "once-per-turn".to_owned(),
            goal_swap: "draw2-pick1".to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: "self-or-perim".to_owned(),
            luck: "draw2-keep3".to_owned(),
            philosophy_mode: "discard-blind-top".to_owned(),
            command: "hijack3".to_owned(),
            stealth_mode: "white-only".to_owned(),
            charm_mode: "flip-only".to_owned(),
            chapters_mode: "off".to_owned(),
            side_hustle_mode: "off".to_owned(),
            greed_reinvention: "off".to_owned(),
            target_seg: "opt".to_owned(),
            source: "measured",
            coherent: 1,
            ok_all: 1,
            joint_pareto_std: 1,
            avg_n: 32,
            eb246: eb5,
            eb5,
            raw_ai: eb5,
            coalition: bgg,
            joint_score: 80.0,
            joint_score_5p: 80.0,
            loss_pct: 6.0,
            ded: 0.05,
            teach_min: 5.0,
            acq_score: 0.5,
            tags_json: "[]".to_owned(),
            axes_json: serde_json::to_string(&ax).unwrap(),
            ai_json: json!({ "eb5": eb5, "avgN": 32.0, "turns": 36.0, "p95": 54.0 }).to_string(),
            audience_summary_json: json!({
                "coalition": bgg, "cqrBgg": bgg, "cqr80": [bgg - 0.2, bgg + 0.2],
                "cqr90": [bgg - 0.3, bgg + 0.3], "probBgg750": 0.6, "probBgg785": 0.2,
                "bggNorm100": 80.0
            })
            .to_string(),
            bayes_json: json!({ "source": "measured" }).to_string(),
            detail_json: json!({ "key": key, "cells": [] }).to_string(),
        });
    }
    let top_key = "cfg-pareto-255";
    let mut writer = SweepSqliteWriter::open(&db_path).await.unwrap();
    writer
        .publish_snapshot(
            &[(
                "bayesianRunJson",
                json!({ "topConfigKey": top_key }).to_string(),
            )],
            &rows,
            &[],
            &[],
            false,
        )
        .await
        .unwrap();
    writer.close(true).await;

    let cfg = LabdConfig {
        data_dir: data_dir.clone(),
        audience_dir: aud_dir.clone(),
        solo_dir: data_dir.clone(),
        repo_root: repo_root.clone(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let state = LabdState::init(cfg.clone()).await.unwrap();
    let app = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let base = format!("http://{addr}");
    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    // Verify initial CQR generatedAt = 2026-01-01
    let cal1: Value = client
        .get(format!("{base}/api/rules/calibration"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cal1["generatedAt"], "2026-01-01T00:00:00Z");

    // Verify overview includes `topConfigKey` even though 260 > 240 Pareto rows exist!
    let ov: Value = client
        .get(format!("{base}/api/overview"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ov["ruleset"]["defaultKey"], top_key);
    let cands = ov["ruleset"]["candidates"].as_array().unwrap();
    assert_eq!(cands.len(), 240);
    assert!(
        cands.iter().any(|c| c["key"] == top_key),
        "topConfigKey ({top_key}) must be guaranteed in overview candidates even with >240 Pareto rows"
    );

    // Update bgg-cqr-runtime-model.json on disk while lablife-labd is running -> live reload!
    let mut cqr_v2 = cqr_v1.clone();
    cqr_v2["generatedAt"] = json!("2026-12-28T00:00:00Z");
    lablife_labd::config::write_json_atomic(&cqr_path, &cqr_v2).unwrap();

    let cal2: Value = client
        .get(format!("{base}/api/rules/calibration"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        cal2["generatedAt"], "2026-12-28T00:00:00Z",
        "updating bgg-cqr-runtime-model.json must take effect live without restarting lablife-labd"
    );

    // 3. Manifest `screens.overview` must track `pages/*.json` and `solo-rules-report.json`!
    let m1: Value = client
        .get(format!("{base}/api/manifest"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ov_fp_1 = m1["screens"]["overview"].as_str().unwrap().to_owned();

    lablife_labd::config::write_json_atomic(
        &pages_dir.join("new-report.json"),
        &json!({ "slug": "new-report", "title": "New Report", "section": "rules" }),
    )
    .unwrap();
    let m2: Value = client
        .get(format!("{base}/api/manifest"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ov_fp_2 = m2["screens"]["overview"].as_str().unwrap().to_owned();
    assert_ne!(
        ov_fp_1, ov_fp_2,
        "adding pages/*.json must change screens.overview"
    );
    assert!(ov_fp_2.contains("p/new-report.json"));

    lablife_labd::config::write_json_atomic(
        &data_dir.join("solo-rules-report.json"),
        &json!({ "schemaVersion": "1", "title": "Solo Rules", "modes": [] }),
    )
    .unwrap();
    let m3: Value = client
        .get(format!("{base}/api/manifest"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ov_fp_3 = m3["screens"]["overview"].as_str().unwrap().to_owned();
    assert_ne!(
        ov_fp_2, ov_fp_3,
        "adding solo-rules-report.json must change screens.overview"
    );
    assert!(ov_fp_3.contains("solo-rules-report.json"));

    // 4. Solo overlay preserves `r10PolicyUndertrained` and `r10Note` across finalist merge!
    let solo_cal = json!({
        "schemaVersion": "solo-cqr-v3.6.0",
        "validationSummary": {
            "pollRecPlusSlices": { "sharedBoxes2PPlus": { "n": 10, "mae": 0.05, "spearmanRho": 0.8 } },
            "ratingAndSplitConformalSlices": { "sharedBoxes2PPlus": { "n": 10, "r2": 0.7, "mae": 0.2, "weightedCoverage80": 0.8, "weightedCoverage90": 0.9 } },
            "simplexViolations": 0
        },
        "empiricalDecision2BenchmarkAnchor": { "loocvMetrics": { "n": 10, "r2": 0.7, "mae": 0.2, "pearsonR": 0.8, "spearmanRho": 0.8 } },
        "hypeImmunityNegativeControlAudit": { "neutralStrip91CalibratedBgg": 6.4, "hypedStrip91CalibratedBgg": 6.4, "hypeInflationBggDelta": 0.0, "bothStrictlyBelowAllFinalists": true },
        "all23Phase2QuantV2": [],
        "v7NeuralEvaluationSummary": [{
            "archetype": "usurpers-wake",
            "label": "v7-wake/undertrained-fin",
            "unifiedSoloBggV3": 7.80,
            "quantSoloCqrV3Bgg": 7.75,
            "ci80": [7.5, 8.0],
            "r10PolicyUndertrained": true,
            "r10Note": "Policy needs 2x more self-play epochs"
        }],
        "finalistUnifiedSummary": [{
            "modePrefix": "v7-wake",
            "engineLabel": "v7-wake/undertrained-fin",
            "currentBaseline": {
                "quantSoloCqrV2Bgg": 7.6, "quantCi80": [7.3, 7.9], "poll1PRecPlus": 0.8, "poll1PBest": 0.25,
                "mechDeltaBgg": 0.1, "avatarD1To5": 4.1, "avatarCalibratedBgg": 7.7, "avatarRecPlus": 0.8,
                "avatarBounce": 0.08, "bySharedBoxCohortD1To5": {}, "unifiedSoloBggV2": 7.7, "unifiedCi80": [7.4, 8.0]
            },
            "wave2ZeroComponentEnhanced": {
                "quantSoloCqrV2Bgg": 7.8, "quantCi80": [7.5, 8.1], "poll1PRecPlus": 0.85, "poll1PBest": 0.3,
                "mechDeltaBgg": 0.15, "avatarD1To5": 4.3, "avatarCalibratedBgg": 7.9, "avatarRecPlus": 0.85,
                "avatarBounce": 0.05, "bySharedBoxCohortD1To5": {}, "unifiedSoloBggV2": 7.9, "unifiedCi80": [7.6, 8.2]
            },
            "wave2StructuralLiftBgg": 0.2,
            "wave2AvatarLiftBgg": 0.2
        }]
    });
    lablife_labd::config::write_json_atomic(
        &aud_dir.join("solo-cqr-v3-calibration.json"),
        &solo_cal,
    )
    .unwrap();
    let overlay = lablife_labd::solo::overlay::load_solo_audience_overlay(&cfg);
    assert_eq!(
        overlay.by_variant["v7-wake/undertrained-fin"]["r10PolicyUndertrained"],
        true
    );
    assert_eq!(
        overlay.by_variant["v7-wake/undertrained-fin"]["r10Note"],
        "Policy needs 2x more self-play epochs"
    );
    assert_eq!(
        overlay.by_archetype["usurpers-wake"]["r10PolicyUndertrained"],
        true
    );
    assert_eq!(
        overlay.by_archetype["usurpers-wake"]["r10Note"],
        "Policy needs 2x more self-play epochs"
    );

    handle.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn rules_and_overview_emit_canonical_snapshot_version_and_re_enrich_bayes_consistently() {
    use lablife_audience::{
        CqrAudienceSummaryInput, CqrTelemetryInput, CqrUncertaintyOptions, RulesetAxes,
        evaluate_cqr_ruleset, parse_and_validate_cqr_model_v3,
    };
    use lablife_labd::rules::synth::enrich_record_with_cqr;
    use lablife_store::mp::{SqliteConfigRow, SweepSqliteWriter};

    let tmp = make_tempdir("lablife-p5r2-snap");
    let data_dir = tmp.path().join("data");
    let aud_dir = data_dir.join("audience");
    std::fs::create_dir_all(&aud_dir).unwrap();

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let canonical_cqr_raw =
        std::fs::read_to_string(repo_root.join("data/audience/bgg-cqr-runtime-model.json"))
            .unwrap();
    let mut cqr_v1: Value = serde_json::from_str(&canonical_cqr_raw).unwrap();
    cqr_v1["generatedAt"] = json!("2026-06-01T00:00:00Z");
    let cqr_path = aud_dir.join("bgg-cqr-runtime-model.json");
    lablife_labd::config::write_json_atomic(&cqr_path, &cqr_v1).unwrap();

    let ax = RulesetAxes {
        board: "open".to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        ..Default::default()
    };

    // 1. Unit-check live CQR re-enrichment keeps `bayes` consistent AND forwards `scoringRate`.
    let cqr_model = parse_and_validate_cqr_model_v3(&canonical_cqr_raw).unwrap();
    let make_rec = |scoring_rate: f64| {
        json!({
            "key": "cfg-enrich-1",
            "id": "cfg-enrich-1",
            "label": "Enrich Test",
            "tags": [],
            "axes": ax,
            "coherent": true,
            "okAll": true,
            "ai": {
                "eb5": 86.0,
                "se": 1.15,
                "ci90Lo": 84.1,
                "ci90Hi": 87.9,
                "avgN": 48.0,
                "skill": 80.0,
                "pacing": 85.0,
                "arc": 78.0,
                "fairness": 84.0,
                "turns": 36.0,
                "p95": 54.0,
                "sdPct": 1.0,
                "lossPct": 8.0,
                "ded": 0.02,
                "vl": 0.22,
                "scoringRate": scoring_rate
            },
            "cellCount": 4,
            "cells": [],
            "audience": {
                "coalition": 7.1,
                "lossAversion": 0.05,
                "teachMin": 5.5,
                "playTimeMin": 26.0,
                "cqrBgg": 5.10,
                "cqr80": [4.90, 5.30],
                "cqr90": [4.80, 5.40],
                "probBgg750": 0.01,
                "probBgg785": 0.0,
                "bggNorm100": 42.0
            },
            "jointScore": 65.0,
            "jointScore5p": 65.0,
            "jointParetoStd": false,
            "bayes": {
                "source": "measured",
                "joint5Mean": 65.0,
                "joint5Sd": 9.9,
                "joint5Ci90": [48.0, 82.0],
                "joint5Ci95": [45.0, 85.0],
                "bggCi90": [4.80, 5.40],
                "pGatePass": 0.96,
                "pPareto": 0.4,
                "pTopK": 0.3,
                "acquisitionScore": 0.2,
                "acquisitionBucket": "settled",
                "minCellN": 32,
                "maxCellN": 64,
                "totalGames": 192
            }
        })
    };

    let mut rec_high_sr = make_rec(0.55);
    let mut rec_low_sr = make_rec(0.20);
    enrich_record_with_cqr(&mut rec_high_sr, Some(&cqr_model), false);
    enrich_record_with_cqr(&mut rec_low_sr, Some(&cqr_model), false);

    assert_eq!(
        rec_high_sr["bayes"]["joint5Mean"], rec_high_sr["jointScore5p"],
        "bayes.joint5Mean must equal re-enriched jointScore5p"
    );
    assert_eq!(
        rec_high_sr["bayes"]["bggCi90"], rec_high_sr["audience"]["cqr90"],
        "bayes.bggCi90 must equal re-enriched audience.cqr90"
    );
    let j5_mean = rec_high_sr["bayes"]["joint5Mean"].as_f64().unwrap();
    let ci90_lo = rec_high_sr["bayes"]["joint5Ci90"][0].as_f64().unwrap();
    let ci90_hi = rec_high_sr["bayes"]["joint5Ci90"][1].as_f64().unwrap();
    let ci95_lo = rec_high_sr["bayes"]["joint5Ci95"][0].as_f64().unwrap();
    let ci95_hi = rec_high_sr["bayes"]["joint5Ci95"][1].as_f64().unwrap();
    assert!(
        ci95_lo <= ci90_lo && ci90_lo <= j5_mean && j5_mean <= ci90_hi && ci90_hi <= ci95_hi,
        "re-enriched Bayes intervals must remain nested: ci95=[{ci95_lo},{ci95_hi}] ci90=[{ci90_lo},{ci90_hi}] mean={j5_mean}"
    );
    assert_ne!(
        rec_high_sr["audience"]["cqrBgg"], rec_low_sr["audience"]["cqrBgg"],
        "scoringRate must be forwarded into CQR evaluation"
    );
    let direct_low = evaluate_cqr_ruleset(
        &cqr_model,
        &ax,
        &CqrTelemetryInput {
            skill: 80.0,
            pacing: 85.0,
            arc: 78.0,
            fairness: 84.0,
            turns: 36.0,
            p95: 54.0,
            sd_pct: 1.0,
            loss_pct: 8.0,
            ded: 0.02,
            vl: 0.22,
            avg_n: 48.0,
            scoring_rate: Some(0.20),
        },
        &CqrAudienceSummaryInput {
            loss_aversion: 0.05,
            teach_min: Some(5.5),
            play_time_min: Some(26.0),
        },
        Some(CqrUncertaintyOptions {
            is_surrogate: false,
            avg_n: Some(48.0),
            surrogate_bgg_ci90: None,
            include_bridge_epistemic_sd: true,
        }),
    )
    .unwrap();
    assert_eq!(
        rec_low_sr["audience"]["cqrBgg"].as_f64().unwrap(),
        (direct_low.cqr_bgg * 1000.0).round() / 1000.0
    );

    // 2. End-to-end HTTP check: `/api/rules` & `/api/overview` emit identical `snapshotVersion`
    //    that advances on live CQR model edit AND on SQLite republish even with identical `generatedAt`.
    let db_path = data_dir.join("mp-sweep.sqlite");
    let row = SqliteConfigRow {
        key: "cfg-snap-1".to_owned(),
        id: "cfg-snap-1".to_owned(),
        label: "Snap 1".to_owned(),
        board: "open".to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        target_seg: "opt".to_owned(),
        source: "measured",
        coherent: 1,
        ok_all: 1,
        joint_pareto_std: 1,
        avg_n: 48,
        eb246: 86.0,
        eb5: 86.0,
        raw_ai: 86.0,
        coalition: 7.1,
        joint_score: 65.0,
        joint_score_5p: 65.0,
        loss_pct: 8.0,
        ded: 0.02,
        teach_min: 5.5,
        acq_score: 0.2,
        tags_json: "[]".to_owned(),
        axes_json: serde_json::to_string(&ax).unwrap(),
        ai_json: rec_high_sr["ai"].to_string(),
        audience_summary_json: json!({
            "coalition": 7.1, "lossAversion": 0.05, "teachMin": 5.5, "playTimeMin": 26.0,
            "cqrBgg": 5.10, "cqr80": [4.90, 5.30], "cqr90": [4.80, 5.40],
            "probBgg750": 0.01, "probBgg785": 0.0, "bggNorm100": 42.0
        })
        .to_string(),
        bayes_json: json!({
            "source": "measured", "joint5Mean": 65.0, "joint5Sd": 9.9,
            "joint5Ci90": [48.0, 82.0], "joint5Ci95": [45.0, 85.0], "bggCi90": [4.80, 5.40],
            "pGatePass": 0.96, "pPareto": 0.4, "pTopK": 0.3,
            "acquisitionScore": 0.2, "acquisitionBucket": "settled",
            "minCellN": 32, "maxCellN": 64, "totalGames": 192
        })
        .to_string(),
        detail_json: json!({ "key": "cfg-snap-1", "cells": [] }).to_string(),
    };
    let fixed_gen_at = "2026-12-27T12:00:00Z";
    {
        let mut writer = SweepSqliteWriter::open(&db_path).await.unwrap();
        writer
            .publish_snapshot(
                &[
                    ("generatedAt", fixed_gen_at.to_owned()),
                    ("cqrModelFingerprint", "stale-cqr-fp".to_owned()),
                ],
                std::slice::from_ref(&row),
                &[],
                &[],
                false,
            )
            .await
            .unwrap();
        writer.close(true).await;
    }

    let cfg = LabdConfig {
        data_dir: data_dir.clone(),
        audience_dir: aud_dir.clone(),
        solo_dir: data_dir.clone(),
        repo_root: repo_root.clone(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let state = LabdState::init(cfg).await.unwrap();
    let app = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let base = format!("http://{addr}");
    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    let r1: Value = client
        .get(format!("{base}/api/rules"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let o1: Value = client
        .get(format!("{base}/api/overview"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r1["generatedAt"], fixed_gen_at);
    assert_eq!(o1["ruleset"]["generatedAt"], fixed_gen_at);
    let sv1 = r1["snapshotVersion"].as_str().unwrap().to_owned();
    assert_ne!(sv1, "");
    assert_eq!(o1["ruleset"]["snapshotVersion"], sv1);
    let wire_rec = &r1["records"][0];
    assert_eq!(wire_rec["bayes"]["joint5Mean"], wire_rec["jointScore5p"]);
    assert_eq!(wire_rec["bayes"]["bggCi90"], wire_rec["audience"]["cqr90"]);

    // Live CQR file update advances snapshotVersion while generatedAt stays unchanged!
    let mut cqr_v2 = cqr_v1.clone();
    cqr_v2["generatedAt"] = json!("2026-12-28T03:00:00Z");
    lablife_labd::config::write_json_atomic(&cqr_path, &cqr_v2).unwrap();

    let r2: Value = client
        .get(format!("{base}/api/rules"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let o2: Value = client
        .get(format!("{base}/api/overview"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let sv2 = r2["snapshotVersion"].as_str().unwrap().to_owned();
    assert_ne!(
        sv1, sv2,
        "updating CQR model live must advance snapshotVersion"
    );
    assert_eq!(o2["ruleset"]["snapshotVersion"], sv2);
    assert_eq!(r2["generatedAt"], fixed_gen_at);

    // Republishing SQLite with the SAME generatedAt advances publishSeq -> advances snapshotVersion!
    {
        let mut writer = SweepSqliteWriter::open(&db_path).await.unwrap();
        writer
            .publish_snapshot(
                &[
                    ("generatedAt", fixed_gen_at.to_owned()),
                    ("cqrModelFingerprint", "stale-cqr-fp".to_owned()),
                ],
                std::slice::from_ref(&row),
                &[],
                &[],
                false,
            )
            .await
            .unwrap();
        writer.close(true).await;
    }

    let r3: Value = client
        .get(format!("{base}/api/rules"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let o3: Value = client
        .get(format!("{base}/api/overview"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let sv3 = r3["snapshotVersion"].as_str().unwrap().to_owned();
    assert_ne!(
        sv2, sv3,
        "republishing SQLite snapshot with identical generatedAt must advance snapshotVersion"
    );
    assert_eq!(o3["ruleset"]["snapshotVersion"], sv3);

    handle.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[cfg(unix)]
#[tokio::test]
async fn role_job_bounded_pipe_drain_unblocks_when_grandchild_holds_pipes_open() {
    use lablife_labd::jobs::RoleJobManager;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    let tmp = make_tempdir("lablife-pipe-drain");
    let fake_dir = tmp.path().join("target/release");
    std::fs::create_dir_all(&fake_dir).unwrap();
    let pid_file = tmp.path().join("grandchild.pid");

    let fake_bin = fake_dir.join("lablife-jury");
    let script = format!(
        r#"#!/bin/sh
for arg in "$@"; do
  case "$arg" in
    --text=leaky-grandchild)
      sleep 30 &
      echo $! > "{}"
      printf '{{"ok":true,"score":88}}\n'
      exit 0
      ;;
    --text=follow-up)
      printf '{{"ok":true,"score":95}}\n'
      exit 0
      ;;
  esac
done
printf '{{"ok":true}}\n'
"#,
        pid_file.display()
    );
    std::fs::write(&fake_bin, script).unwrap();
    std::fs::set_permissions(&fake_bin, std::fs::Permissions::from_mode(0o755)).unwrap();

    let cfg = LabdConfig {
        data_dir: tmp.path().to_path_buf(),
        audience_dir: tmp.path().join("audience"),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let mgr = RoleJobManager::open_with_timeout(cfg, Duration::from_millis(450))
        .await
        .unwrap();

    let started = Instant::now();
    let j1 = mgr
        .enqueue_eval(&json!({ "cardId": "base-001", "customText": "leaky-grandchild" }))
        .await
        .unwrap();
    let j1_id = j1["job"]["id"].as_str().unwrap().to_owned();
    let j2 = mgr
        .enqueue_eval(&json!({ "cardId": "base-002", "customText": "follow-up" }))
        .await
        .unwrap();
    let j2_id = j2["job"]["id"].as_str().unwrap().to_owned();

    let mut done1 = None;
    let mut done2 = None;
    for _ in 0..250 {
        let snap = mgr.list_snapshot(20).await.unwrap();
        let arr = snap["jobs"].as_array().unwrap();
        if let Some(j) = arr.iter().find(|j| j["id"] == j1_id)
            && matches!(j["status"].as_str(), Some("succeeded" | "failed"))
        {
            done1 = Some(j.clone());
        }
        if let Some(j) = arr.iter().find(|j| j["id"] == j2_id)
            && matches!(j["status"].as_str(), Some("succeeded" | "failed"))
        {
            done2 = Some(j.clone());
        }
        if done1.is_some() && done2.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }

    // Clean up background sleep grandchild before assertions so no stray process lingers.
    if let Ok(pid_str) = std::fs::read_to_string(&pid_file)
        && let Ok(pid) = pid_str.trim().parse::<i32>()
    {
        let _ = std::process::Command::new("kill")
            .arg("-9")
            .arg(pid.to_string())
            .status();
    }

    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(10),
        "bounded pipe drain must complete well under 30s grandchild sleep (took {elapsed:?})"
    );
    let job1 = done1.expect("first job must complete after bounded pipe drain");
    assert_eq!(job1["status"], "succeeded");
    assert_eq!(job1["result"]["score"], 88);
    let job2 = done2.expect("follow-up job must execute immediately after ActiveJobLease release");
    assert_eq!(job2["status"], "succeeded");
    assert_eq!(job2["result"]["score"], 95);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn pool_cache_open_consistent_retries_on_mid_probe_atomic_db_swap() {
    use lablife_labd::cache::PoolCache;
    use lablife_store::mp::SweepSqliteWriter;
    use sqlx::Row;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let tmp = make_tempdir("lablife-pool-consistent-swap");
    let db_a = tmp.path().join("mp-sweep.sqlite");
    let db_b_stage = tmp.path().join("mp-sweep.next.sqlite");

    for (path, tag) in [(&db_a, "model-inode-A"), (&db_b_stage, "model-inode-B")] {
        let mut writer = SweepSqliteWriter::open(path).await.unwrap();
        writer
            .publish_snapshot(&[("model", tag.to_owned())], &[], &[], &[], false)
            .await
            .unwrap();
        writer.close(true).await;
    }

    let cache = PoolCache::new();
    let probes = AtomicUsize::new(0);
    let swapped = AtomicUsize::new(0);

    let (pool_out, stamp_out, _, model_out) = cache
        .open_consistent(&db_a, 2, |cp| {
            let attempt = probes.fetch_add(1, Ordering::SeqCst);
            let db_a_c = db_a.clone();
            let db_b_c = db_b_stage.clone();
            let swapped_ref = &swapped;
            async move {
                let row = sqlx::query("SELECT value FROM meta WHERE key = 'model'")
                    .fetch_one(&cp.pool)
                    .await?;
                let val: String = row.try_get(0)?;
                if attempt == 0 && swapped_ref.swap(1, Ordering::SeqCst) == 0 {
                    std::fs::rename(&db_b_c, &db_a_c).expect("atomic DB replacement");
                }
                Ok(val)
            }
        })
        .await
        .unwrap()
        .expect("consistent open must succeed after atomic DB swap");

    assert_eq!(
        probes.load(Ordering::SeqCst),
        2,
        "must retry probe once when inode changes between open and stat"
    );
    assert_eq!(
        model_out, "model-inode-B",
        "must return replacement DB's model rather than unlinked old inode's value"
    );
    assert_eq!(
        stamp_out.main.inode, pool_out.inode,
        "returned SqliteWalStamp must belong to the exact inode of the returned pool"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn pool_cache_reuses_same_inode_and_evicts_on_atomic_swap() {
    use lablife_labd::cache::{PoolCache, stat_file};
    use lablife_store::mp::SweepSqliteWriter;

    let tmp = make_tempdir("lablife-pool-inode-reuse");
    let db_path = tmp.path().join("mp-sweep.sqlite");
    let db_next = tmp.path().join("mp-sweep.next.sqlite");

    let mut w1 = SweepSqliteWriter::open(&db_path).await.unwrap();
    w1.publish_snapshot(&[("model", "m1".to_owned())], &[], &[], &[], false)
        .await
        .unwrap();

    let cache = PoolCache::new();
    let (pool1, stamp1, _, seq1) = cache
        .open_consistent(&db_path, 2, |cp| async move {
            let mut conn = cp.pool.acquire().await?;
            Ok(
                lablife_store::mp::SweepSqliteReader::read_publish_seq(&mut conn)
                    .await?
                    .unwrap_or_default(),
            )
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(seq1, "1");

    // In-place WAL write keeps the exact same Unix inode; cache serves live seq=2 via WAL stamp.
    w1.publish_snapshot(&[("model", "m2".to_owned())], &[], &[], &[], false)
        .await
        .unwrap();
    let (pool2, stamp2, _, seq2) = cache
        .open_consistent(&db_path, 2, |cp| async move {
            let mut conn = cp.pool.acquire().await?;
            Ok(
                lablife_store::mp::SweepSqliteReader::read_publish_seq(&mut conn)
                    .await?
                    .unwrap_or_default(),
            )
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pool2.inode, pool1.inode);
    assert_ne!(stamp2, stamp1);
    assert_eq!(seq2, "2");
    w1.close(true).await;

    // Atomic replacement creates a new inode -> PoolCache evicts old pool and reads new DB.
    let mut w2 = SweepSqliteWriter::open(&db_next).await.unwrap();
    w2.publish_snapshot(&[("model", "m3".to_owned())], &[], &[], &[], false)
        .await
        .unwrap();
    w2.close(true).await;
    std::fs::rename(&db_next, &db_path).unwrap();
    let swapped_inode = stat_file(&db_path).unwrap().0.inode;
    assert_ne!(swapped_inode, pool1.inode);

    let (pool3, _, _, model3) = cache
        .open_consistent(&db_path, 2, |cp| async move {
            let mut conn = cp.pool.acquire().await?;
            let meta = lablife_store::mp::SweepSqliteReader::read_meta(&mut conn).await?;
            Ok(meta.get("model").cloned().unwrap_or_default())
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pool3.inode, swapped_inode);
    assert_eq!(model3, "m3");

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn solo_loaders_propagate_sqlite_errors_and_tolerate_missing_solo_ablations() {
    use lablife_labd::cache::LabdCache;
    use lablife_labd::solo::load_solo_dataset_cached;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    let tmp = make_tempdir("lablife-solo-err-prop");

    // 1. Legacy Phase-0/1 solo DB legitimately lacking `solo_ablations` loads cleanly.
    let db_path = tmp.path().join("solo-phase1.sqlite");
    let opts = SqliteConnectOptions::new()
        .filename(&db_path)
        .create_if_missing(true);
    let writer = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .unwrap();
    for ddl in [
        "PRAGMA journal_mode = WAL;",
        "CREATE TABLE solo_runs (run_id TEXT, started_at TEXT, git_sha TEXT, host TEXT, games_per_tier INTEGER, notes TEXT)",
        "CREATE TABLE solo_configs (config_id TEXT, archetype TEXT, label TEXT, is_control INTEGER, config_json TEXT)",
        "CREATE TABLE solo_scores (run_id TEXT, config_id TEXT, total REAL, sk REAL, dr REAL, tn REAL, ae REAL, sf REAL, mn REAL, pass_phase0 INTEGER, notes TEXT)",
        "CREATE TABLE solo_evaluations (run_id TEXT, config_id TEXT, agent_tier TEXT, num_games INTEGER, win_rate REAL, avg_turns REAL, avg_progress_norm REAL, zero_exit_rate REAL, unique_coord_ratio REAL, charm_cmd_pick_rate REAL, charm_cmd_offer_rate REAL, sanctuary_use_rate REAL, clutch_rate REAL, walking_dead_frac REAL, avg_q_gap REAL, avg_max_no_progress REAL, min_power_pick_rate REAL, defeat_reasons_json TEXT, power_offered_json TEXT, power_picked_json TEXT, mode_metrics_json TEXT)",
    ] {
        sqlx::query(ddl).execute(&writer).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO solo_runs VALUES ('r1', '2026-12-28T00:00:00Z', 'abc', 'local', 64, 'legacy')",
    )
    .execute(&writer)
    .await
    .unwrap();
    sqlx::query("INSERT INTO solo_configs VALUES ('c1', 'patron-tour', 'Tour A', 0, '{}')")
        .execute(&writer)
        .await
        .unwrap();
    sqlx::query("INSERT INTO solo_scores VALUES ('r1', 'c1', 81.0, 80.0, 80.0, 80.0, 80.0, 80.0, 80.0, 1, 'ok')")
        .execute(&writer)
        .await
        .unwrap();
    sqlx::query("INSERT INTO solo_evaluations VALUES ('r1', 'c1', 'az', 64, 0.62, 28.0, 0.85, 0.01, 0.9, 0.4, 0.5, 0.3, 0.2, 0.05, 0.1, 2.0, 0.2, '{}', '[]', '[]', '{}')")
        .execute(&writer)
        .await
        .unwrap();

    let cfg = LabdConfig {
        data_dir: tmp.path().to_path_buf(),
        audience_dir: tmp.path().join("audience"),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let cache = LabdCache::new();

    let ok_val = load_solo_dataset_cached(&cfg, &cache, Some("phase1"))
        .await
        .unwrap();
    assert_eq!(ok_val["ready"], true);
    assert_eq!(ok_val["configs"].as_array().unwrap().len(), 1);
    assert_eq!(ok_val["ablations"].as_array().unwrap().len(), 0);
    assert_eq!(
        ok_val["convergenceByArchetype"]["patron-tour"][0]["evalFamily"],
        "neural"
    );

    // 2. Corrupt `solo_ablations` schema (table exists, missing required columns) must propagate
    //    SQLite error rather than swallowing it via `.unwrap_or_default()` and caching empty ablations!
    sqlx::query("CREATE TABLE solo_ablations (broken_col TEXT)")
        .execute(&writer)
        .await
        .unwrap();
    let err = load_solo_dataset_cached(&cfg, &cache, Some("phase1")).await;
    assert!(
        err.is_err(),
        "corrupt solo_ablations query must propagate SQLite error, not swallow into empty Vec"
    );

    // 3. Dropping `solo_evaluations` must fail convergence + dataset load loudly (no cached empty tiers).
    sqlx::query("DROP TABLE solo_ablations")
        .execute(&writer)
        .await
        .unwrap();
    sqlx::query("DROP TABLE solo_evaluations")
        .execute(&writer)
        .await
        .unwrap();
    let eval_err = load_solo_dataset_cached(&cfg, &cache, Some("phase1")).await;
    assert!(
        eval_err.is_err(),
        "missing solo_evaluations must propagate SQLite error"
    );

    writer.close().await;
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn synthesize_unmaterialized_computes_nonzero_cqr_bgg_delta_and_omits_without_cqr() {
    use lablife_audience::load_cqr_model_v3;
    use lablife_lab::LoadedSurrogateModel;
    use lablife_lab::OnDemandSurrogateEngine;
    use lablife_lab::surrogate::{
        FeaturePlanDomains, METRIC_DEFAULTS, METRIC_NAMES, MetricId, RidgeFit, TargetRangeConfig,
        build_feature_plan_spec,
    };
    use lablife_labd::rules::synth::synthesize_unmaterialized_config;

    let cqr_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/audience/bgg-cqr-runtime-model.json");
    let cqr_model = load_cqr_model_v3(&cqr_path).expect("load repo CQR v3 runtime model");

    let fp = build_feature_plan_spec(
        &FeaturePlanDomains::default(),
        TargetRangeConfig {
            min: 10,
            max: 28,
            coarse_step: 1,
        },
    );
    let dim = fp.dim;
    let t_col = usize::from(
        lablife_lab::surrogate::precompute_rule_base(
            &fp,
            &lablife_audience::RulesetAxes::default(),
        )
        .z_col,
    );
    let make_linear_fit = |intercept: f64, target_slope: f64, var: f64| -> RidgeFit {
        let mut beta = vec![0.0; dim];
        beta[0] = intercept;
        beta[t_col] = target_slope;
        let mut cov_beta = vec![0.0; dim * dim];
        cov_beta[0] = var;
        RidgeFit {
            beta,
            cov_beta,
            dim,
            n_obs: 64,
            tau2: 0.0,
        }
    };

    let mut models = Vec::new();
    for &p in &[2i32, 3, 4, 5] {
        for (mi, &name) in METRIC_NAMES.iter().enumerate() {
            // Make turns, p95, and sd_plus_draw vary realistically with target_z so moving
            // targets away from optimal measurably shifts play time and CQR BGG!
            let (intercept, slope, var) = if mi == MetricId::Turns.index() {
                (38.0, 14.0, 1.0)
            } else if mi == MetricId::P95.index() {
                (54.0, 20.0, 2.0)
            } else if mi == MetricId::SdPlusDraw.index() {
                (0.04, 0.03, 0.0005)
            } else if mi == MetricId::UnclampLoss.index() {
                (0.08, 0.025, 0.0005)
            } else if mi == MetricId::ExpMinusClb.index() {
                (0.45, 0.05, 0.002)
            } else {
                (METRIC_DEFAULTS[mi], 0.0, 0.001)
            };
            models.push(LoadedSurrogateModel {
                players: p,
                metric: name.to_owned(),
                fit: make_linear_fit(intercept, slope, var),
                grand_mean: intercept,
            });
        }
    }
    models.push(LoadedSurrogateModel {
        players: 0,
        metric: "aud:lossAversion".to_owned(),
        fit: make_linear_fit(0.09, 0.0, 0.0001),
        grand_mean: 0.09,
    });

    let engine = OnDemandSurrogateEngine::try_from_parts(fp, models).unwrap();
    let ax = lablife_audience::RulesetAxes {
        board: "open".to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "blind-top".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        ..Default::default()
    };
    let key = lablife_lab::surrogate::format_opt_config_key(&ax);

    // 1. With CQR v3 model -> optimal points have bggDelta == 0.0, off-optimal points have real non-zero bggDelta!
    let (_, detail_with_cqr) =
        synthesize_unmaterialized_config(&key, &engine, Some(&cqr_model)).unwrap();
    let curves = detail_with_cqr["targetCurves"].as_array().unwrap();
    assert_ne!(curves.len(), 0);
    let mut nonzero_count = 0usize;
    let mut opt_count = 0usize;
    for pt in curves {
        let delta = pt["bggDelta"]
            .as_f64()
            .expect("bggDelta must be present when CQR model is loaded");
        if pt["isOpt"].as_bool() == Some(true) {
            opt_count += 1;
            assert!(
                delta.abs() < 1e-9,
                "optimal curve point must have bggDelta == 0.0, got {delta}"
            );
        } else if delta.abs() > 1e-4 {
            nonzero_count += 1;
        }
    }
    assert_eq!(opt_count, 4, "expected one optimal point per 2P..=5P");
    assert!(
        nonzero_count > 10,
        "expected non-zero CQR bggDelta across off-optimal target curve points, got only {nonzero_count}"
    );

    // 2. Without CQR model -> bggDelta must be omitted (`None`), never hardcoded `Some(0.0)`.
    let (_, detail_no_cqr) = synthesize_unmaterialized_config(&key, &engine, None).unwrap();
    for pt in detail_no_cqr["targetCurves"].as_array().unwrap() {
        assert!(
            pt.get("bggDelta").is_none(),
            "bggDelta must be None when cqr_model is None, got {:?}",
            pt.get("bggDelta")
        );
    }
}

#[test]
fn build_fair_tuner_wanted_keys_round_robins_across_four_focus_configs() {
    use lablife_labd::rules::keys::{build_fair_tuner_wanted_keys, enumerate_active_one_edit_keys};
    use std::collections::HashSet;

    let make_key = |board: &str,
                    hazard_move: &str,
                    fresh_hex: &str,
                    goal_swap: &str,
                    luck: &str,
                    command: &str,
                    stealth_mode: &str,
                    charm_mode: &str,
                    chapters_mode: &str,
                    side_hustle_mode: &str,
                    greed_reinvention: &str| {
        let ax = lablife_audience::RulesetAxes {
            board: board.to_owned(),
            hazard_move: hazard_move.to_owned(),
            fresh_hex: fresh_hex.to_owned(),
            goal_swap: goal_swap.to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: "self-or-perim".to_owned(),
            luck: luck.to_owned(),
            philosophy_mode: "discard-blind-top".to_owned(),
            command: command.to_owned(),
            stealth_mode: stealth_mode.to_owned(),
            charm_mode: charm_mode.to_owned(),
            chapters_mode: chapters_mode.to_owned(),
            side_hustle_mode: side_hustle_mode.to_owned(),
            greed_reinvention: greed_reinvention.to_owned(),
            ..Default::default()
        };
        lablife_lab::surrogate::format_opt_config_key(&ax)
    };

    // 4 valid, coherent, mutually distant focus configs (disjoint 1-edit neighborhoods).
    let focus = vec![
        make_key(
            "open",
            "stop",
            "off",
            "blind-top",
            "draw2-keep3",
            "hijack3",
            "white-only",
            "flip-only",
            "off",
            "off",
            "off",
        ),
        make_key(
            "pm18",
            "ricochet",
            "once-per-turn",
            "draw2-pick1",
            "draw3-keep3",
            "canon5",
            "local-teleport",
            "peek-and-swap",
            "midlife-50",
            "luck-only",
            "on",
        ),
        make_key(
            "open",
            "ricochet",
            "once-per-turn",
            "draw1-pick-hand",
            "replace-hand",
            "canon3",
            "same-card-only",
            "flip-and-peek",
            "three-act-33-66",
            "know-how-only",
            "off",
        ),
        make_key(
            "pm18",
            "stop",
            "off",
            "draw2-pick1",
            "draw3-keep3",
            "canon3",
            "white-or-same-card",
            "peek-and-swap",
            "late-twist-66",
            "greed-only",
            "on",
        ),
    ];
    for fk in &focus {
        let nbr_count = enumerate_active_one_edit_keys(fk, None).len();
        assert!(
            nbr_count >= 24,
            "focus key `{fk}` expected >= 24 active 1-edit neighbors, got {nbr_count}"
        );
    }
    let wanted = build_fair_tuner_wanted_keys(&focus, None, 100);
    assert!(wanted.len() >= 96 && wanted.len() <= 100);
    let unique: HashSet<&String> = wanted.iter().collect();
    assert_eq!(
        unique.len(),
        wanted.len(),
        "wanted keys must be deduplicated"
    );

    // All 4 focus keys must be guaranteed first!
    for fk in &focus {
        assert!(
            unique.contains(fk),
            "focus key `{fk}` must never be starved out"
        );
    }

    let neighbor_counts: Vec<usize> = focus
        .iter()
        .map(|fk| {
            let nbrs: HashSet<String> = enumerate_active_one_edit_keys(fk, None)
                .into_iter()
                .collect();
            wanted.iter().filter(|k| nbrs.contains(*k)).count()
        })
        .collect();
    let min_c = *neighbor_counts.iter().min().unwrap();
    let max_c = *neighbor_counts.iter().max().unwrap();
    assert!(
        min_c >= 20,
        "every one of the 4 focus configs must receive balanced neighbor coverage, got {neighbor_counts:?}"
    );
    assert!(
        max_c - min_c <= 3,
        "round-robin neighbor allocation across 4 disjoint focus configs must stay balanced, got {neighbor_counts:?}"
    );
}

#[test]
fn solo_fingerprint_advances_when_fallback_calibration_edited_under_corrupt_v3() {
    use lablife_labd::solo::get_solo_fingerprint;

    let tmp = make_tempdir("lablife-solo-fp-corrupt");
    let aud = tmp.path().join("audience");
    std::fs::create_dir_all(&aud).unwrap();

    // Higher-priority v3 file exists but is corrupt; fallback v2 file is valid.
    let v3_path = aud.join("solo-cqr-v3-calibration.json");
    let v2_path = aud.join("solo-cqr-v2-calibration.json");
    std::fs::write(&v3_path, "{corrupt json").unwrap();
    lablife_labd::config::write_json_atomic(&v2_path, &json!({ "version": "v2-a" })).unwrap();

    let cfg = LabdConfig {
        data_dir: tmp.path().to_path_buf(),
        audience_dir: aud,
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };

    let fp1 = get_solo_fingerprint(&cfg);
    // Edit fallback v2 file while corrupt v3 remains untouched!
    lablife_labd::config::write_json_atomic(
        &v2_path,
        &json!({ "version": "v2-b", "extra": "updated payload" }),
    )
    .unwrap();
    let fp2 = get_solo_fingerprint(&cfg);

    assert_ne!(
        fp1, fp2,
        "editing fallback calibration file must advance solo fingerprint even when higher-priority v3 is corrupt"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[cfg(unix)]
#[tokio::test]
async fn role_job_cancel_and_timeout_kill_entire_process_group_including_grandchildren() {
    use lablife_labd::jobs::RoleJobManager;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    let tmp = make_tempdir("lablife-job-pgid-kill");
    let fake_dir = tmp.path().join("target/release");
    std::fs::create_dir_all(&fake_dir).unwrap();

    let cancel_pid_file = tmp.path().join("cancel-grandchild.pid");
    let timeout_pid_file = tmp.path().join("timeout-grandchild.pid");
    let fake_bin = fake_dir.join("lablife-jury");
    let script = format!(
        r#"#!/bin/sh
for arg in "$@"; do
  case "$arg" in
    --text=cancel-me)
      sleep 30 &
      echo $! > "{}"
      sleep 30
      exit 0
      ;;
    --text=timeout-me)
      sleep 30 &
      echo $! > "{}"
      sleep 30
      exit 0
      ;;
  esac
done
sleep 30
"#,
        cancel_pid_file.display(),
        timeout_pid_file.display()
    );
    std::fs::write(&fake_bin, script).unwrap();
    std::fs::set_permissions(&fake_bin, std::fs::Permissions::from_mode(0o755)).unwrap();

    let wait_pid = |path: &std::path::Path| {
        let p = path.to_path_buf();
        async move {
            for _ in 0..80 {
                if let Ok(s) = std::fs::read_to_string(&p)
                    && let Ok(pid) = s.trim().parse::<i32>()
                {
                    return pid;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            panic!("timed out waiting for grandchild pid file {}", p.display());
        }
    };
    let assert_pid_dead = |pid: i32, label: &'static str| async move {
        let mut alive = true;
        for _ in 0..40 {
            let st = std::process::Command::new("kill")
                .args(["-0", &pid.to_string()])
                .status()
                .unwrap();
            if !st.success() {
                alive = false;
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        if alive {
            let _ = std::process::Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
        }
        assert!(!alive, "grandchild process {pid} must be killed on {label}");
    };

    // Case A: Cancel kills child + grandchild sleep 30.
    let cfg_cancel = LabdConfig {
        data_dir: tmp.path().join("cancel-data"),
        audience_dir: tmp.path().join("audience"),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let mgr_cancel = RoleJobManager::open_with_timeout(cfg_cancel, Duration::from_secs(30))
        .await
        .unwrap();
    let enq = mgr_cancel
        .enqueue_eval(&json!({ "cardId": "base-001", "customText": "cancel-me" }))
        .await
        .unwrap();
    let cancel_job_id = enq["job"]["id"].as_str().unwrap().to_owned();
    let cancel_gc_pid = wait_pid(&cancel_pid_file).await;
    assert!(
        std::process::Command::new("kill")
            .args(["-0", &cancel_gc_pid.to_string()])
            .status()
            .unwrap()
            .success(),
        "grandchild must be alive before cancel"
    );
    let cancelled = mgr_cancel.cancel_job(&cancel_job_id).await.unwrap();
    assert_eq!(cancelled["status"], "cancelled");
    assert_pid_dead(cancel_gc_pid, "job cancellation").await;

    // Case B: Timeout kills child + grandchild sleep 30.
    let cfg_timeout = LabdConfig {
        data_dir: tmp.path().join("timeout-data"),
        audience_dir: tmp.path().join("audience"),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let mgr_timeout = RoleJobManager::open_with_timeout(cfg_timeout, Duration::from_millis(600))
        .await
        .unwrap();
    let enq_t = mgr_timeout
        .enqueue_eval(&json!({ "cardId": "base-002", "customText": "timeout-me" }))
        .await
        .unwrap();
    let timeout_job_id = enq_t["job"]["id"].as_str().unwrap().to_owned();
    let timeout_gc_pid = wait_pid(&timeout_pid_file).await;
    let mut timed_out_job = None;
    for _ in 0..80 {
        let snap = mgr_timeout.list_snapshot(10).await.unwrap();
        if let Some(j) = snap["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|j| j["id"] == timeout_job_id && j["status"] == "failed")
        {
            timed_out_job = Some(j.clone());
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    let tj = timed_out_job.expect("job must transition to failed on timeout");
    assert!(
        tj["error"].as_str().unwrap_or("").contains("timed out"),
        "expected timeout error message, got: {tj}"
    );
    assert_pid_dead(timeout_gc_pid, "job timeout").await;

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn snapshot_transactions_prevent_torn_reads_under_concurrent_wal_commits() {
    use lablife_labd::cache::LabdCache;
    use lablife_labd::rules::{load_rules_snapshot_cached, load_tuner_neighborhood_cached};
    use lablife_labd::solo::load_solo_dataset_cached;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let tmp = make_tempdir("lablife-tx-snap");

    // 1. Multiplayer WAL DB: writer atomically updates meta.model + configs.label + target_curves.turns to the same generation `gen`.
    let mp_db = tmp.path().join("mp-sweep.sqlite");
    let mp_writer = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&mp_db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
    let ax = lablife_audience::RulesetAxes::default();
    let cfg_key = lablife_lab::surrogate::format_opt_config_key(&ax);
    let axes_json = serde_json::to_string(&ax).unwrap();
    let ai_json = json!({ "eb5": 84.0, "eb246": 84.0, "raw": 84.0, "avgN": 32 }).to_string();
    let aud_json = json!({ "coalition": 7.4, "cqrBgg": 7.4, "bggNorm100": 88.0 }).to_string();
    let bayes_json = json!({ "source": "measured" }).to_string();
    let detail_json = json!({ "key": cfg_key, "cells": [] }).to_string();

    for ddl in [
        "PRAGMA journal_mode = WAL;",
        "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
        "CREATE TABLE configs (key TEXT PRIMARY KEY, id TEXT, label TEXT, board TEXT, hazard_move TEXT, fresh_hex TEXT, goal_swap TEXT, sanctuary_slot TEXT, sanctuary_mode TEXT, luck TEXT, philosophy_mode TEXT, command TEXT, stealth_mode TEXT, charm_mode TEXT, chapters_mode TEXT, side_hustle_mode TEXT, greed_reinvention TEXT, source TEXT, coherent INTEGER, ok_all INTEGER, joint_pareto_std INTEGER, joint_score REAL, joint_score_5p REAL, tags_json TEXT, axes_json TEXT, ai_json TEXT, audience_summary_json TEXT, bayes_json TEXT, detail_json TEXT)",
        "CREATE TABLE target_curves (config_key TEXT, players INTEGER, target INTEGER, n INTEGER, is_opt INTEGER, pm REAL, se REAL, ci90_lo REAL, ci90_hi REAL, turns REAL, p95 REAL, sd_pct REAL, skill REAL, pacing REAL, arc REAL, fairness REAL, loss_pct REAL, p_ok REAL, bgg_delta REAL, joint_p REAL)",
    ] {
        sqlx::query(ddl).execute(&mp_writer).await.unwrap();
    }

    let cfg_key_w = cfg_key.clone();
    let write_mp_gen = move |pool: &sqlx::SqlitePool, rev: i64| {
        let k = cfg_key_w.clone();
        let ax_j = axes_json.clone();
        let ai_j = ai_json.clone();
        let aud_j = aud_json.clone();
        let b_j = bayes_json.clone();
        let d_j = detail_json.clone();
        let pool = pool.clone();
        async move {
            let mut tx = pool.begin().await.unwrap();
            let tag = format!("gen-{rev}");
            sqlx::query(
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('schemaVersion', '4'), ('publishSeq', ?), ('model', ?)",
            )
            .bind(rev.to_string())
            .bind(&tag)
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query("DELETE FROM configs")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("INSERT INTO configs VALUES (?, ?, ?, 'open', 'ricochet', 'once-per-turn', 'draw2-pick1', 'know-how', 'self-or-perim', 'draw2-keep3', 'discard-blind-top', 'hijack3', 'white-only', 'flip-only', 'off', 'off', 'off', 'measured', 1, 1, 1, 85.0, 85.0, '[]', ?, ?, ?, ?, ?)")
                .bind(&k)
                .bind(&tag)
                .bind(&tag)
                .bind(&ax_j)
                .bind(&ai_j)
                .bind(&aud_j)
                .bind(&b_j)
                .bind(&d_j)
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("DELETE FROM target_curves")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("INSERT INTO target_curves VALUES (?, 2, 20, 32, 1, 84.0, 1.0, 82.0, 86.0, ?, 50.0, 1.0, 80.0, 85.0, 80.0, 84.0, 5.0, 0.95, 0.0, 85.0)")
                .bind(&k)
                .bind(rev as f64)
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
    };
    write_mp_gen(&mp_writer, 1).await;

    // 2. Solo WAL DB: writer atomically updates solo_runs.run_id + solo_scores.run_id + solo_evaluations.run_id + win_rate.
    let solo_db = tmp.path().join("solo-phase2.sqlite");
    let solo_writer = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&solo_db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
    for ddl in [
        "PRAGMA journal_mode = WAL;",
        "CREATE TABLE solo_runs (run_id TEXT, started_at TEXT, git_sha TEXT, host TEXT, games_per_tier INTEGER, notes TEXT)",
        "CREATE TABLE solo_configs (config_id TEXT, archetype TEXT, label TEXT, is_control INTEGER, config_json TEXT)",
        "CREATE TABLE solo_scores (run_id TEXT, config_id TEXT, total REAL, sk REAL, dr REAL, tn REAL, ae REAL, sf REAL, mn REAL, pass_phase0 INTEGER, notes TEXT)",
        "CREATE TABLE solo_evaluations (run_id TEXT, config_id TEXT, agent_tier TEXT, num_games INTEGER, win_rate REAL, avg_turns REAL, avg_progress_norm REAL, zero_exit_rate REAL, pure_rotary_rate REAL, stall_rotary_rate REAL, unique_coord_ratio REAL, charm_cmd_pick_rate REAL, charm_cmd_offer_rate REAL, sanctuary_use_rate REAL, clutch_rate REAL, walking_dead_frac REAL, avg_q_gap REAL, avg_max_no_progress REAL, min_power_pick_rate REAL, defeat_reasons_json TEXT, power_offered_json TEXT, power_picked_json TEXT, mode_metrics_json TEXT)",
        "CREATE TABLE solo_ablations (run_id TEXT, base_config_id TEXT, ablation_config_id TEXT, ablation_kind TEXT, win_rate_delta REAL, progress_delta REAL, policy_jsd REAL, num_seeds INTEGER)",
    ] {
        sqlx::query(ddl).execute(&solo_writer).await.unwrap();
    }
    let write_solo_gen = |pool: &sqlx::SqlitePool, rev: i64| {
        let pool = pool.clone();
        async move {
            let mut tx = pool.begin().await.unwrap();
            let rid = format!("run-{rev}");
            for sql in [
                "DELETE FROM solo_runs",
                "DELETE FROM solo_configs",
                "DELETE FROM solo_scores",
                "DELETE FROM solo_evaluations",
            ] {
                sqlx::query(sql).execute(&mut *tx).await.unwrap();
            }
            sqlx::query(
                "INSERT INTO solo_runs VALUES (?, '2026-12-28T00:00:00Z', 'sha', 'h', ?, 'n')",
            )
            .bind(&rid)
            .bind(rev)
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query("INSERT INTO solo_configs VALUES ('c1', 'patron-tour', ?, 0, '{}')")
                .bind(&rid)
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("INSERT INTO solo_scores VALUES (?, 'c1', 82.0, 80.0, 80.0, 80.0, 80.0, 80.0, 80.0, 1, 'ok')")
                .bind(&rid)
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("INSERT INTO solo_evaluations VALUES (?, 'c1', 'az', 64, 0.5, ?, 0.8, 0.01, 0.0, 0.0, 0.9, 0.4, 0.5, 0.3, 0.2, 0.05, 0.1, 2.0, 0.2, '{}', '[]', '[]', '{}')")
                .bind(&rid)
                .bind(rev as f64)
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
    };
    write_solo_gen(&solo_writer, 1).await;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_w = Arc::clone(&stop);
    let mp_w = mp_writer.clone();
    let solo_w = solo_writer.clone();
    let writer_task = tokio::spawn(async move {
        let mut rev = 2i64;
        while !stop_w.load(Ordering::Relaxed) && rev < 120 {
            write_mp_gen(&mp_w, rev).await;
            write_solo_gen(&solo_w, rev).await;
            rev += 1;
        }
    });

    let cfg = LabdConfig {
        data_dir: tmp.path().to_path_buf(),
        audience_dir: tmp.path().join("audience"),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let cache = LabdCache::new();
    for _ in 0..40 {
        let snap = load_rules_snapshot_cached(&cfg, &cache, None)
            .await
            .unwrap();
        let val: Value = serde_json::from_slice(&snap.raw_json).unwrap();
        let model = val["model"].as_str().unwrap();
        let rec_label = val["records"][0]["label"].as_str().unwrap();
        let curve_turns = val["initialDetails"][&cfg_key]["targetCurves"][0]["turns"]
            .as_f64()
            .unwrap() as i64;
        assert_eq!(
            rec_label, model,
            "meta.model ({model}) and configs.label ({rec_label}) must never tear"
        );
        assert_eq!(
            format!("gen-{curve_turns}"),
            model,
            "meta.model ({model}) and target_curves.turns ({curve_turns}) must never tear"
        );

        let tuner =
            load_tuner_neighborhood_cached(&cfg, &cache, std::slice::from_ref(&cfg_key), None)
                .await
                .unwrap();
        let t_label = tuner["records"][0]["label"].as_str().unwrap();
        let t_turns = tuner["details"][&cfg_key]["targetCurves"][0]["turns"]
            .as_f64()
            .unwrap() as i64;
        assert_eq!(
            format!("gen-{t_turns}"),
            t_label,
            "tuner configs.label ({t_label}) and target_curves.turns ({t_turns}) must never tear"
        );

        let solo = load_solo_dataset_cached(&cfg, &cache, Some("phase2"))
            .await
            .unwrap();
        let run_id = solo["run"]["runId"].as_str().unwrap();
        let cfg_label = solo["configs"][0]["label"].as_str().unwrap();
        let eval_turns = solo["configs"][0]["tiers"][0]["avgTurns"].as_f64().unwrap() as i64;
        assert_eq!(
            cfg_label, run_id,
            "solo_runs.run_id ({run_id}) and solo_configs.label ({cfg_label}) must never tear"
        );
        assert_eq!(
            format!("run-{eval_turns}"),
            run_id,
            "solo_runs.run_id ({run_id}) and solo_evaluations.avg_turns ({eval_turns}) must never tear"
        );
    }

    stop.store(true, Ordering::Relaxed);
    let _ = writer_task.await;
    mp_writer.close().await;
    solo_writer.close().await;
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn solo_response_bytes_cache_hits_and_invalidates_on_db_overlay_and_rules_report() {
    use lablife_labd::cache::LabdCache;
    use lablife_labd::config::write_json_atomic;
    use lablife_labd::solo::load_solo_dataset_bytes_cached;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    let tmp = make_tempdir("lablife-solo-bytes-cache");
    let aud_dir = tmp.path().join("audience");
    std::fs::create_dir_all(&aud_dir).unwrap();

    let v7_db = tmp.path().join("solo-v7-final.sqlite");
    let w5_db = tmp.path().join("solo-wave5.sqlite");
    seed_minimal_solo_db(&v7_db).await;
    seed_minimal_solo_db(&w5_db).await;

    let v3_cal = aud_dir.join("solo-cqr-v3-calibration.json");
    write_json_atomic(
        &v3_cal,
        &minimal_solo_cqr_calibration_fixture("solo-cqr-v3.0.0", 7.65),
    )
    .unwrap();
    let rules_report = tmp.path().join("solo-rules-report.json");
    write_json_atomic(
        &rules_report,
        &json!({ "title": "Solo Report v1", "updatedAt": "2026-12-27T00:00:00Z" }),
    )
    .unwrap();

    let cfg = LabdConfig {
        data_dir: tmp.path().to_path_buf(),
        audience_dir: aud_dir.clone(),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let cache = LabdCache::new();

    // 1. Cold load + verified zero-copy Bytes cache hit across multiple dataset keys.
    let v7_first = load_solo_dataset_bytes_cached(&cfg, &cache, Some("v7"))
        .await
        .unwrap();
    let v7_second = load_solo_dataset_bytes_cached(&cfg, &cache, Some("v7"))
        .await
        .unwrap();
    assert_eq!(
        v7_first.as_ptr(),
        v7_second.as_ptr(),
        "second warm /api/solo?dataset=v7 call must return the cached Bytes buffer without re-serializing"
    );
    let v7_val: Value = serde_json::from_slice(&v7_first).unwrap();
    assert_eq!(v7_val["dataset"], "v7");
    assert_eq!(v7_val["configs"][0]["label"], "v7-wake/champ");
    assert_eq!(v7_val["rulesReport"]["title"], "Solo Report v1");
    assert_eq!(
        v7_val["audienceByVariant"]["v7-wake/champ"]["unifiedSoloBgg"],
        7.65
    );

    // Loading another dataset caches it independently without evicting v7.
    let w5_first = load_solo_dataset_bytes_cached(&cfg, &cache, Some("wave5"))
        .await
        .unwrap();
    let w5_second = load_solo_dataset_bytes_cached(&cfg, &cache, Some("wave5"))
        .await
        .unwrap();
    assert_eq!(w5_first.as_ptr(), w5_second.as_ptr());
    let v7_still_cached = load_solo_dataset_bytes_cached(&cfg, &cache, Some("v7"))
        .await
        .unwrap();
    assert_eq!(v7_first.as_ptr(), v7_still_cached.as_ptr());

    // 2. Live invalidation on solo-rules-report.json mutation.
    write_json_atomic(
        &rules_report,
        &json!({ "title": "Solo Report v2", "updatedAt": "2026-12-28T00:00:00Z" }),
    )
    .unwrap();
    let after_report = load_solo_dataset_bytes_cached(&cfg, &cache, Some("v7"))
        .await
        .unwrap();
    assert_ne!(v7_first.as_ptr(), after_report.as_ptr());
    let after_report_val: Value = serde_json::from_slice(&after_report).unwrap();
    assert_eq!(after_report_val["rulesReport"]["title"], "Solo Report v2");
    let after_report_hit = load_solo_dataset_bytes_cached(&cfg, &cache, Some("v7"))
        .await
        .unwrap();
    assert_eq!(after_report.as_ptr(), after_report_hit.as_ptr());

    // 3. Live invalidation on calibration overlay mutation.
    write_json_atomic(
        &v3_cal,
        &minimal_solo_cqr_calibration_fixture("solo-cqr-v3.0.0", 7.91),
    )
    .unwrap();
    let after_overlay = load_solo_dataset_bytes_cached(&cfg, &cache, Some("v7"))
        .await
        .unwrap();
    assert_ne!(after_report.as_ptr(), after_overlay.as_ptr());
    let after_overlay_val: Value = serde_json::from_slice(&after_overlay).unwrap();
    assert_eq!(
        after_overlay_val["audienceByVariant"]["v7-wake/champ"]["unifiedSoloBgg"],
        7.91
    );

    // 4. Live invalidation on active solo-v7-final.sqlite WAL mutation.
    let v7_writer = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&v7_db))
        .await
        .unwrap();
    sqlx::query("PRAGMA journal_mode = WAL;")
        .execute(&v7_writer)
        .await
        .unwrap();
    sqlx::query("UPDATE solo_configs SET label = 'v7-wake/champ-live-2' WHERE config_id = 'cfg-1'")
        .execute(&v7_writer)
        .await
        .unwrap();
    sqlx::query("UPDATE solo_scores SET total = 91.5 WHERE config_id = 'cfg-1'")
        .execute(&v7_writer)
        .await
        .unwrap();
    v7_writer.close().await;

    let after_v7_db = load_solo_dataset_bytes_cached(&cfg, &cache, Some("v7"))
        .await
        .unwrap();
    assert_ne!(after_overlay.as_ptr(), after_v7_db.as_ptr());
    let after_v7_val: Value = serde_json::from_slice(&after_v7_db).unwrap();
    assert_eq!(after_v7_val["configs"][0]["label"], "v7-wake/champ-live-2");
    assert_eq!(after_v7_val["configs"][0]["score"]["total"], 91.5);

    // 5. Live invalidation on secondary wave DB (solo-wave5.sqlite) reflected in v7 convergence.
    let w5_writer = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&w5_db))
        .await
        .unwrap();
    sqlx::query("PRAGMA journal_mode = WAL;")
        .execute(&w5_writer)
        .await
        .unwrap();
    sqlx::query("UPDATE solo_configs SET label = 'w5-wake/upgraded' WHERE config_id = 'cfg-1'")
        .execute(&w5_writer)
        .await
        .unwrap();
    sqlx::query("UPDATE solo_scores SET total = 88.25 WHERE config_id = 'cfg-1'")
        .execute(&w5_writer)
        .await
        .unwrap();
    w5_writer.close().await;

    let after_w5_db = load_solo_dataset_bytes_cached(&cfg, &cache, Some("v7"))
        .await
        .unwrap();
    assert_ne!(after_v7_db.as_ptr(), after_w5_db.as_ptr());
    let after_w5_val: Value = serde_json::from_slice(&after_w5_db).unwrap();
    let wake_conv = after_w5_val["convergenceByArchetype"]["usurpers-wake"]
        .as_array()
        .unwrap();
    let w5_pt = wake_conv
        .iter()
        .find(|p| p["waveKey"] == "wave5")
        .expect("wave5 convergence point");
    assert_eq!(w5_pt["bestConfigLabel"], "w5-wake/upgraded");
    assert_eq!(w5_pt["bestTotal"], 88.25);

    // 6. Live invalidation when a brand-new solo DB appears on disk.
    seed_minimal_solo_db(&tmp.path().join("solo-wave55.sqlite")).await;
    let after_new_db = load_solo_dataset_bytes_cached(&cfg, &cache, Some("v7"))
        .await
        .unwrap();
    assert_ne!(after_w5_db.as_ptr(), after_new_db.as_ptr());
    let after_new_val: Value = serde_json::from_slice(&after_new_db).unwrap();
    let avail: Vec<&str> = after_new_val["availableDatasets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        avail.contains(&"wave55"),
        "expected newly added solo-wave55.sqlite in availableDatasets: {avail:?}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn overview_bytes_cache_hits_and_invalidates_on_all_dynamic_inputs() {
    use lablife_labd::api::overview::{enqueue_priority_batch, load_overview_bytes_cached};
    use lablife_labd::api::rater::save_human_role_rating;
    use lablife_labd::cache::LabdCache;
    use lablife_labd::config::write_json_atomic;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    let tmp = make_tempdir("lablife-overview-bytes-cache");
    let aud_dir = tmp.path().join("audience");
    std::fs::create_dir_all(&aud_dir).unwrap();

    // Seed mp-sweep.sqlite (WAL mode).
    let mp_db = tmp.path().join("mp-sweep.sqlite");
    let mp_writer = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&mp_db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
    let ax = lablife_audience::RulesetAxes {
        board: "open".to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        ..Default::default()
    };
    let cfg_key = lablife_lab::surrogate::format_opt_config_key(&ax);
    let axes_json = serde_json::to_string(&ax).unwrap();
    let ai_json = json!({ "eb5": 84.0, "eb246": 84.0, "raw": 84.0, "avgN": 32 }).to_string();
    let aud_json = json!({ "coalition": 7.4, "cqrBgg": 7.4, "bggNorm100": 88.0 }).to_string();
    let bayes_json = json!({ "source": "measured" }).to_string();
    let detail_json = json!({ "key": cfg_key, "cells": [] }).to_string();

    for ddl in [
        "PRAGMA journal_mode = WAL;",
        "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
        "CREATE TABLE configs (key TEXT PRIMARY KEY, id TEXT, label TEXT, board TEXT, hazard_move TEXT, fresh_hex TEXT, goal_swap TEXT, sanctuary_slot TEXT, sanctuary_mode TEXT, luck TEXT, philosophy_mode TEXT, command TEXT, stealth_mode TEXT, charm_mode TEXT, chapters_mode TEXT, side_hustle_mode TEXT, greed_reinvention TEXT, source TEXT, coherent INTEGER, ok_all INTEGER, joint_pareto_std INTEGER, joint_score REAL, joint_score_5p REAL, tags_json TEXT, axes_json TEXT, ai_json TEXT, audience_summary_json TEXT, bayes_json TEXT, detail_json TEXT)",
    ] {
        sqlx::query(ddl).execute(&mp_writer).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO meta (key, value) VALUES ('schemaVersion', '4'), ('publishSeq', '1'), ('model', 'mp-v1'), ('bayesianRunJson', ?)",
    )
    .bind(json!({ "topConfigKey": cfg_key }).to_string())
    .execute(&mp_writer)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO configs VALUES (?, 'c1', 'initial-label', 'open', 'ricochet', 'once-per-turn', 'draw2-pick1', 'know-how', 'self-or-perim', 'draw2-keep3', 'discard-blind-top', 'hijack3', 'white-only', 'flip-only', 'off', 'off', 'off', 'measured', 1, 1, 1, 85.0, 85.0, '[]', ?, ?, ?, ?, ?)",
    )
    .bind(&cfg_key)
    .bind(&axes_json)
    .bind(&ai_json)
    .bind(&aud_json)
    .bind(&bayes_json)
    .bind(&detail_json)
    .execute(&mp_writer)
    .await
    .unwrap();

    // Seed priority-requests.json, sweep-config.json, sweep-status.json, solo-rules-report.json,
    // role audit, browser backup, ratings store, and icon permutation study.
    let sweep_cfg_path = tmp.path().join("sweep-config.json");
    write_json_atomic(
        &sweep_cfg_path,
        &json!({ "schemaVersion": 1, "sampler": { "batchGames": 1900 } }),
    )
    .unwrap();
    let sweep_status_path = tmp.path().join("sweep-status.json");
    write_json_atomic(&sweep_status_path, &json!({ "phase": "running" })).unwrap();
    let solo_report_path = tmp.path().join("solo-rules-report.json");
    write_json_atomic(&solo_report_path, &json!({ "title": "Solo v1" })).unwrap();
    let role_audit_path = aud_dir.join("all-120-roles-deck-audit.json");
    write_json_atomic(
        &role_audit_path,
        &json!({ "ranked120": [{ "deckComposite100": 80.0 }] }),
    )
    .unwrap();
    let browser_state_path = aud_dir.join("user-role-selections-live.json");
    write_json_atomic(
        &browser_state_path,
        &json!({ "savedAt": "2026-12-27T00:00:00Z", "chosenOption": { "c1": 1 } }),
    )
    .unwrap();
    let icons_path = aud_dir.join("icon-permutation-study.json");
    write_json_atomic(
        &icons_path,
        &json!({
            "totalCandidates": 16,
            "candidates": [{ "id": "lust-1", "power": "lust", "title": "Flame v1", "svgPathD": "M0 0", "totalScore100": 80.0, "rankWithinPower": 1 }],
            "mikeWorkingSelection": { "lust": "lust-1" },
            "rankedSets": []
        }),
    )
    .unwrap();

    let cfg = LabdConfig {
        data_dir: tmp.path().to_path_buf(),
        audience_dir: aud_dir.clone(),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let cache = LabdCache::new();

    // 1. Cold load + verified zero-copy Bytes cache hit.
    let first = load_overview_bytes_cached(&cfg, &cache, None)
        .await
        .unwrap();
    let second = load_overview_bytes_cached(&cfg, &cache, None)
        .await
        .unwrap();
    assert_eq!(
        first.as_ptr(),
        second.as_ptr(),
        "second warm /api/overview call must hit cached Bytes without re-serializing"
    );
    let v0: Value = serde_json::from_slice(&first).unwrap();
    assert_eq!(v0["ruleset"]["model"], "mp-v1");
    assert_eq!(v0["sweep"]["pendingPriorityCount"], 0);
    assert_eq!(v0["sweep"]["config"]["sampler"]["batchGames"], 1900);
    assert_eq!(v0["sweep"]["status"]["phase"], "running");
    assert_eq!(v0["audience"]["roles"]["meanScore"], 80.0);
    assert_eq!(v0["audience"]["roles"]["backupEditedCount"], 1);
    assert_eq!(v0["audience"]["icons"]["totalCandidates"], 16);
    assert_eq!(v0["rater"]["totalRatings"], 0);
    let initial_rules_reports = v0["reports"]["rulesCount"].as_u64().unwrap();
    assert_eq!(initial_rules_reports, 1);

    // 2. Mutate priority-requests.json -> invalidates immediately.
    enqueue_priority_batch(
        &cfg,
        &[json!({
            "axes": serde_json::to_value(&ax).unwrap(),
            "players": 3,
            "target": 18,
            "minGames": 16
        })],
    )
    .unwrap();
    let after_prio = load_overview_bytes_cached(&cfg, &cache, None)
        .await
        .unwrap();
    assert_ne!(first.as_ptr(), after_prio.as_ptr());
    let v_prio: Value = serde_json::from_slice(&after_prio).unwrap();
    assert_eq!(v_prio["sweep"]["pendingPriorityCount"], 1);
    let after_prio_hit = load_overview_bytes_cached(&cfg, &cache, None)
        .await
        .unwrap();
    assert_eq!(after_prio.as_ptr(), after_prio_hit.as_ptr());

    // 3. Mutate sweep-config.json -> invalidates immediately.
    write_json_atomic(
        &sweep_cfg_path,
        &json!({ "schemaVersion": 1, "sampler": { "batchGames": 2400 } }),
    )
    .unwrap();
    let after_sweep_cfg = load_overview_bytes_cached(&cfg, &cache, None)
        .await
        .unwrap();
    assert_ne!(after_prio.as_ptr(), after_sweep_cfg.as_ptr());
    let v_sc: Value = serde_json::from_slice(&after_sweep_cfg).unwrap();
    assert_eq!(v_sc["sweep"]["config"]["sampler"]["batchGames"], 2400);

    // 4. Mutate sweep-status.json -> invalidates immediately.
    write_json_atomic(&sweep_status_path, &json!({ "phase": "complete" })).unwrap();
    let after_status = load_overview_bytes_cached(&cfg, &cache, None)
        .await
        .unwrap();
    let v_st: Value = serde_json::from_slice(&after_status).unwrap();
    assert_eq!(v_st["sweep"]["status"]["phase"], "complete");

    // 5. Mutate mp-sweep.sqlite (WAL commit advancing publishSeq + model + candidate label).
    sqlx::query(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('publishSeq', '2'), ('model', 'mp-v2-live')",
    )
    .execute(&mp_writer)
    .await
    .unwrap();
    sqlx::query("UPDATE configs SET label = 'updated-label' WHERE key = ?")
        .bind(&cfg_key)
        .execute(&mp_writer)
        .await
        .unwrap();
    let after_mp = load_overview_bytes_cached(&cfg, &cache, None)
        .await
        .unwrap();
    let v_mp: Value = serde_json::from_slice(&after_mp).unwrap();
    assert_eq!(v_mp["ruleset"]["model"], "mp-v2-live");
    assert_eq!(v_mp["ruleset"]["candidates"][0]["label"], "updated-label");

    // 6. Mutate solo-rules-report.json (remove -> rulesCount drops; re-add -> restores).
    std::fs::remove_file(&solo_report_path).unwrap();
    let after_solo_del = load_overview_bytes_cached(&cfg, &cache, None)
        .await
        .unwrap();
    let v_sd: Value = serde_json::from_slice(&after_solo_del).unwrap();
    assert_eq!(v_sd["reports"]["rulesCount"], initial_rules_reports - 1);
    write_json_atomic(&solo_report_path, &json!({ "title": "Solo v2" })).unwrap();
    let after_solo_add = load_overview_bytes_cached(&cfg, &cache, None)
        .await
        .unwrap();
    let v_sa: Value = serde_json::from_slice(&after_solo_add).unwrap();
    assert_eq!(v_sa["reports"]["rulesCount"], initial_rules_reports);

    // 7. Mutate roles audit, browser backup (user-role-selections-live.json), ratings, and icons.
    write_json_atomic(
        &role_audit_path,
        &json!({ "ranked120": [{ "deckComposite100": 92.0 }] }),
    )
    .unwrap();
    let v_role: Value = serde_json::from_slice(
        &load_overview_bytes_cached(&cfg, &cache, None)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(v_role["audience"]["roles"]["meanScore"], 92.0);

    write_json_atomic(
        &browser_state_path,
        &json!({ "savedAt": "2026-12-28T00:00:00Z", "chosenOption": { "c1": 1, "c2": 2 } }),
    )
    .unwrap();
    let v_bak: Value = serde_json::from_slice(
        &load_overview_bytes_cached(&cfg, &cache, None)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(v_bak["audience"]["roles"]["backupEditedCount"], 2);

    save_human_role_rating(
        &cfg,
        &json!({
            "raterName": "Mike",
            "roleKey": "r1",
            "cardId": "c1",
            "flatName": "The Architect",
            "rating1To5": 5
        }),
    )
    .unwrap();
    let v_rat: Value = serde_json::from_slice(
        &load_overview_bytes_cached(&cfg, &cache, None)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(v_rat["rater"]["totalRatings"], 1);

    write_json_atomic(
        &icons_path,
        &json!({
            "totalCandidates": 32,
            "candidates": [{ "id": "lust-2", "power": "lust", "title": "Flame v2", "svgPathD": "M0 0", "totalScore100": 88.0, "rankWithinPower": 1 }],
            "mikeWorkingSelection": { "lust": "lust-2" },
            "rankedSets": []
        }),
    )
    .unwrap();
    let v_ico: Value = serde_json::from_slice(
        &load_overview_bytes_cached(&cfg, &cache, None)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(v_ico["audience"]["icons"]["totalCandidates"], 32);

    mp_writer.close().await;
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn cold_rules_snapshot_offloads_parse_and_serialization_without_stalling_single_worker() {
    use lablife_labd::cache::LabdCache;
    use lablife_labd::rules::load_rules_snapshot_arc_cached;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let tmp = make_tempdir("lablife-rules-blocking-offload");

        let mp_db = tmp.path().join("mp-sweep.sqlite");
        let writer = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(&mp_db)
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        for ddl in [
            "PRAGMA journal_mode = WAL;",
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
            "CREATE TABLE configs (key TEXT PRIMARY KEY, id TEXT, label TEXT, board TEXT, hazard_move TEXT, fresh_hex TEXT, goal_swap TEXT, sanctuary_slot TEXT, sanctuary_mode TEXT, luck TEXT, philosophy_mode TEXT, command TEXT, stealth_mode TEXT, charm_mode TEXT, chapters_mode TEXT, side_hustle_mode TEXT, greed_reinvention TEXT, source TEXT, coherent INTEGER, ok_all INTEGER, joint_pareto_std INTEGER, joint_score REAL, joint_score_5p REAL, tags_json TEXT, axes_json TEXT, ai_json TEXT, audience_summary_json TEXT, bayes_json TEXT, detail_json TEXT)",
        ] {
            sqlx::query(ddl).execute(&writer).await.unwrap();
        }
        let ax = lablife_audience::RulesetAxes::default();
        let axes_json = serde_json::to_string(&ax).unwrap();
        let ai_json = json!({ "eb5": 84.0, "eb246": 84.0, "raw": 84.0, "avgN": 32 }).to_string();
        let aud_json =
            json!({ "coalition": 7.4, "cqrBgg": 7.4, "bggNorm100": 88.0 }).to_string();
        let bayes_json = json!({ "source": "measured" }).to_string();
        let top_key = "cfg-0000".to_owned();
        let mut tx = writer.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO meta (key, value) VALUES ('schemaVersion', '4'), ('publishSeq', '1'), ('model', 'offload-test'), ('bayesianRunJson', ?)",
        )
        .bind(json!({ "topConfigKey": top_key }).to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
        for i in 0..800u32 {
            let k = format!("cfg-{i:04}");
            let det = json!({ "key": k, "cells": [] }).to_string();
            sqlx::query(
                "INSERT INTO configs VALUES (?, ?, ?, 'open', 'stop', 'off', 'blind-top', 'know-how', 'self-or-perim', 'draw3-keep3', 'discard-blind-top', 'hijack3', 'white-only', 'flip-only', 'off', 'off', 'off', 'measured', 1, 1, 0, ?, ?, '[]', ?, ?, ?, ?, ?)",
            )
            .bind(&k)
            .bind(&k)
            .bind(&k)
            .bind(80.0 + f64::from(i) * 0.001)
            .bind(80.0 + f64::from(i) * 0.001)
            .bind(&axes_json)
            .bind(&ai_json)
            .bind(&aud_json)
            .bind(&bayes_json)
            .bind(&det)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
        writer.close().await;

        let cfg = Arc::new(LabdConfig {
            data_dir: tmp.path().to_path_buf(),
            audience_dir: tmp.path().join("audience"),
            solo_dir: tmp.path().to_path_buf(),
            repo_root: tmp.path().to_path_buf(),
            static_dir: None,
        solo_cosmo_host: None,
        });
        let cache = Arc::new(LabdCache::new());

        let done = Arc::new(AtomicBool::new(false));
        let ticks = Arc::new(AtomicUsize::new(0));
        let done_t = Arc::clone(&done);
        let ticks_t = Arc::clone(&ticks);
        let ticker = tokio::spawn(async move {
            while !done_t.load(Ordering::Relaxed) {
                ticks_t.fetch_add(1, Ordering::Relaxed);
                tokio::task::yield_now().await;
            }
        });

        // Fire 4 concurrent cold requests on a 1-worker runtime: single-flight lock coalesces
        // rebuilds and blocking pool offloading lets the sibling async task make progress.
        let (r1, r2, r3, r4) = tokio::join!(
            load_rules_snapshot_arc_cached(&cfg, &cache, None),
            load_rules_snapshot_arc_cached(&cfg, &cache, None),
            load_rules_snapshot_arc_cached(&cfg, &cache, None),
            load_rules_snapshot_arc_cached(&cfg, &cache, None),
        );
        done.store(true, Ordering::Relaxed);
        ticker.await.unwrap();

        let s1 = r1.unwrap();
        let s2 = r2.unwrap();
        let s3 = r3.unwrap();
        let s4 = r4.unwrap();
        assert_eq!(s1.snap_id, s2.snap_id);
        assert_eq!(s1.snap_id, s3.snap_id);
        assert_eq!(s1.snap_id, s4.snap_id);
        assert!(
            ticks.load(Ordering::Relaxed) > 0,
            "single Tokio worker must stay unblocked during cold rules snapshot rebuild"
        );
        let parsed: Value = serde_json::from_slice(&s1.raw_json).unwrap();
        assert_eq!(parsed["records"].as_array().unwrap().len(), 500);
    });
}

#[tokio::test]
async fn labd_serves_loops_ablations_icons_studio_and_solo_rules_report_empty_and_populated() {
    use lablife_labd::config::write_json_atomic;
    use reqwest::StatusCode;

    let tmp = make_tempdir("lablife-four-endpoints");
    let cfg = LabdConfig {
        data_dir: tmp.path().to_path_buf(),
        audience_dir: tmp.path().join("audience"),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let state = LabdState::init(cfg).await.unwrap();
    let app = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let base = format!("http://{addr}");

    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    // =========================================================================
    // Phase 1: Empty / Missing fixtures
    // =========================================================================

    // 1a. GET /api/loops (missing loops.json)
    let loops_empty_res = client
        .get(format!("{base}/api/loops"))
        .send()
        .await
        .unwrap();
    assert_eq!(loops_empty_res.status(), StatusCode::OK);
    let loops_empty: Value = loops_empty_res.json().await.unwrap();
    assert_eq!(loops_empty["loops"], Value::Null);
    assert_eq!(loops_empty["loopsMtime"], Value::Null);
    assert_eq!(loops_empty["datasets"], json!([]));
    assert_eq!(loops_empty["dataDir"], tmp.path().display().to_string());

    // 2a. GET /api/ablations (missing ablations/index.json)
    let ab_empty_res = client
        .get(format!("{base}/api/ablations"))
        .send()
        .await
        .unwrap();
    assert_eq!(ab_empty_res.status(), StatusCode::OK);
    let ab_empty: Value = ab_empty_res.json().await.unwrap();
    assert_eq!(
        ab_empty,
        json!({ "ready": false, "updatedAt": null, "index": [], "experiments": [] })
    );

    // 3a. GET /api/icons/studio (missing permutation study & audits)
    let icons_empty_res = client
        .get(format!("{base}/api/icons/studio"))
        .send()
        .await
        .unwrap();
    assert_eq!(icons_empty_res.status(), StatusCode::OK);
    let icons_empty: Value = icons_empty_res.json().await.unwrap();
    assert_eq!(icons_empty["permutations"], Value::Null);
    assert_eq!(icons_empty["permutationsMtime"], Value::Null);
    assert_eq!(icons_empty["iconStudies"]["iconAudit"], Value::Null);
    assert_eq!(icons_empty["iconStudies"]["legibilityAudit"], Value::Null);

    // 4a. GET /api/solo/rules-report (missing solo-rules-report.json -> JSON null)
    let solo_rep_empty_res = client
        .get(format!("{base}/api/solo/rules-report"))
        .send()
        .await
        .unwrap();
    assert_eq!(solo_rep_empty_res.status(), StatusCode::OK);
    let solo_rep_empty: Value = solo_rep_empty_res.json().await.unwrap();
    assert_eq!(solo_rep_empty, Value::Null);

    // =========================================================================
    // Phase 2: Populated real fixtures
    // =========================================================================

    // 1b. Populate loops.json + manifest-discovered JSON dataset
    write_json_atomic(
        &tmp.path().join("loops.json"),
        &json!({
            "activeLoop": "v11-frontier",
            "cycles": [{ "id": "c-01", "status": "complete", "bestJoint": 89.4 }]
        }),
    )
    .unwrap();
    write_json_atomic(
        &tmp.path().join("extra-dataset.json"),
        &json!({ "rows": [1, 2, 3, 4] }),
    )
    .unwrap();

    let loops_pop: Value = client
        .get(format!("{base}/api/loops"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(loops_pop["loops"]["activeLoop"], "v11-frontier");
    assert_eq!(loops_pop["loops"]["cycles"][0]["id"], "c-01");
    assert!(loops_pop["loopsMtime"].is_string());
    let datasets = loops_pop["datasets"].as_array().unwrap();
    assert!(
        datasets
            .iter()
            .any(|d| d["file"] == "loops.json" && d["sizeLabel"].is_string()),
        "expected loops.json dataset with formatted sizeLabel: {datasets:?}"
    );
    assert!(
        datasets
            .iter()
            .any(|d| d["file"] == "extra-dataset.json" && d["sizeLabel"].is_string()),
        "expected extra-dataset.json dataset with formatted sizeLabel: {datasets:?}"
    );

    // 2b. Populate ablations/index.json + 2 valid experiments + 1 blocked traversal entry
    let ab_dir = tmp.path().join("ablations");
    std::fs::create_dir_all(&ab_dir).unwrap();
    write_json_atomic(
        &tmp.path().join("secret-outside.json"),
        &json!({ "leaked": true }),
    )
    .unwrap();
    write_json_atomic(
        &ab_dir.join("exp-turn-order.json"),
        &json!({ "id": "exp-turn-order", "deltaJoint": 1.42, "games": 240 }),
    )
    .unwrap();
    write_json_atomic(
        &ab_dir.join("exp-sanctuary.json"),
        &json!({ "id": "exp-sanctuary", "deltaJoint": 0.85, "games": 180 }),
    )
    .unwrap();
    write_json_atomic(
        &ab_dir.join("index.json"),
        &json!({
            "updatedAt": "2026-12-28T12:00:00Z",
            "experiments": [
                { "id": "exp-turn-order", "file": "exp-turn-order.json" },
                { "id": "exp-sanctuary", "file": "exp-sanctuary.json" },
                { "id": "escape-attempt", "file": "../secret-outside.json" }
            ]
        }),
    )
    .unwrap();

    let ab_pop: Value = client
        .get(format!("{base}/api/ablations"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ab_pop["ready"], true);
    assert_eq!(ab_pop["updatedAt"], "2026-12-28T12:00:00Z");
    assert_eq!(ab_pop["index"].as_array().unwrap().len(), 3);
    let exps = ab_pop["experiments"].as_array().unwrap();
    assert_eq!(
        exps.len(),
        2,
        "traversal entry must not be loaded: {exps:?}"
    );
    assert_eq!(exps[0]["id"], "exp-turn-order");
    assert_eq!(exps[1]["id"], "exp-sanctuary");

    // 3b. Populate icon-permutation-study.json + icon-system-audit.json + visual-legibility-audit.json
    let aud_dir = tmp.path().join("audience");
    std::fs::create_dir_all(&aud_dir).unwrap();
    write_json_atomic(
        &aud_dir.join("icon-system-audit.json"),
        &json!({ "version": 2, "minRotationalSep": 0.61 }),
    )
    .unwrap();
    write_json_atomic(
        &aud_dir.join("visual-legibility-audit.json"),
        &json!({ "passRate": 0.98, "testedDpi": 300 }),
    )
    .unwrap();
    write_json_atomic(
        &aud_dir.join("icon-permutation-study.json"),
        &json!({
            "generatedAt": "2026-12-28T12:30:00Z",
            "totalCandidates": 3,
            "candidatesPerPower": 2,
            "mikeWorkingSelection": { "lust": "lust-1", "logic": "logic-1" },
            "rankedSets": [{ "rank": 1, "iconsByPower": { "lust": "lust-1", "logic": "logic-1" } }],
            "candidates": [
                { "id": "lust-1", "power": "lust", "title": "Flame", "svgPathD": "M0 0 L1 1", "totalScore100": 92.5, "rankWithinPower": 1, "extraIgnored": "drop" },
                { "id": "logic-1", "power": "logic", "title": "Prism", "svgPathD": "M0 0 L2 2", "totalScore100": 90.0, "rankWithinPower": 1 },
                { "id": "logic-2", "power": "logic", "title": "Grid", "svgPathD": "M0 0 L3 3", "totalScore100": 84.0, "rankWithinPower": 2 }
            ]
        }),
    )
    .unwrap();

    // Default `/api/icons/studio` loads `lust` + deduplicated `setReferenced` (`lust-1`, `logic-1`)
    let icons_default: Value = client
        .get(format!("{base}/api/icons/studio"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(icons_default["permutationsMtime"].is_string());
    assert_eq!(icons_default["permutations"]["totalCandidates"], 3);
    assert_eq!(
        icons_default["permutations"]["loadedPowers"],
        json!(["lust"])
    );
    assert_eq!(
        icons_default["iconStudies"]["iconAudit"]["minRotationalSep"],
        0.61
    );
    assert_eq!(
        icons_default["iconStudies"]["legibilityAudit"]["testedDpi"],
        300
    );
    let default_ids: std::collections::HashSet<&str> = icons_default["permutations"]["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["id"].as_str())
        .collect();
    assert_eq!(
        default_ids,
        std::collections::HashSet::from(["lust-1", "logic-1"])
    );
    // Projected candidate strips unwhitelisted keys like `extraIgnored`
    assert!(
        icons_default["permutations"]["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c.get("extraIgnored").is_none())
    );

    // `?power=logic` loads `logic-2` alongside deduplicated `setReferenced` (`lust-1`, `logic-1`)
    let icons_logic: Value = client
        .get(format!("{base}/api/icons/studio?power=logic"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        icons_logic["permutations"]["loadedPowers"],
        json!(["logic"])
    );
    let logic_ids: std::collections::HashSet<&str> = icons_logic["permutations"]["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["id"].as_str())
        .collect();
    assert_eq!(
        logic_ids,
        std::collections::HashSet::from(["lust-1", "logic-1", "logic-2"])
    );

    // 4b. Populate solo-rules-report.json and verify both initial fetch and live cache invalidation
    let report_path = tmp.path().join("solo-rules-report.json");
    write_json_atomic(
        &report_path,
        &json!({
            "schemaVersion": 1,
            "wave": "wave55",
            "modes": ["the-other-you", "shadow-hunt", "usurpers-wake", "patron-tour"]
        }),
    )
    .unwrap();

    let solo_rep_v1: Value = client
        .get(format!("{base}/api/solo/rules-report"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(solo_rep_v1["wave"], "wave55");
    assert_eq!(solo_rep_v1["modes"].as_array().unwrap().len(), 4);

    // Atomically replace solo-rules-report.json and confirm StatFileCache serves the updated payload
    write_json_atomic(
        &report_path,
        &json!({
            "schemaVersion": 1,
            "wave": "v7-final",
            "modes": ["the-other-you", "shadow-hunt", "usurpers-wake", "patron-tour"],
            "verified": true
        }),
    )
    .unwrap();
    let solo_rep_v2: Value = client
        .get(format!("{base}/api/solo/rules-report"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(solo_rep_v2["wave"], "v7-final");
    assert_eq!(solo_rep_v2["verified"], true);

    handle.abort();
}

#[test]
fn details_and_tuner_synthesis_do_not_block_single_worker_health() {
    use lablife_lab::surrogate::{
        FeaturePlanDomains, METRIC_DEFAULTS, METRIC_NAMES, TargetRangeConfig,
        build_feature_plan_spec, format_opt_config_key, pack_beta_f32, pack_cov_upper_f32,
    };
    use lablife_store::mp::{SqliteConfigRow, SqliteSurrogateRow, SweepSqliteWriter};
    use reqwest::StatusCode;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let tmp = make_tempdir("lablife-synth-single-worker");
        let db_path = tmp.path().join("mp-sweep.sqlite");
        let fp = build_feature_plan_spec(
            &FeaturePlanDomains::default(),
            TargetRangeConfig {
                min: 12,
                max: 22,
                coarse_step: 1,
            },
        );
        let dim = fp.dim;
        let fp_json = serde_json::to_string(&fp).unwrap();
        let mut surrogates = Vec::new();
        for p in [2i32, 3, 4, 5] {
            for (mi, &name) in METRIC_NAMES.iter().enumerate() {
                let mut beta = vec![0.0; dim];
                beta[0] = METRIC_DEFAULTS[mi];
                if dim > 2 {
                    beta[1] = 0.08;
                    beta[2] = -0.02;
                }
                let cov = vec![0.0; dim * dim];
                surrogates.push(SqliteSurrogateRow {
                    players: p,
                    metric: name.to_owned(),
                    dim: dim as i32,
                    n_obs: 32,
                    tau2: 0.01,
                    grand_mean: METRIC_DEFAULTS[mi],
                    beta_f32: pack_beta_f32(&beta),
                    cov_upper_f32: Some(pack_cov_upper_f32(&cov, dim)),
                });
            }
        }
        let base_axes = lablife_audience::RulesetAxes {
            board: "open".to_owned(),
            hazard_move: "ricochet".to_owned(),
            fresh_hex: "once-per-turn".to_owned(),
            goal_swap: "draw2-pick1".to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: "self-or-perim".to_owned(),
            luck: "draw2-keep3".to_owned(),
            philosophy_mode: "discard-blind-top".to_owned(),
            command: "hijack3".to_owned(),
            stealth_mode: "white-only".to_owned(),
            charm_mode: "flip-only".to_owned(),
            chapters_mode: "off".to_owned(),
            side_hustle_mode: "off".to_owned(),
            greed_reinvention: "off".to_owned(),
            ..Default::default()
        };
        let mat_key = format_opt_config_key(&base_axes);
        let mat_row = SqliteConfigRow {
            key: mat_key.clone(),
            id: "cfg-mat".to_owned(),
            label: "Mat".to_owned(),
            board: "open".to_owned(),
            hazard_move: "ricochet".to_owned(),
            fresh_hex: "once-per-turn".to_owned(),
            goal_swap: "draw2-pick1".to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: "self-or-perim".to_owned(),
            luck: "draw2-keep3".to_owned(),
            philosophy_mode: "discard-blind-top".to_owned(),
            command: "hijack3".to_owned(),
            stealth_mode: "white-only".to_owned(),
            charm_mode: "flip-only".to_owned(),
            chapters_mode: "off".to_owned(),
            side_hustle_mode: "off".to_owned(),
            greed_reinvention: "off".to_owned(),
            target_seg: "opt".to_owned(),
            source: "measured",
            coherent: 1,
            ok_all: 1,
            joint_pareto_std: 1,
            avg_n: 32,
            eb246: 82.0,
            eb5: 84.0,
            raw_ai: 84.0,
            coalition: 7.6,
            joint_score: 85.0,
            joint_score_5p: 85.0,
            loss_pct: 8.0,
            ded: 0.1,
            teach_min: 5.0,
            acq_score: 0.5,
            tags_json: "[]".to_owned(),
            axes_json: serde_json::to_string(&base_axes).unwrap(),
            ai_json: json!({ "eb5": 84.0, "avgN": 32.0, "turns": 38.0, "p95": 58.0 }).to_string(),
            audience_summary_json: json!({ "coalition": 7.6, "cqrBgg": 7.6, "bggNorm100": 92.0 })
                .to_string(),
            bayes_json: json!({ "source": "measured" }).to_string(),
            detail_json: json!({ "key": mat_key, "cells": [] }).to_string(),
        };

        let mut writer = SweepSqliteWriter::open(&db_path).await.unwrap();
        writer
            .publish_snapshot(
                &[
                    ("featurePlanJson", fp_json),
                    ("model", "single-worker-test".to_owned()),
                ],
                &[mat_row],
                &surrogates,
                &[],
                false,
            )
            .await
            .unwrap();
        drop(writer);

        // Build 16 distinct unmaterialized keys spanning multiple v13 axes.
        let mut unmat_keys = Vec::new();
        for board in ["open", "pm18"] {
            for hm in ["stop", "ricochet"] {
                for st in ["white-only", "local-teleport"] {
                    for cmd in ["hijack3", "canon3"] {
                        let mut ax = base_axes.clone();
                        ax.board = board.to_owned();
                        ax.hazard_move = hm.to_owned();
                        ax.stealth_mode = st.to_owned();
                        ax.command = cmd.to_owned();
                        let k = format_opt_config_key(&ax);
                        if k != mat_key {
                            unmat_keys.push(k);
                        }
                    }
                }
            }
        }
        assert_eq!(unmat_keys.len(), 15);

        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let cfg = LabdConfig {
            data_dir: tmp.path().to_path_buf(),
            audience_dir: tmp.path().join("audience"),
            solo_dir: tmp.path().to_path_buf(),
            repo_root,
            static_dir: None,
            solo_cosmo_host: None,
        };
        let state = LabdState::init(cfg).await.unwrap();
        let app = build_router(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();

        // Warm TCP connection & CQR model before timing single-worker non-blocking health.
        let warm_ok = client
            .get(format!("{base}/api/health"))
            .send()
            .await
            .unwrap();
        assert_eq!(warm_ok.status(), StatusCode::OK);

        // 1. POST /api/rules/details (16 unmaterialized keys) concurrent with /api/health & ticks.
        let done = Arc::new(AtomicBool::new(false));
        let ticks = Arc::new(AtomicUsize::new(0));
        let done_t = Arc::clone(&done);
        let ticks_t = Arc::clone(&ticks);
        let ticker = tokio::spawn(async move {
            while !done_t.load(Ordering::Relaxed) {
                ticks_t.fetch_add(1, Ordering::Relaxed);
                tokio::task::yield_now().await;
            }
        });
        let client_h = client.clone();
        let health_url = format!("{base}/api/health");
        let details_fut = client
            .post(format!("{base}/api/rules/details"))
            .json(&json!({ "keys": unmat_keys }))
            .send();
        let health_fut = async move {
            tokio::task::yield_now().await;
            let t0 = Instant::now();
            let res = client_h.get(&health_url).send().await.unwrap();
            (res.status(), t0.elapsed())
        };
        let (details_res, (health_status, health_elapsed)) = tokio::join!(details_fut, health_fut);
        done.store(true, Ordering::Relaxed);
        ticker.await.unwrap();

        assert_eq!(health_status, StatusCode::OK);
        assert!(
            health_elapsed < Duration::from_secs(2),
            "health must respond promptly during details synthesis, took {health_elapsed:?}"
        );
        assert!(
            ticks.load(Ordering::Relaxed) > 0,
            "single Tokio worker must remain unblocked during POST /api/rules/details synthesis"
        );
        let det_resp = details_res.unwrap();
        assert_eq!(det_resp.status(), StatusCode::OK);
        let det_body: Value = det_resp.json().await.unwrap();
        for k in &unmat_keys {
            let entry = det_body
                .get(k)
                .unwrap_or_else(|| panic!("missing synthesized detail for key {k}"));
            let curves = entry["targetCurves"].as_array().unwrap();
            assert!(!curves.is_empty(), "expected targetCurves for {k}");
            assert!(
                curves.iter().any(|c| c["bggDelta"].is_number()),
                "expected CQR bggDelta in synthesized targetCurves for {k}"
            );
        }

        // 2. POST /api/rules/tuner (4 unmaterialized focusKeys) concurrent with /api/health & ticks,
        //    plus deterministic synthesizedKeys ordering across repeated calls.
        let focus4: Vec<String> = unmat_keys.iter().take(4).cloned().collect();
        let done2 = Arc::new(AtomicBool::new(false));
        let ticks2 = Arc::new(AtomicUsize::new(0));
        let done2_t = Arc::clone(&done2);
        let ticks2_t = Arc::clone(&ticks2);
        let ticker2 = tokio::spawn(async move {
            while !done2_t.load(Ordering::Relaxed) {
                ticks2_t.fetch_add(1, Ordering::Relaxed);
                tokio::task::yield_now().await;
            }
        });
        let client_h2 = client.clone();
        let health_url2 = format!("{base}/api/health");
        let tuner_fut = client
            .post(format!("{base}/api/rules/tuner"))
            .json(&json!({ "focusKeys": focus4 }))
            .send();
        let health_fut2 = async move {
            tokio::task::yield_now().await;
            let t0 = Instant::now();
            let res = client_h2.get(&health_url2).send().await.unwrap();
            (res.status(), t0.elapsed())
        };
        let (tuner_res, (h2_status, h2_elapsed)) = tokio::join!(tuner_fut, health_fut2);
        done2.store(true, Ordering::Relaxed);
        ticker2.await.unwrap();

        assert_eq!(h2_status, StatusCode::OK);
        assert!(
            h2_elapsed < Duration::from_secs(2),
            "health must respond promptly during tuner synthesis, took {h2_elapsed:?}"
        );
        assert!(
            ticks2.load(Ordering::Relaxed) > 0,
            "single Tokio worker must remain unblocked during POST /api/rules/tuner synthesis"
        );
        let tuner_resp = tuner_res.unwrap();
        assert_eq!(tuner_resp.status(), StatusCode::OK);
        let tuner_body1: Value = tuner_resp.json().await.unwrap();
        let synth1 = tuner_body1["synthesizedKeys"].as_array().unwrap();
        assert!(synth1.len() > 4, "expected >4 synthesized tuner keys");
        for fk in &focus4 {
            assert!(
                tuner_body1["details"].get(fk).is_some(),
                "expected synthesized focus detail for {fk}"
            );
        }

        let tuner_body2: Value = client
            .post(format!("{base}/api/rules/tuner"))
            .json(&json!({ "focusKeys": focus4 }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            tuner_body1["synthesizedKeys"], tuner_body2["synthesizedKeys"],
            "parallel Rayon tuner synthesis must collect keys in deterministic order"
        );

        server_handle.abort();
    });
}

#[tokio::test]
async fn repo_audience_dir_edit_advances_manifest_rules_overview_and_manifest_screens() {
    use lablife_labd::config::write_json_atomic;
    use reqwest::StatusCode;

    let tmp = make_tempdir("lablife-repo-aud-livesync");
    let data_dir = tmp.path().join("data");
    let audience_dir = tmp.path().join("custom-audience");
    let fake_repo_root = tmp.path().join("fake-repo");
    let repo_aud_dir = fake_repo_root.join("data/audience");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::create_dir_all(&audience_dir).unwrap();
    std::fs::create_dir_all(&repo_aud_dir).unwrap();

    // Seed real CQR model exclusively in `repo_audience_dir` (distinct from data_dir/audience & audience_dir).
    let real_model_src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/audience/bgg-cqr-runtime-model.json");
    let repo_model_path = repo_aud_dir.join("bgg-cqr-runtime-model.json");
    let raw_model = std::fs::read_to_string(&real_model_src).unwrap();
    std::fs::write(&repo_model_path, &raw_model).unwrap();

    let cfg = LabdConfig {
        data_dir,
        audience_dir,
        solo_dir: tmp.path().join("solo"),
        repo_root: fake_repo_root,
        static_dir: None,
        solo_cosmo_host: None,
    };
    let state = LabdState::init(cfg).await.unwrap();
    let app = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let m1: Value = client
        .get(format!("{base}/api/manifest"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let rules_1 = m1["screens"]["rules"].as_str().unwrap().to_owned();
    let overview_1 = m1["screens"]["overview"].as_str().unwrap().to_owned();
    let manifest_1 = m1["screens"]["manifest"].as_str().unwrap().to_owned();
    assert!(
        m1["pages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["slug"] == "audience-calibration"),
        "repo_audience_dir calibration model must surface audience-calibration page"
    );

    // Edit `bgg-cqr-runtime-model.json` in `repo_audience_dir` (changing size + inode atomically).
    let mut edited_model: Value = serde_json::from_str(&raw_model).unwrap();
    edited_model["generatedAt"] = json!("2026-12-28T23:59:59.000Z");
    write_json_atomic(&repo_model_path, &edited_model).unwrap();

    let m2: Value = client
        .get(format!("{base}/api/manifest"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_ne!(
        m2["screens"]["rules"].as_str().unwrap(),
        rules_1,
        "editing repo_audience_dir CQR model must advance screens.rules"
    );
    assert_ne!(
        m2["screens"]["overview"].as_str().unwrap(),
        overview_1,
        "editing repo_audience_dir CQR model must advance screens.overview"
    );
    assert_ne!(
        m2["screens"]["manifest"].as_str().unwrap(),
        manifest_1,
        "editing repo_audience_dir CQR model must advance screens.manifest"
    );

    // Also verify adding a non-CQR frontier file (`bgg-cohorts.json`) in `repo_audience_dir`
    // advances `screens.manifest` and `screens.overview` and is detected by `/api/overview`.
    let manifest_2 = m2["screens"]["manifest"].as_str().unwrap().to_owned();
    let overview_2 = m2["screens"]["overview"].as_str().unwrap().to_owned();
    write_json_atomic(
        &repo_aud_dir.join("bgg-cohorts.json"),
        &json!({ "cohorts": [{ "id": "euro-strategy", "share": 0.42 }] }),
    )
    .unwrap();
    let m3: Value = client
        .get(format!("{base}/api/manifest"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_ne!(
        m3["screens"]["manifest"].as_str().unwrap(),
        manifest_2,
        "adding FRONTIER_AUDIENCE_FILES in repo_audience_dir must advance screens.manifest"
    );
    assert_ne!(
        m3["screens"]["overview"].as_str().unwrap(),
        overview_2,
        "adding FRONTIER_AUDIENCE_FILES in repo_audience_dir must advance screens.overview"
    );

    let ov_res = client
        .get(format!("{base}/api/overview"))
        .send()
        .await
        .unwrap();
    assert_eq!(ov_res.status(), StatusCode::OK);
    let ov: Value = ov_res.json().await.unwrap();
    assert!(
        ov["reports"]["rulesCount"].as_u64().unwrap_or(0) >= 1,
        "overview must count audience-calibration discovered in repo_audience_dir: {ov}"
    );

    handle.abort();
}

#[cfg(unix)]
#[tokio::test]
async fn role_job_manager_shutdown_kills_active_process_group_including_grandchildren() {
    use lablife_labd::jobs::RoleJobManager;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    let tmp = make_tempdir("lablife-job-shutdown-pgid");
    let fake_dir = tmp.path().join("target/release");
    std::fs::create_dir_all(&fake_dir).unwrap();

    let gc_pid_file = tmp.path().join("shutdown-grandchild.pid");
    let fake_bin = fake_dir.join("lablife-jury");
    let script = format!(
        r#"#!/bin/sh
sleep 30 &
echo $! > "{}"
sleep 30
exit 0
"#,
        gc_pid_file.display()
    );
    std::fs::write(&fake_bin, script).unwrap();
    std::fs::set_permissions(&fake_bin, std::fs::Permissions::from_mode(0o755)).unwrap();

    let cfg = LabdConfig {
        data_dir: tmp.path().join("data"),
        audience_dir: tmp.path().join("audience"),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let mgr = RoleJobManager::open_with_timeout(cfg, Duration::from_secs(30))
        .await
        .unwrap();

    // Enqueue 1 active job (spawns grandchild) + 1 queued job waiting behind `exec_lock`.
    let enq1 = mgr
        .enqueue_eval(&json!({ "cardId": "base-001", "customText": "shutdown-active" }))
        .await
        .unwrap();
    let enq2 = mgr
        .enqueue_eval(&json!({ "cardId": "base-002", "customText": "shutdown-queued" }))
        .await
        .unwrap();
    let job1_id = enq1["job"]["id"].as_str().unwrap().to_owned();
    let job2_id = enq2["job"]["id"].as_str().unwrap().to_owned();

    // Wait for grandchild PID file to appear and confirm it is alive.
    let mut gc_pid: Option<i32> = None;
    for _ in 0..80 {
        if let Ok(s) = std::fs::read_to_string(&gc_pid_file)
            && let Ok(pid) = s.trim().parse::<i32>()
        {
            gc_pid = Some(pid);
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let gc_pid = gc_pid.expect("timed out waiting for shutdown grandchild pid file");
    assert!(
        std::process::Command::new("kill")
            .args(["-0", &gc_pid.to_string()])
            .status()
            .unwrap()
            .success(),
        "grandchild {gc_pid} must be alive before RoleJobManager::shutdown()"
    );

    // Shut down manager: must kill child + grandchild process group and mark all active/queued jobs interrupted.
    mgr.shutdown().await;

    let mut alive = true;
    for _ in 0..40 {
        let st = std::process::Command::new("kill")
            .args(["-0", &gc_pid.to_string()])
            .status()
            .unwrap();
        if !st.success() {
            alive = false;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    if alive {
        let _ = std::process::Command::new("kill")
            .args(["-KILL", &gc_pid.to_string()])
            .status();
    }
    assert!(
        !alive,
        "grandchild process {gc_pid} must be terminated by RoleJobManager::shutdown()"
    );

    let snap = mgr.list_snapshot(10).await.unwrap();
    assert!(snap["worker"]["currentJobId"].is_null());
    let jobs = snap["jobs"].as_array().unwrap();
    for jid in [&job1_id, &job2_id] {
        let job = jobs
            .iter()
            .find(|j| j["id"] == *jid)
            .unwrap_or_else(|| panic!("missing job {jid} in snapshot"));
        assert_eq!(
            job["status"], "failed",
            "job {jid} must be marked failed: {job}"
        );
        assert_eq!(
            job["error"], "interrupted by daemon shutdown",
            "job {jid} must record daemon shutdown reason: {job}"
        );
    }

    // Enqueuing after shutdown must fail cleanly with Conflict.
    let after = mgr
        .enqueue_eval(&json!({ "cardId": "base-003", "customText": "after-shutdown" }))
        .await;
    assert!(after.is_err(), "enqueue after shutdown must be rejected");
}

#[tokio::test]
async fn role_health_rater_summary_and_target_overrides_http_contracts() {
    use lablife_audience::RulesetAxes;
    use lablife_labd::api::role_stems::{derive_live_role_tier, extract_role_content_stems};
    use lablife_labd::rules::model::{
        AiSummaryWire, AudienceSummaryWire, BayesSummaryWire, JointConfigDetailRecord,
        JointSummaryRecord, TargetCurvePoint, TargetOptWire,
    };
    use lablife_labd::rules::overrides::apply_target_overrides_pure;
    use std::collections::BTreeMap;

    // 1. Role stem normalization & tier cutoffs
    let stems = extract_role_content_stems("don't touch the L.L.U. Dean's Hallball Trophy");
    assert!(!stems.iter().any(|x| x == "don"));
    assert!(stems.iter().any(|x| x == "lore_llu"));
    assert!(stems.iter().any(|x| x == "lore_hallball"));
    assert!(stems.iter().any(|x| x == "dean"));
    assert!(stems.iter().any(|x| x == "trophy"));
    assert_eq!(derive_live_role_tier(84.0), "top_classic");
    assert_eq!(derive_live_role_tier(70.0), "solid_keeper");
    assert_eq!(derive_live_role_tier(55.0), "borderline_polish");
    assert_eq!(derive_live_role_tier(32.0), "consensus_iterate");

    // 2. Pure target-override rescoring with canonical 4-tuple [2P, 3P, 4P, 5P] and CQR probit
    let mk_pt = |p: i64, t: i64, pm: f64, d_bgg: f64, is_opt: bool| TargetCurvePoint {
        players: p,
        target: t,
        n: 20,
        is_opt,
        pm,
        se: 0.8,
        ci90_lo: pm - 1.3,
        ci90_hi: pm + 1.3,
        turns: f64::from(t as i16) * 1.4,
        p95: Some(f64::from(t as i16) * 2.0),
        sd_pct: 1.5,
        skill: 82.0,
        pacing: 86.0,
        arc: 80.0,
        fairness: 88.0,
        loss_pct: 4.0,
        p_ok: 0.99,
        bgg_delta: Some(d_bgg),
        joint_p: ((0.55 * pm + 0.45 * 88.0) * 100.0).round() / 100.0,
        cell_key: None,
    };
    let target_opt = TargetOptWire {
        optimal: [24, 20, 18, 16, 16],
        monotonic: [24, 20, 18, 16, 16],
        at_bounds: [false; 5],
        range: [10, 30],
    };
    let record = JointSummaryRecord {
        key: "test-key".to_owned(),
        id: "test-id".to_owned(),
        label: "Test".to_owned(),
        tags: Vec::new(),
        axes: RulesetAxes::default(),
        coherent: true,
        ok_all: true,
        ai: AiSummaryWire {
            raw: Some(85.0),
            raw246: Some(84.0),
            eb246: Some(84.0),
            eb5: Some(85.0),
            avg_n: Some(20.0),
            ..AiSummaryWire::default()
        },
        cell_count: 4,
        cells: Vec::new(),
        audience: AudienceSummaryWire {
            coalition: Some(7.6),
            bgg_norm100: Some(92.0),
            core_bgg: Some(7.7),
            addr_bgg: Some(7.6),
            buyer_bgg: Some(7.5),
            strategy_24p: Some(7.5),
            social_46p: Some(7.4),
            play_time_min: Some(30.0),
            cqr_bgg: Some(7.6),
            cqr_catalog_bgg: Some(7.55),
            cqr80: Some([7.2, 8.0]),
            cqr90: Some([7.0, 8.2]),
            prob_bgg750: Some(0.6),
            prob_bgg785: Some(0.25),
            ..AudienceSummaryWire::default()
        },
        joint_score: 87.6,
        joint_score_5p: 88.15,
        joint_pareto_std: true,
        bayes: Some(BayesSummaryWire {
            target_opt: Some(target_opt.clone()),
            ..BayesSummaryWire::default()
        }),
        extra: serde_json::Map::new(),
    };
    let detail = JointConfigDetailRecord {
        key: "test-key".to_owned(),
        target_opt: Some(target_opt),
        target_curves: Some(vec![
            mk_pt(2, 24, 85.0, 0.0, true),
            mk_pt(2, 20, 81.0, -0.04, false),
            mk_pt(3, 20, 85.0, 0.0, true),
            mk_pt(4, 18, 85.0, 0.0, true),
            mk_pt(5, 16, 85.0, 0.0, true),
        ]),
        ..JointConfigDetailRecord::default()
    };
    let mut ov = BTreeMap::new();
    ov.insert(2, 20);
    let applied = apply_target_overrides_pure(&record, Some(&detail), &ov);
    assert!(applied.is_overridden);
    assert_eq!(applied.active_targets, Some([20, 20, 18, 16]));
    assert!(applied.record.ai.eb5.unwrap() < 85.0);
    assert!(applied.record.audience.cqr_bgg.unwrap() < 7.6);
    assert!(applied.record.audience.cqr_catalog_bgg.unwrap() < 7.55);
    assert!(applied.record.audience.prob_bgg750.unwrap() < 0.6);

    // 3. HTTP end-to-end tests for /api/roles/studio initialDeckHealth, POST /api/roles/health,
    //    GET/POST/DELETE /api/roles/rater summary, and priority cellKey.
    let tmp = make_tempdir("lablife-w3a-domains");
    let aud_dir = tmp.path().join("audience");
    std::fs::create_dir_all(&aud_dir).unwrap();
    lablife_labd::config::write_json_atomic(
        &aud_dir.join("all-120-roles-deck-audit.json"),
        &json!({
            "ranked120": [
                {
                    "id": "base-001",
                    "printName": "Hallball Captain",
                    "tier": "top_classic",
                    "deckComposite100": 85.0,
                    "ontology": "human_vocational_aspirational",
                    "worldLayer": "diegetic_labyrinth_lore",
                    "register": "highbrow_intellectual_wit",
                    "comedicDevice": "deflating_qualifier",
                    "humanDomain": "athletics_exploration"
                },
                {
                    "id": "base-002",
                    "printName": "Hallball Referee",
                    "tier": "solid_keeper",
                    "deckComposite100": 75.0,
                    "ontology": "human_vocational_aspirational",
                    "worldLayer": "diegetic_labyrinth_lore",
                    "register": "highbrow_intellectual_wit",
                    "comedicDevice": "deflating_qualifier",
                    "humanDomain": "athletics_exploration"
                }
            ]
        }),
    )
    .unwrap();
    lablife_labd::config::write_json_atomic(
        &aud_dir.join("role-writers-room-32.json"),
        &json!({ "cards": [] }),
    )
    .unwrap();
    lablife_labd::config::write_json_atomic(
        &aud_dir.join("working-baseline-v1-audit.json"),
        &json!({
            "priorBands": {
                "ontology": {
                    "human_vocational_aspirational": { "target": 0.65, "low95": 0.60, "high95": 0.70 },
                    "mythic_creature_or_oddity": { "target": 0.08, "low95": 0.04, "high95": 0.12 }
                }
            }
        }),
    )
    .unwrap();
    lablife_labd::config::write_json_atomic(
        &aud_dir.join("human-role-calibration-pool.json"),
        &json!({
            "poolId": "test-pool",
            "generatedAt": "2026-12-27T00:00:00Z",
            "defaultSessionSize": 2,
            "sharedAnchorCount": 2,
            "totalPoolSize": 2,
            "roles": [
                {
                    "roleKey": "base-001::orig",
                    "cardId": "base-001",
                    "powers": ["wit", "charm"],
                    "flatName": "Orig Classic",
                    "printName": "Orig\nClassic",
                    "isCanonicalOriginal": true,
                    "isWorkingBaselineActive": true,
                    "stratum": "shared_scale_anchor",
                    "isSharedAnchor": true,
                    "ontology": "human_vocational_aspirational",
                    "worldLayer": "universal_human_mosaic",
                    "register": "highbrow_intellectual_wit",
                    "humanDomain": "civic_politics_law",
                    "comedicDevice": "deflating_qualifier",
                    "syntacticFrame": "compact_archetype_np",
                    "wordCount": 2,
                    "isPunPlaceCliche": false,
                    "modelComposite100": 82.0
                },
                {
                    "roleKey": "base-002::ai-slop",
                    "cardId": "base-002",
                    "powers": ["brawn", "greed"],
                    "flatName": "AI Slop Candidate",
                    "printName": "AI Slop\nCandidate",
                    "isCanonicalOriginal": false,
                    "isWorkingBaselineActive": false,
                    "stratum": "shared_scale_anchor",
                    "isSharedAnchor": true,
                    "ontology": "mythic_creature_or_oddity",
                    "worldLayer": "diegetic_labyrinth_lore",
                    "register": "absurdist_mythic_play",
                    "humanDomain": "surreal_mythic_exception",
                    "comedicDevice": "self_detonating_oxymoron",
                    "syntacticFrame": "genitive_of_title",
                    "wordCount": 3,
                    "isPunPlaceCliche": false,
                    "modelComposite100": 88.0
                }
            ]
        }),
    )
    .unwrap();

    let (base, handle) = spawn_test_server(tmp.path().to_path_buf()).await;
    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    // /api/roles/studio includes initialDeckHealth
    let studio: Value = client
        .get(format!("{base}/api/roles/studio"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let init_health = &studio["initialDeckHealth"];
    assert_eq!(init_health["objective"]["meanContextualUtility100"], 80.0);
    assert!(init_health["objective"]["klPenaltyTotal"].as_f64().unwrap() > 0.0);
    assert_eq!(init_health["repeatedStems"][0]["stem"], "lore_hallball");
    assert_eq!(init_health["repeatedStems"][0]["count"], 2);

    // POST /api/roles/health updates stem collision when customPrint removes the duplicate
    let live_health: Value = client
        .post(format!("{base}/api/roles/health"))
        .json(&json!({
            "customPrint": { "base-002": "Clockwork Cartographer" }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(live_health["modifiedCount"], 1);
    assert_eq!(live_health["repeatedStems"].as_array().unwrap().len(), 0);
    assert_eq!(live_health["objective"]["collisionPenaltyTotal"], 0.0);

    // GET / POST / DELETE /api/roles/rater return Rust-computed PPI++ & consensus summary
    let rater_post_1: Value = client
        .post(format!("{base}/api/roles/rater"))
        .json(&json!({
            "raterName": "Mike",
            "roleKey": "base-001::orig",
            "cardId": "base-001",
            "flatName": "Orig Classic",
            "rating1To5": 5
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rater_post_1["summary"]["totalRatingsCount"], 1);
    assert_eq!(rater_post_1["summary"]["distinctRatersCount"], 1);

    let rater_post_2: Value = client
        .post(format!("{base}/api/roles/rater"))
        .json(&json!({
            "raterName": "Alex",
            "roleKey": "base-001::orig",
            "cardId": "base-001",
            "flatName": "Orig Classic",
            "rating1To5": 4
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rater_post_2["summary"]["distinctRatersCount"], 2);
    assert_eq!(
        rater_post_2["summary"]["consensusClassics"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let rater_del: Value = client
        .delete(format!("{base}/api/roles/rater"))
        .json(&json!({
            "raterName": "Alex",
            "roleKey": "base-001::orig"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rater_del["summary"]["totalRatingsCount"], 1);
    assert_eq!(rater_del["summary"]["distinctRatersCount"], 1);

    // POST /api/priority includes Rust semantic cellKey
    let prio_res: Value = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": {
                "board": "open",
                "hazard_move": "stop",
                "fresh_hex": "off",
                "goal_swap": "blind-top",
                "sanctuary_slot": "none",
                "sanctuary_mode": "none",
                "luck": "draw3-keep3",
                "philosophy_mode": "discard-blind-top",
                "command": "canon3",
                "stealth_mode": "white-only",
                "charm_mode": "flip-only",
                "chapters_mode": "off",
                "side_hustle_mode": "off",
                "greed_reinvention": "off",
                "rules_weight": 2
            },
            "players": 3,
            "target": 20
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ck = prio_res["request"]["cellKey"].as_str().unwrap();
    assert_eq!(ck.split('|').count(), 16);
    assert!(ck.ends_with("|3|20"));

    handle.abort();
}

#[tokio::test]
async fn overview_and_role_studio_refresh_canonical_tile_loops_and_fingerprints_on_base_roles_edit()
{
    let tmp = make_tempdir("lablife-labd-base-roles-refresh");
    let data_dir = tmp.path().join("data");
    let repo_root = tmp.path().join("repo");
    let base_roles_path = repo_root.join("data/roles/base.json");
    std::fs::create_dir_all(data_dir.join("audience")).unwrap();
    std::fs::create_dir_all(base_roles_path.parent().unwrap()).unwrap();

    let real_base_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("data/roles/base.json");
    let mut base_doc: Value =
        serde_json::from_str(&std::fs::read_to_string(&real_base_path).unwrap()).unwrap();
    std::fs::write(&base_roles_path, serde_json::to_vec(&base_doc).unwrap()).unwrap();

    let cfg = LabdConfig::from_env(Some(data_dir), repo_root, None);
    let state = LabdState::init(cfg).await.unwrap();
    let app = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    let ov1: Value = client
        .get(format!("{base_url}/api/overview"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let rs1: Value = client
        .get(format!("{base_url}/api/roles/studio"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mf1: Value = client
        .get(format!("{base_url}/api/manifest"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let hash1 = ov1["canonicalTileLoops"]["specHash"]
        .as_str()
        .expect("initial overview canonicalTileLoops specHash")
        .to_owned();
    assert_eq!(
        rs1["canonicalTileLoops"]["specHash"].as_str(),
        Some(hash1.as_str())
    );

    // Mutate data/roles/base.json in place (change first role's text so specHash changes)
    let first_role = base_doc["roles"]
        .as_array_mut()
        .unwrap()
        .first_mut()
        .unwrap();
    let prev_name = first_role["name"].as_str().unwrap().to_owned();
    first_role["name"] = Value::String(format!("{prev_name} II"));
    let updated_bytes = serde_json::to_vec(&base_doc).unwrap();
    let tmp_write = base_roles_path.with_extension("json.tmp");
    std::fs::write(&tmp_write, &updated_bytes).unwrap();
    std::fs::rename(&tmp_write, &base_roles_path).unwrap();

    let ov2: Value = client
        .get(format!("{base_url}/api/overview"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let rs2: Value = client
        .get(format!("{base_url}/api/roles/studio"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mf2: Value = client
        .get(format!("{base_url}/api/manifest"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let hash2 = ov2["canonicalTileLoops"]["specHash"]
        .as_str()
        .expect("refreshed overview canonicalTileLoops specHash");
    assert_ne!(
        hash1, hash2,
        "overview cache must invalidate when base.json changes"
    );
    assert_eq!(rs2["canonicalTileLoops"]["specHash"].as_str(), Some(hash2));
    for screen in ["overview", "roles", "roleRate", "icons"] {
        assert_ne!(
            mf1["screens"][screen], mf2["screens"][screen],
            "manifest screen fingerprint {screen} must advance when base.json changes"
        );
    }

    handle.abort();
}

#[tokio::test]
async fn solo_wave_b_registers_bayes_v7b_portfolio_swaps_and_status_invalidation() {
    use lablife_labd::cache::LabdCache;
    use lablife_labd::config::write_json_atomic;
    use lablife_labd::solo::{get_solo_fingerprint, load_solo_dataset_bytes_cached};
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    let tmp = make_tempdir("lablife-solo-wave-b");
    let aud_dir = tmp.path().join("audience");
    std::fs::create_dir_all(&aud_dir).unwrap();

    let bayes_db = tmp.path().join("solo-bayes.sqlite");
    let cosmo_db = tmp.path().join("solo-v7b-llnn-cosmo.sqlite");
    let v7_db = tmp.path().join("solo-v7-final.sqlite");
    seed_minimal_solo_db(&cosmo_db).await;
    seed_minimal_solo_db(&v7_db).await;

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&bayes_db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
    for stmt in [
        "PRAGMA journal_mode = WAL;",
        "CREATE TABLE solo_runs (run_id TEXT, started_at TEXT, git_sha TEXT, host TEXT, games_per_tier INTEGER, notes TEXT)",
        "CREATE TABLE solo_configs (config_id TEXT, archetype TEXT, label TEXT, is_control INTEGER, config_json TEXT)",
        "CREATE TABLE solo_scores (run_id TEXT, config_id TEXT, total REAL, sk REAL, dr REAL, tn REAL, ae REAL, sf REAL, mn REAL, pass_phase0 INTEGER, notes TEXT)",
        "CREATE TABLE solo_evaluations (run_id TEXT, config_id TEXT, agent_tier TEXT, num_games INTEGER, win_rate REAL, avg_turns REAL, avg_progress_norm REAL, zero_exit_rate REAL, pure_rotary_rate REAL, stall_rotary_rate REAL, unique_coord_ratio REAL, charm_cmd_pick_rate REAL, charm_cmd_offer_rate REAL, sanctuary_use_rate REAL, clutch_rate REAL, walking_dead_frac REAL, avg_q_gap REAL, avg_max_no_progress REAL, min_power_pick_rate REAL, defeat_reasons_json TEXT, power_offered_json TEXT, power_picked_json TEXT, mode_metrics_json TEXT)",
        "INSERT INTO solo_runs VALUES ('r1', '2026-12-29T12:00:00Z', 'abc1234', 'cosmo', 64, 'bayes-test')",
    ] {
        sqlx::query(stmt).execute(&pool).await.unwrap();
    }

    let sh_a_json = r#"{"common":{"board":"open-table","charm_command":"verbatim-pawn","clock":{"deck-as-clock":{"deck_size":30}}},"archetype":{"archetype":"shadow-hunt","torches":4,"target_points":9}}"#;
    let sh_b_json = r#"{"common":{"board":"open-table","charm_command":"verbatim-pawn","clock":{"deck-as-clock":{"deck_size":32}}},"archetype":{"archetype":"shadow-hunt","torches":4,"target_points":9}}"#;
    let pt_json = r#"{"common":{"board":"open-table","charm_command":"verbatim-pawn","clock":{"deck-as-clock":{"deck_size":32}}},"archetype":{"archetype":"patron-tour","target_points":13}}"#;
    for (id, arch, label, cfg_json, total, sk, sf, avg_turns, win_rate) in [
        (
            "sh-a",
            "shadow-hunt",
            "sh/a",
            sh_a_json,
            86.0,
            90.0,
            88.0,
            30.0,
            0.44,
        ),
        (
            "sh-b",
            "shadow-hunt",
            "sh/b",
            sh_b_json,
            84.0,
            86.0,
            84.0,
            28.0,
            0.42,
        ),
        (
            "pt-a",
            "patron-tour",
            "pt/a",
            pt_json,
            82.0,
            76.0,
            78.0,
            12.0,
            0.43,
        ),
    ] {
        sqlx::query("INSERT INTO solo_configs VALUES (?, ?, ?, 0, ?)")
            .bind(id)
            .bind(arch)
            .bind(label)
            .bind(cfg_json)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO solo_scores VALUES ('r1', ?, ?, ?, 84.0, 92.0, 90.0, ?, 90.0, 1, 'ok')",
        )
        .bind(id)
        .bind(total)
        .bind(sk)
        .bind(sf)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO solo_evaluations VALUES ('r1', ?, 'az', 64, ?, ?, 0.85, 0.0, 0.02, 0.0, 0.9, 0.3, 0.4, 0.2, 0.4, 0.02, 0.1, 2.0, 0.1, '{}', '[]', '[]', '{}')")
            .bind(id)
            .bind(win_rate)
            .bind(avg_turns)
            .execute(&pool)
            .await
            .unwrap();
        // Seed internal screen_* tier row to confirm queries.rs filters it out cleanly
        sqlx::query("INSERT INTO solo_evaluations VALUES ('r1', ?, 'screen_rnd', 16, 0.01, 10.0, 0.1, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, '{}', '[]', '[]', '{}')")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    }
    pool.close().await;

    let status_path = tmp.path().join("solo-bayes-status.json");
    write_json_atomic(
        &status_path,
        &json!({
            "runId": "bayes-r1",
            "state": "running",
            "engineMode": "neural",
            "host": "cosmo",
            "iteration": 2,
            "totalCoherentCells": 120,
            "baseMpBgg": 7.40,
            "soloVoterShare": 0.22,
            "modes": [{
                "modeId": "shadow-hunt",
                "totalCells": 60,
                "screened": 10,
                "promoted": 2,
                "calibrationPairs": 2,
                "scoreDeltaMean": 1.2,
                "scoreDeltaSd": 0.4,
                "appealDeltaMean": 0.05,
                "appealDeltaSd": 0.02
            }],
            "paretoHypervolume": 12.34,
            "paretoFrontier": [{
                "modeId": "shadow-hunt",
                "cellKey": "k1",
                "label": "sh/a",
                "fidelity": "high",
                "score": 86.0,
                "appeal": 7.52
            }],
            "portfolio": null
        }),
    )
    .unwrap();

    let cfg = LabdConfig {
        data_dir: tmp.path().to_path_buf(),
        audience_dir: aud_dir,
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let cache = LabdCache::new();

    let fp1 = get_solo_fingerprint(&cfg);
    assert!(fp1.contains("bayes-status:"));

    let first_bytes = load_solo_dataset_bytes_cached(&cfg, &cache, None)
        .await
        .unwrap();
    let payload: Value = serde_json::from_slice(&first_bytes).unwrap();
    assert_eq!(payload["dataset"], "bayes");
    assert_eq!(
        payload["availableDatasets"],
        json!(["bayes", "v7b-cosmo", "v7"])
    );
    assert_eq!(payload["bayesStatus"]["iteration"], 2);

    // Canonical livePortfolio across the two distinct non-control archetypes (brisk 12-turn Patron Tour leads soloBgg)
    assert_eq!(payload["livePortfolio"]["candidatesEvaluated"], 3);
    assert_eq!(payload["livePortfolio"]["bestSingle"]["configId"], "pt-a");
    assert_eq!(
        payload["livePortfolio"]["bestSingle"]["configId"],
        payload["liveSharedBoxSummary"]["bestConfigId"]
    );
    let pair = &payload["livePortfolio"]["bestPair"];
    assert!(pair.is_object());
    assert_ne!(pair["firstArchetype"], pair["secondArchetype"]);
    assert!(pair["pairSoloBgg"].as_f64().is_some_and(f64::is_finite));
    assert!(
        pair["pairCombinedBoxBgg"]
            .as_f64()
            .is_some_and(f64::is_finite)
    );
    assert!(
        pair["pairIncrementalUplift"]
            .as_f64()
            .is_some_and(f64::is_finite)
    );
    assert_eq!(pair["pairRulesOverheadBgg"], 0.06);

    // Internal screen_* rows must be filtered out of solo_evaluations
    for cfg_val in payload["configs"].as_array().unwrap() {
        for tier in cfg_val["tiers"].as_array().unwrap() {
            assert!(
                !tier["agentTier"]
                    .as_str()
                    .unwrap_or("")
                    .starts_with("screen_")
            );
        }
    }

    // Exact 1-knob swap connects sh-a <-> sh-b on 1-level common.clock, excluding pt-a
    let sh_a_swaps = payload["singleKnobSwapsByConfig"]["sh-a"]
        .as_array()
        .unwrap();
    assert_eq!(sh_a_swaps.len(), 1);
    assert_eq!(sh_a_swaps[0]["neighborConfigId"], "sh-b");
    assert_eq!(sh_a_swaps[0]["axis"], "common.clock");
    assert_eq!(sh_a_swaps[0]["fromValue"], "deck-as-clock(30)");
    assert_eq!(sh_a_swaps[0]["toValue"], "deck-as-clock(32)");
    assert_eq!(sh_a_swaps[0]["deltaSoloScore"], -2.0);
    assert!(payload["singleKnobSwapsByConfig"].get("pt-a").is_none());

    // Mutating solo-bayes-status.json advances liveSync fingerprint and invalidates cache
    write_json_atomic(
        &status_path,
        &json!({
            "runId": "bayes-r1",
            "state": "completed",
            "iteration": 4,
            "totalCoherentCells": 120,
            "baseMpBgg": 7.40,
            "soloVoterShare": 0.22,
            "modes": [],
            "paretoHypervolume": 15.0,
            "paretoFrontier": [],
            "portfolio": null
        }),
    )
    .unwrap();
    let fp2 = get_solo_fingerprint(&cfg);
    assert_ne!(fp1, fp2);
    let second_bytes = load_solo_dataset_bytes_cached(&cfg, &cache, None)
        .await
        .unwrap();
    assert_ne!(first_bytes.as_ptr(), second_bytes.as_ptr());
    let payload2: Value = serde_json::from_slice(&second_bytes).unwrap();
    assert_eq!(payload2["bayesStatus"]["state"], "completed");
    assert_eq!(payload2["bayesStatus"]["iteration"], 4);

    // Non-object solo-bayes-status.json (e.g. array) must be guarded to null on wire
    write_json_atomic(&status_path, &json!([1, 2, 3])).unwrap();
    let third_bytes = load_solo_dataset_bytes_cached(&cfg, &cache, None)
        .await
        .unwrap();
    let payload3: Value = serde_json::from_slice(&third_bytes).unwrap();
    assert!(payload3["bayesStatus"].is_null());

    // On-demand /api/solo/config-details returns exact tier diagnostic breakdowns for sh-a.
    let details = lablife_labd::solo::load_solo_config_details_cached(&cfg, &cache, None, "sh-a")
        .await
        .unwrap();
    assert_eq!(details["configId"], "sh-a");
    assert!(details["tiers"]["az"]["defeatReasons"].is_object());
    assert!(details["tiers"]["az"]["powerOffered"].is_array());
    assert!(details["tiers"]["az"]["powerPicked"].is_array());
    assert!(details["tiers"]["az"]["modeMetrics"].is_object());
}
