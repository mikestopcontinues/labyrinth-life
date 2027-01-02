//! Integration tests for Solo Wave-6 live surrogate tuner (`POST /api/solo/tuner`),
//! continuous sweep configuration (`GET/POST /api/solo/sweep-config`), hermetic no-SSH
//! Cosmo sync guardrails (`POST /api/solo/sync-cosmo`), and `liveSync` fingerprinting.

use lablife_labd::cache::LabdCache;
use lablife_labd::config::{LabdConfig, validate_cosmo_host};
use lablife_labd::solo::get_solo_fingerprint;
use lablife_labd::solo::sweep::{
    build_cosmo_push_ssh_command, load_solo_sweep_config_response, save_solo_sweep_config,
    sync_solo_from_cosmo,
};
use lablife_labd::solo::tuner::{SoloTunerRequest, evaluate_solo_tuner_cached};
use lablife_labd::{LabdState, build_router};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnectOptions;
use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;
use tempfile::tempdir;
use tokio::net::TcpListener;

type TestResult = Result<(), Box<dyn Error>>;

fn sh_config_json(deck_size: u8, target_points: i16, torches: u8) -> String {
    json!({
        "is_control": false,
        "common": {
            "board": "open-table",
            "charm_command": "verbatim-pawn",
            "clock": { "deck-as-clock": { "deck_size": deck_size } },
            "defense_slot": "sanctuary",
            "erosion": "none",
            "greed_chain_limit": 1,
            "luck_mode": "draw2-keep3-return-bottom",
            "restless_labyrinth": true,
            "starting_flower": true,
            "turn_order": "play-then-move"
        },
        "archetype": {
            "archetype": "shadow-hunt",
            "hunter_count": 1,
            "hunger_ambush": false,
            "strike_relocation": "stay-put-stun1",
            "stalker_signature": false,
            "predator_mode": "the-gaze",
            "dare_bonus": false,
            "stalker_bounty": "none",
            "gaze_dare": true,
            "hunter_motion": "clockwork-pursue",
            "strike_severity": "one-torch-only",
            "goal_entries_to_bank": 1,
            "open_goal_count": 2,
            "stalker_stun_on_match": false,
            "target_points": target_points,
            "torches": torches
        }
    })
    .to_string()
}

fn pt_config_json(deck_size: u8, motion: &str, diva_selfie: bool) -> String {
    json!({
        "is_control": false,
        "common": {
            "board": "open-table",
            "charm_command": "verbatim-pawn",
            "clock": { "deck-as-clock": { "deck_size": deck_size } },
            "defense_slot": "sanctuary",
            "erosion": "none",
            "greed_chain_limit": 1,
            "luck_mode": "draw2-keep3-return-bottom",
            "restless_labyrinth": true,
            "starting_flower": true,
            "turn_order": "play-then-move"
        },
        "archetype": {
            "archetype": "patron-tour",
            "motion": motion,
            "diva_selfie": diva_selfie,
            "scoring": "dual-lens",
            "open_commissions": 3,
            "restless_burn_cards": 1,
            "target_points": 13,
            "taste_persona": false,
            "taste_bonus_pts": 1
        }
    })
    .to_string()
}

async fn seed_wave6_db(path: &Path) -> TestResult {
    let pool = SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true),
    )
    .await?;
    for stmt in [
        "PRAGMA journal_mode = WAL;",
        "CREATE TABLE solo_runs (run_id TEXT, started_at TEXT, git_sha TEXT, host TEXT, games_per_tier INTEGER, notes TEXT)",
        "CREATE TABLE solo_configs (config_id TEXT, archetype TEXT, label TEXT, is_control INTEGER, config_json TEXT)",
        "CREATE TABLE solo_scores (run_id TEXT, config_id TEXT, total REAL, sk REAL, dr REAL, tn REAL, ae REAL, sf REAL, mn REAL, pass_phase0 INTEGER, notes TEXT)",
        "CREATE TABLE solo_evaluations (run_id TEXT, config_id TEXT, agent_tier TEXT, num_games INTEGER, win_rate REAL, avg_turns REAL, avg_progress_norm REAL, zero_exit_rate REAL, pure_rotary_rate REAL, stall_rotary_rate REAL, unique_coord_ratio REAL, charm_cmd_pick_rate REAL, charm_cmd_offer_rate REAL, sanctuary_use_rate REAL, clutch_rate REAL, walking_dead_frac REAL, avg_q_gap REAL, avg_max_no_progress REAL, min_power_pick_rate REAL, defeat_reasons_json TEXT, power_offered_json TEXT, power_picked_json TEXT, mode_metrics_json TEXT)",
        "INSERT INTO solo_runs VALUES ('w6-r1', '2026-12-30T16:00:00Z', '8a7027b', 'cosmo', 64, 'wave6-test')",
    ] {
        sqlx::query(stmt).execute(&pool).await?;
    }

    let rows = [
        (
            "sh-hi-1",
            "shadow-hunt",
            "bx/sh-hi-1",
            sh_config_json(28, 9, 3),
            86.0,
            "az",
            0.48,
            22.0,
        ),
        (
            "sh-sc-1",
            "shadow-hunt",
            "bx/sh-sc-1",
            sh_config_json(26, 9, 3),
            81.0,
            "screen_clb32",
            0.42,
            20.0,
        ),
        (
            "sh-hi-2",
            "shadow-hunt",
            "bx/sh-hi-2",
            sh_config_json(30, 11, 4),
            83.5,
            "az",
            0.44,
            25.0,
        ),
        (
            "pt-hi-1",
            "patron-tour",
            "bx/pt-hi-1",
            pt_config_json(26, "wandering-celebrity", true),
            84.0,
            "az",
            0.46,
            18.0,
        ),
    ];
    for (id, arch, label, cfg_json, total, tier, wr, turns) in rows {
        sqlx::query("INSERT INTO solo_configs VALUES (?, ?, ?, 0, ?)")
            .bind(id)
            .bind(arch)
            .bind(label)
            .bind(cfg_json)
            .execute(&pool)
            .await?;
        let sf = if tier.starts_with("screen_") {
            0.0
        } else {
            84.0
        };
        let mn = if tier.starts_with("screen_") {
            0.0
        } else {
            82.0
        };
        sqlx::query(
            "INSERT INTO solo_scores VALUES ('w6-r1', ?, ?, 86.0, 84.0, 85.0, 85.0, ?, ?, 1, 'ok')",
        )
        .bind(id)
        .bind(total)
        .bind(sf)
        .bind(mn)
        .execute(&pool)
        .await?;
        sqlx::query("INSERT INTO solo_evaluations VALUES ('w6-r1', ?, ?, 64, ?, ?, 0.85, 0.0, 0.02, 0.0, 0.9, 0.3, 0.4, 0.2, 0.4, 0.02, 0.1, 2.0, 0.1, '{}', '[]', '[]', '{}')")
            .bind(id)
            .bind(tier)
            .bind(wr)
            .bind(turns)
            .execute(&pool)
            .await?;
        if tier.starts_with("screen_") {
            for (extra_tier, extra_wr, extra_prog) in
                [("screen_rnd", 0.04, 0.20), ("screen_grd", 0.22, 0.55)]
            {
                sqlx::query("INSERT INTO solo_evaluations VALUES ('w6-r1', ?, ?, 32, ?, ?, ?, 0.0, 0.02, 0.0, 0.8, 0.3, 0.4, 0.2, 0.3, 0.05, 0.1, 2.5, 0.1, '{}', '[]', '[]', '{}')")
                    .bind(id)
                    .bind(extra_tier)
                    .bind(extra_wr)
                    .bind(turns)
                    .bind(extra_prog)
                    .execute(&pool)
                    .await?;
            }
        } else {
            // Seed paired Stage-A rows with deliberate low Screen scores so Screen->High
            // discrepancy calibration is actively exercised for promoted cells.
            for (sc_tier, sc_wr, sc_prog) in [
                ("screen_rnd", 0.12, 0.25),
                ("screen_grd", 0.14, 0.28),
                ("screen_clb32", 0.18, 0.32),
            ] {
                sqlx::query("INSERT INTO solo_evaluations VALUES ('w6-r1', ?, ?, 32, ?, 28.0, ?, 0.2, 0.35, 0.08, 0.4, 0.1, 0.2, 0.1, 0.1, 0.20, 0.01, 6.0, 0.02, '{}', '[]', '[]', '{}')")
                    .bind(id)
                    .bind(sc_tier)
                    .bind(sc_wr)
                    .bind(sc_prog)
                    .execute(&pool)
                    .await?;
            }
        }
    }
    pool.close().await;
    Ok(())
}

fn make_cfg(root: &Path) -> LabdConfig {
    LabdConfig {
        data_dir: root.to_path_buf(),
        audience_dir: root.join("audience"),
        solo_dir: root.to_path_buf(),
        repo_root: root.to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    }
}

#[tokio::test]
async fn solo_tuner_serves_measured_surrogate_baseline_and_forbidden_pairs() -> TestResult {
    let tmp = tempdir()?;
    seed_wave6_db(&tmp.path().join("solo-bayes-wave6.sqlite")).await?;
    let cfg = make_cfg(tmp.path());
    let cache = LabdCache::new();

    // 1. Measured High cell with baseline comparison against Screen cell.
    let res = evaluate_solo_tuner_cached(
        &cfg,
        &cache,
        &SoloTunerRequest {
            dataset: Some("bayes-wave6".to_owned()),
            config_id: Some("sh-hi-1".to_owned()),
            baseline_config_id: Some("sh-sc-1".to_owned()),
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(res["supported"], true);
    assert_eq!(res["coherent"], true);
    assert_eq!(res["selected"]["source"], "measured");
    assert_eq!(res["selected"]["fidelity"], "high");
    assert_eq!(res["selected"]["soloScore"], 86.0);
    assert_eq!(res["baseline"]["source"], "measured");
    assert_eq!(res["baseline"]["fidelity"], "screen");
    let baseline_score = res["baseline"]["soloScore"]
        .as_f64()
        .ok_or("missing baseline soloScore")?;
    let delta_score = res["deltas"]["soloScore"]
        .as_f64()
        .ok_or("missing deltas.soloScore")?;
    assert!((delta_score - (86.0 - baseline_score)).abs() < 1e-6);
    assert_eq!(res["axes"].as_array().map(Vec::len), Some(8));

    // Unknown/control config_id without cell_key/axes fails closed instead of falling back.
    let unknown = evaluate_solo_tuner_cached(
        &cfg,
        &cache,
        &SoloTunerRequest {
            dataset: Some("bayes-wave6".to_owned()),
            config_id: Some("not-in-wave6".to_owned()),
            mode_id: Some("shadow-hunt".to_owned()),
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(unknown["supported"], false);
    assert_eq!(unknown["modeId"], "shadow-hunt");

    // 2. Untested surrogate cell (deck_size=24 not seeded) returns live predictions + uncertainty.
    let deck_axis = res["axes"]
        .as_array()
        .and_then(|arr| arr.iter().find(|a| a["name"] == "deck_size"))
        .ok_or("missing deck_size axis")?;
    let opt24 = deck_axis["options"]
        .as_array()
        .and_then(|arr| arr.iter().find(|o| o["value"] == "24"))
        .ok_or("missing deck_size=24 option")?;
    assert_eq!(opt24["source"], "surrogate");
    assert_eq!(opt24["fidelity"], "surrogate");
    let cell_key_24 = opt24["cellKey"]
        .as_str()
        .ok_or("missing cellKey for deck_size=24")?
        .to_owned();

    let surr = evaluate_solo_tuner_cached(
        &cfg,
        &cache,
        &SoloTunerRequest {
            dataset: Some("bayes-wave6".to_owned()),
            cell_key: Some(cell_key_24),
            baseline_config_id: Some("sh-hi-1".to_owned()),
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(surr["selected"]["source"], "surrogate");
    assert_eq!(surr["selected"]["gamesTested"], 0);
    assert!(
        surr["selected"]["soloScoreSd"]
            .as_f64()
            .is_some_and(|v| v > 0.0 && v.is_finite())
    );
    assert!(
        surr["selected"]["soloScore"]
            .as_f64()
            .is_some_and(|v| v > 60.0 && v.is_finite()),
        "paired Screen->High discrepancy calibration should keep untested High-scale prediction calibrated above 60, got {}",
        surr["selected"]["soloScore"]
    );
    assert!(
        surr["selected"]["combinedBoxBgg"]
            .as_f64()
            .is_some_and(f64::is_finite)
    );
    assert!(
        surr["deltas"]["soloBgg"]
            .as_f64()
            .is_some_and(f64::is_finite)
    );

    // 3. Forbidden pair on Patron Tour (rotate-60 + diva_selfie=true) returns coherent=false cleanly.
    let mut bad_axes = BTreeMap::new();
    for (k, v) in [
        ("deck_size", "26"),
        ("diva_selfie", "true"),
        ("motion", "rotate-60"),
        ("open_commissions", "3"),
        ("restless_burn_cards", "1"),
        ("scoring", "dual-lens"),
        ("target_points", "13"),
        ("taste_persona", "false"),
    ] {
        bad_axes.insert(k.to_owned(), v.to_owned());
    }
    let bad = evaluate_solo_tuner_cached(
        &cfg,
        &cache,
        &SoloTunerRequest {
            dataset: Some("bayes-wave6".to_owned()),
            mode_id: Some("patron-tour".to_owned()),
            axes: Some(bad_axes),
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(bad["coherent"], false);
    assert!(
        bad["forbiddenReason"]
            .as_str()
            .is_some_and(|s| s.contains("Incompatible"))
    );
    Ok(())
}

#[tokio::test]
async fn solo_sweep_config_validates_saves_atomically_and_updates_livesync() -> TestResult {
    let tmp = tempdir()?;
    seed_wave6_db(&tmp.path().join("solo-bayes-wave6.sqlite")).await?;
    let cfg = make_cfg(tmp.path());
    let cache = LabdCache::new();

    let fp0 = get_solo_fingerprint(&cfg);
    let initial = load_solo_sweep_config_response(&cfg, &cache, Some("bayes-wave6")).await?;
    assert_eq!(initial["configExists"], false);
    assert_eq!(initial["totalCoherentCells"], 43_200);
    assert_eq!(initial["activeGridSize"], 43_200);
    assert!(initial["cosmoHost"].is_null());

    // Disable 3 modes, keep only patron-tour with forbidden-pair wipeout -> must reject cleanly.
    let mut wiped_cfg = initial["config"].clone();
    wiped_cfg["enabledModes"] = json!(["patron-tour"]);
    wiped_cfg["modes"]["patron-tour"]["motion"] = json!(["rotate-60"]);
    wiped_cfg["modes"]["patron-tour"]["diva_selfie"] = json!(["true"]);
    let wipe_err = save_solo_sweep_config(&cfg, wiped_cfg).await;
    assert!(wipe_err.is_err(), "forbidden-pair wipeout must fail");

    // 0 modes enabled -> must reject cleanly.
    let mut empty_modes = initial["config"].clone();
    empty_modes["enabledModes"] = json!([]);
    assert!(save_solo_sweep_config(&cfg, empty_modes).await.is_err());

    // Valid subset save persists atomically without invoking SSH (solo_cosmo_host = None).
    let mut valid_cfg = initial["config"].clone();
    valid_cfg["enabledModes"] = json!(["shadow-hunt"]);
    valid_cfg["modes"]["shadow-hunt"]["deck_size"] = json!(["26", "28"]);
    valid_cfg["sampler"]["screenBudget"] = json!(18);
    let saved = save_solo_sweep_config(&cfg, valid_cfg).await?;
    assert_eq!(saved["ok"], true);
    assert_eq!(saved["cosmoSynced"], false);
    assert!(saved["cosmoError"].is_null());
    assert!(
        saved["activeGridSize"]
            .as_u64()
            .is_some_and(|n| n > 0 && n < 43_200)
    );

    let fp1 = get_solo_fingerprint(&cfg);
    assert_ne!(fp0, fp1);
    assert!(fp1.contains("sweep-cfg:"));

    // Sync endpoint stays hermetically blocked when solo_cosmo_host is None.
    let sync_lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));
    let guard = std::sync::Arc::clone(&sync_lock).lock_owned().await;
    assert!(sync_solo_from_cosmo(&cfg, guard).await.is_err());

    // Smoke-test HTTP router endpoints end-to-end.
    let state = LabdState::init(cfg).await?;
    let app = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let client = reqwest::Client::new();
    let get_resp: Value = client
        .get(format!(
            "http://{addr}/api/solo/sweep-config?dataset=bayes-wave6"
        ))
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(get_resp["configExists"], true);
    assert_eq!(get_resp["config"]["enabledModes"], json!(["shadow-hunt"]));
    assert!(get_resp["config"].get("maxCellGames").is_none());

    // Valid maxCellGames round-trips cleanly (1536 and 0 = uncapped); invalid (50) returns 400.
    let mut capped_cfg = get_resp["config"].clone();
    capped_cfg["maxCellGames"] = json!(1536);
    let capped_saved: Value = client
        .post(format!("http://{addr}/api/solo/sweep-config"))
        .json(&capped_cfg)
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(capped_saved["ok"], true);
    assert_eq!(capped_saved["config"]["maxCellGames"], 1536);

    let mut uncapped_cfg = capped_saved["config"].clone();
    uncapped_cfg["maxCellGames"] = json!(0);
    let uncapped_saved: Value = client
        .post(format!("http://{addr}/api/solo/sweep-config"))
        .json(&uncapped_cfg)
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(uncapped_saved["ok"], true);
    assert_eq!(uncapped_saved["config"]["maxCellGames"], 0);

    let mut invalid_cap_cfg = uncapped_saved["config"].clone();
    invalid_cap_cfg["maxCellGames"] = json!(50);
    let invalid_cap_resp = client
        .post(format!("http://{addr}/api/solo/sweep-config"))
        .json(&invalid_cap_cfg)
        .send()
        .await?;
    assert_eq!(invalid_cap_resp.status(), reqwest::StatusCode::BAD_REQUEST);
    let bad_resp = client
        .post(format!("http://{addr}/api/solo/sweep-config"))
        .json(&json!({
            "schemaVersion": 1,
            "updatedAt": "",
            "updatedBy": "",
            "enabledModes": [],
            "modes": {},
            "sampler": { "screenBudget": 12, "promoteBudget": 4, "minPerModeScreen": 1, "frontierAlpha": 0.65 }
        }))
        .send()
        .await?;
    assert_eq!(bad_resp.status(), reqwest::StatusCode::BAD_REQUEST);
    let sync_resp = client
        .post(format!("http://{addr}/api/solo/sync-cosmo"))
        .send()
        .await?;
    assert_eq!(sync_resp.status(), reqwest::StatusCode::BAD_REQUEST);
    server.abort();
    Ok(())
}

#[test]
fn cosmo_host_validation_and_ssh_push_command_are_hardened() -> TestResult {
    assert_eq!(validate_cosmo_host("cosmo").as_deref(), Some("cosmo"));
    assert_eq!(
        validate_cosmo_host("mike@cosmo.local").as_deref(),
        Some("mike@cosmo.local")
    );
    assert_eq!(
        validate_cosmo_host("192.168.1.10").as_deref(),
        Some("192.168.1.10")
    );
    for bad in ["", "-oProxyCommand=x", "cosmo;id", "bad host", "cosmo$(id)"] {
        assert!(
            validate_cosmo_host(bad).is_none(),
            "expected `{bad}` to be rejected"
        );
    }

    let cmd = build_cosmo_push_ssh_command("cosmo", 123)?;
    let args: Vec<String> = cmd
        .as_std()
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let dd_idx = args
        .iter()
        .position(|a| a == "--")
        .ok_or("missing `--` option terminator before ssh host")?;
    assert_eq!(args.get(dd_idx + 1).map(String::as_str), Some("cosmo"));
    let remote = args
        .get(dd_idx + 2)
        .ok_or("missing single-token remote shell command")?;
    assert_eq!(
        args.len(),
        dd_idx + 3,
        "remote command must be one argv token"
    );
    assert!(
        remote.starts_with("sh -c '"),
        "remote cmd not POSIX-quoted: {remote}"
    );
    assert!(remote.contains("mktemp") && remote.contains("-eq 123") && !remote.contains("&&"));
    assert!(build_cosmo_push_ssh_command("-oProxyCommand=id", 123).is_err());
    Ok(())
}

#[tokio::test]
async fn non_object_status_returns_null_and_sweep_mask_refreshes_immediately() -> TestResult {
    let tmp = tempdir()?;
    seed_wave6_db(&tmp.path().join("solo-bayes-wave6.sqlite")).await?;
    std::fs::write(tmp.path().join("solo-bayes-wave6-status.json"), "[1, 2, 3]")?;
    let cfg = make_cfg(tmp.path());
    let cache = LabdCache::new();

    let payload = load_solo_sweep_config_response(&cfg, &cache, Some("bayes-wave6")).await?;
    assert!(
        payload["status"].is_null(),
        "non-object status must return null"
    );

    let mut only_sh = payload["config"].clone();
    only_sh["enabledModes"] = json!(["shadow-hunt"]);
    save_solo_sweep_config(&cfg, only_sh).await?;
    let first = evaluate_solo_tuner_cached(
        &cfg,
        &cache,
        &SoloTunerRequest {
            dataset: Some("bayes-wave6".to_owned()),
            config_id: Some("pt-hi-1".to_owned()),
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(first["selected"]["activeInSweep"], false);

    // Expand enabledModes (distinct byte size guarantees immediate mtime/size cache refresh).
    let mut with_pt = payload["config"].clone();
    with_pt["enabledModes"] = json!(["shadow-hunt", "patron-tour"]);
    save_solo_sweep_config(&cfg, with_pt).await?;
    let second = evaluate_solo_tuner_cached(
        &cfg,
        &cache,
        &SoloTunerRequest {
            dataset: Some("bayes-wave6".to_owned()),
            config_id: Some("pt-hi-1".to_owned()),
            ..Default::default()
        },
    )
    .await?;
    assert_eq!(second["selected"]["activeInSweep"], true);
    Ok(())
}
