//! Integration tests for Solo Wave-6 (`solo-bayes-wave6.sqlite` + stem-derived status sidecar)
//! discovery, sidecar isolation, cache invalidation, and `liveSync` fingerprinting.

use lablife_labd::cache::LabdCache;
use lablife_labd::config::LabdConfig;
use lablife_labd::manifest::load_manifest_cached;
use lablife_labd::solo::{get_solo_fingerprint, load_solo_dataset_bytes_cached};
use lablife_store::io::write_json_atomic;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnectOptions;
use std::error::Error;
use std::path::Path;
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn Error>>;

async fn seed_minimal_solo_db(
    path: &Path,
    run_id: &str,
    config_id: &str,
    label: &str,
) -> TestResult {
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
    ] {
        sqlx::query(stmt).execute(&pool).await?;
    }
    let cfg_json = r#"{"common":{"board":"open-table","charm_command":"verbatim-pawn","clock":{"deck-as-clock":{"deck_size":30}}},"archetype":{"archetype":"shadow-hunt","torches":4,"target_points":9}}"#;
    sqlx::query("INSERT INTO solo_runs VALUES (?, '2026-12-30T16:00:00Z', '8409705', 'cosmo', 64, 'wave-test')")
        .bind(run_id)
        .execute(&pool)
        .await?;
    sqlx::query("INSERT INTO solo_configs VALUES (?, 'shadow-hunt', ?, 0, ?)")
        .bind(config_id)
        .bind(label)
        .bind(cfg_json)
        .execute(&pool)
        .await?;
    sqlx::query(
        "INSERT INTO solo_scores VALUES (?, ?, 85.0, 88.0, 84.0, 86.0, 85.0, 84.0, 83.0, 1, 'ok')",
    )
    .bind(run_id)
    .bind(config_id)
    .execute(&pool)
    .await?;
    sqlx::query("INSERT INTO solo_evaluations VALUES (?, ?, 'az', 64, 0.48, 24.0, 0.85, 0.0, 0.02, 0.0, 0.9, 0.3, 0.4, 0.2, 0.4, 0.02, 0.1, 2.0, 0.1, '{}', '[]', '[]', '{}')")
        .bind(run_id)
        .bind(config_id)
        .execute(&pool)
        .await?;
    pool.close().await;
    Ok(())
}

fn make_status(run_id: &str, deck_mode: Option<&str>, iteration: u64) -> Value {
    let mut doc = json!({
        "runId": run_id,
        "state": "running",
        "engineMode": "neural",
        "host": "cosmo",
        "iteration": iteration,
        "totalCoherentCells": 120,
        "baseMpBgg": 7.40,
        "soloVoterShare": 0.22,
        "modes": [],
        "paretoHypervolume": 12.0,
        "paretoFrontier": [],
        "portfolio": null
    });
    if let Some(dm) = deck_mode {
        doc["deckMode"] = Value::from(dm);
    }
    doc
}

#[tokio::test]
async fn wave6_discovery_stem_sidecar_isolation_and_livesync() -> TestResult {
    let tmp = tempdir()?;
    let data = tmp.path();
    let cfg = LabdConfig {
        data_dir: data.to_path_buf(),
        audience_dir: data.join("audience"),
        solo_dir: data.to_path_buf(),
        repo_root: data.to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let cache = LabdCache::new();

    // Legacy bayes + v7 exist without Wave-6 DB: default falls back cleanly to "bayes".
    seed_minimal_solo_db(
        &data.join("solo-bayes.sqlite"),
        "legacy-r1",
        "sh-old",
        "sh/old",
    )
    .await?;
    seed_minimal_solo_db(
        &data.join("solo-v7-final.sqlite"),
        "v7-r1",
        "sh-v7",
        "sh/v7",
    )
    .await?;
    let legacy_status = data.join("solo-bayes-status.json");
    write_json_atomic(&legacy_status, &make_status("legacy-r1", None, 2), true)?;

    let fallback_bytes = load_solo_dataset_bytes_cached(&cfg, &cache, None).await?;
    let fallback: Value = serde_json::from_slice(&fallback_bytes)?;
    assert_eq!(fallback["dataset"], "bayes");
    assert_eq!(fallback["availableDatasets"], json!(["bayes", "v7"]));
    assert_eq!(fallback["bayesStatus"]["runId"], "legacy-r1");

    // Add Wave-6 DB WITHOUT its own sidecar: Wave-6 becomes default, and MUST NOT inherit legacy sidecar.
    seed_minimal_solo_db(
        &data.join("solo-bayes-wave6.sqlite"),
        "w6-r1",
        "sh-w6",
        "sh/w6",
    )
    .await?;

    let w6_no_sidecar_bytes = load_solo_dataset_bytes_cached(&cfg, &cache, None).await?;
    let w6_no_sidecar: Value = serde_json::from_slice(&w6_no_sidecar_bytes)?;
    assert_eq!(w6_no_sidecar["dataset"], "bayes-wave6");
    assert_eq!(
        w6_no_sidecar["availableDatasets"],
        json!(["bayes-wave6", "bayes", "v7"])
    );
    assert_eq!(
        w6_no_sidecar["datasetLabels"]["bayes-wave6"],
        "Wave 6 · Per-Seed Cross-Mode Bayes"
    );
    assert!(
        w6_no_sidecar["bayesStatus"].is_null(),
        "bayes-wave6 must not serve legacy solo-bayes-status.json"
    );

    // Non-bayes dataset (v7) also receives null bayesStatus.
    let v7_bytes = load_solo_dataset_bytes_cached(&cfg, &cache, Some("v7")).await?;
    let v7: Value = serde_json::from_slice(&v7_bytes)?;
    assert_eq!(v7["dataset"], "v7");
    assert!(v7["bayesStatus"].is_null());

    // Add Wave-6 status sidecar: strict bidirectional isolation & liveSync advancement.
    let w6_status = data.join("solo-bayes-wave6-status.json");
    let fp_before = get_solo_fingerprint(&cfg);
    let ov_before = load_manifest_cached(&cfg, &cache, false).await["screens"]["overview"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    write_json_atomic(&w6_status, &make_status("w6-r1", Some("per-seed"), 1), true)?;

    let fp_after_create = get_solo_fingerprint(&cfg);
    assert_ne!(fp_before, fp_after_create);
    assert!(fp_after_create.contains("bayes-status:bayes-wave6:"));
    assert!(fp_after_create.contains("bayes-status:bayes:"));

    // Convergence prefers solo-bayes-wave6-status.json over legacy solo-bayes-status.json.
    let ov_after_create = load_manifest_cached(&cfg, &cache, false).await["screens"]["overview"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert_ne!(ov_before, ov_after_create);
    assert!(
        ov_after_create.contains("solo-bayes-wave6-status.json"),
        "expected screens.overview to track solo-bayes-wave6-status.json, got: {ov_after_create}"
    );

    let w6_bytes = load_solo_dataset_bytes_cached(&cfg, &cache, Some("bayes-wave6")).await?;
    let w6: Value = serde_json::from_slice(&w6_bytes)?;
    assert_eq!(w6["bayesStatus"]["runId"], "w6-r1");
    assert_eq!(w6["bayesStatus"]["deckMode"], "per-seed");
    assert_eq!(w6["bayesStatus"]["iteration"], 1);

    let legacy_bytes = load_solo_dataset_bytes_cached(&cfg, &cache, Some("bayes")).await?;
    let legacy: Value = serde_json::from_slice(&legacy_bytes)?;
    assert_eq!(legacy["bayesStatus"]["runId"], "legacy-r1");
    assert_eq!(legacy["bayesStatus"]["iteration"], 2);
    assert!(legacy["bayesStatus"].get("deckMode").is_none());

    // Updating Wave-6 status advances liveSync fingerprint and invalidates cached Wave-6 payload.
    write_json_atomic(&w6_status, &make_status("w6-r1", Some("per-seed"), 5), true)?;
    let fp_after_update = get_solo_fingerprint(&cfg);
    assert_ne!(fp_after_create, fp_after_update);

    let w6_updated_bytes =
        load_solo_dataset_bytes_cached(&cfg, &cache, Some("bayes-wave6")).await?;
    let w6_updated: Value = serde_json::from_slice(&w6_updated_bytes)?;
    assert_eq!(w6_updated["bayesStatus"]["iteration"], 5);

    Ok(())
}
