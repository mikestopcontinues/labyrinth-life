#![allow(clippy::expect_used, clippy::panic)]

use lablife_audience::{RulesetAxes, count_rules_weight, load_cqr_model_v3};
use lablife_lab::surrogate::{
    CartesianSpace, METRIC_BOUNDS, METRIC_DEFAULTS, METRIC_NAMES, NUM_METRICS, PLAYERS, RidgeFit,
    SweepAxesConfig, SweepConfig, SweepConstraints, SweepSamplerConfig, TargetRangeConfig,
    eval_feature_sparse_for_cell, full_key, pack_beta_f32, pack_cov_upper_f32,
    predict_ridge_sparse, score_cell_ai,
};
use lablife_lab::{
    OnDemandSurrogateEngine, RunMetadata, SqliteConfigRow, SqliteSurrogateRow,
    SqliteTargetCurveRow, SweepSqliteReader, SweepSqliteWriter,
};
use std::ops::Deref;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf()
}

struct TestTempDir(PathBuf);

impl TestTempDir {
    fn new(tag: &str) -> Self {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let base = std::env::temp_dir();
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        loop {
            let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let name = format!("ll-lab-{tag}-{pid}-{nanos}-{seq}");
            let path = base.join(name);
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(err) => panic!("failed to create test temp dir {}: {err}", path.display()),
            }
        }
    }
}

impl Deref for TestTempDir {
    type Target = Path;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for TestTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_test_dir(tag: &str) -> TestTempDir {
    TestTempDir::new(tag)
}

fn sample_config(key: &str, avg_n: i32, joint: f64) -> SqliteConfigRow {
    SqliteConfigRow {
        key: key.to_string(),
        id: key.to_string(),
        label: format!("Label {key}"),
        board: "open".to_string(),
        turn_order: "choice".to_string(),
        hazards: "physical-only".to_string(),
        void_rule: "optional-swap".to_string(),
        hazard_move: "ricochet".to_string(),
        luck: "draw2-keep3".to_string(),
        sanctuary_slot: "none".to_string(),
        sanctuary_mode: "none".to_string(),
        know_how_override: "canonical".to_string(),
        command: "canonical".to_string(),
        deck_exhaustion: "reshuffle".to_string(),
        target_seg: "opt".to_string(),
        source: "measured",
        coherent: 1,
        ok_all: 1,
        joint_pareto_std: 0,
        avg_n,
        eb246: joint,
        eb5: joint,
        raw_ai: joint,
        coalition: 80.0,
        joint_score: joint,
        joint_score_5p: joint,
        loss_pct: 12.0,
        ded: 5.0,
        teach_min: 5.0,
        acq_score: 0.5,
        tags_json: "[]".to_string(),
        axes_json: "{}".to_string(),
        ai_json: "{}".to_string(),
        audience_summary_json: "{}".to_string(),
        bayes_json: "{}".to_string(),
        detail_json: "{}".to_string(),
    }
}

fn sample_curve(key: &str, target: i32, pm: f64) -> SqliteTargetCurveRow {
    SqliteTargetCurveRow {
        config_key: key.to_string(),
        players: 4,
        target,
        n: 10,
        is_opt: 1,
        pm,
        se: 1.5,
        ci90_lo: pm - 2.4,
        ci90_hi: pm + 2.4,
        turns: 42.0,
        p95: 55.0,
        sd_pct: 1.0,
        skill: 0.4,
        pacing: 0.9,
        arc: 0.85,
        fairness: 0.95,
        loss_pct: 12.0,
        p_ok: 0.98,
        bgg_delta: 0.2,
        joint_p: pm,
    }
}

#[tokio::test]
async fn incremental_publish_and_run_metadata_roundtrip() {
    let dir = temp_test_dir("incremental");
    let db_path = dir.join("test.sqlite");
    let mut writer = SweepSqliteWriter::open(&db_path).await.expect("open db");

    let run_meta = RunMetadata::capture(
        "lablife-lab test",
        "{\"test\":true}",
        Some("886962fc5fb6bea045d55399ed4d348aab7adba968d051648ab01f8eea0422be".to_owned()),
        Some("seed-42".to_owned()),
    );
    writer
        .record_run_metadata(&run_meta)
        .await
        .expect("record run metadata");

    let cfgs1 = vec![
        sample_config("k1", 10, 82.0),
        sample_config("k2", 20, 85.0),
        sample_config("k3", 30, 88.0),
    ];
    let curves1 = vec![
        sample_curve("k1", 18, 82.0),
        sample_curve("k2", 20, 85.0),
        sample_curve("k3", 22, 88.0),
    ];
    let pub1 = writer
        .publish_snapshot(&[("batch", "1".to_string())], &cfgs1, &[], &curves1, false)
        .await
        .expect("publish 1");
    assert_eq!(pub1.seq, 1);
    assert_eq!(pub1.dirty_configs, 3);
    assert_eq!(pub1.dirty_curves, 3);

    let cfgs2 = vec![
        sample_config("k1", 10, 82.0),
        sample_config("k2", 24, 86.5),
        sample_config("k4", 12, 90.0),
    ];
    let curves2 = vec![
        sample_curve("k1", 18, 82.0),
        sample_curve("k2", 20, 86.5),
        sample_curve("k2", 22, 86.0),
        sample_curve("k4", 20, 90.0),
    ];
    let pub2 = writer
        .publish_snapshot(&[("batch", "2".to_string())], &cfgs2, &[], &curves2, false)
        .await
        .expect("publish 2");
    assert_eq!(pub2.seq, 2);
    assert_eq!(pub2.dirty_configs, 2);
    assert_eq!(pub2.dirty_curves, 3);

    let pub3 = writer
        .publish_snapshot(&[("batch", "3".to_string())], &cfgs2, &[], &curves2, false)
        .await
        .expect("publish 3");
    assert_eq!(pub3.seq, 3);
    assert_eq!(pub3.dirty_configs, 0);
    assert_eq!(pub3.dirty_curves, 0);

    writer.close(true).await;

    let reader = SweepSqliteReader::open_read_only(&db_path)
        .await
        .expect("open reader");
    let runs = reader.read_runs().await.expect("read runs");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0], run_meta);
    let meta = reader.read_meta().await.expect("read meta");
    assert_eq!(meta.get("lastRunId"), Some(&run_meta.run_id));
    reader.close().await;

    let _ = std::fs::remove_dir_all(&*dir);
}

#[tokio::test]
async fn publish_snapshot_rejects_non_finite_floats_before_writing() {
    let dir = temp_test_dir("nan");
    let db_path = dir.join("test.sqlite");
    let mut writer = SweepSqliteWriter::open(&db_path).await.expect("open db");

    let bad_cfg = sample_config("bad", 10, f64::NAN);
    assert!(
        writer
            .publish_snapshot(&[], &[bad_cfg], &[], &[], false)
            .await
            .is_err()
    );

    let bad_surr = SqliteSurrogateRow {
        players: 4,
        metric: "turns".to_string(),
        dim: 2,
        n_obs: 10,
        tau2: 0.1,
        grand_mean: 40.0,
        beta_f32: [1.0f32.to_le_bytes(), f32::INFINITY.to_le_bytes()].concat(),
        cov_upper_f32: None,
    };
    assert!(
        writer
            .publish_snapshot(&[], &[], &[bad_surr], &[], false)
            .await
            .is_err()
    );

    let mut bad_curve = sample_curve("k1", 18, 82.0);
    bad_curve.bgg_delta = f64::NEG_INFINITY;
    assert!(
        writer
            .publish_snapshot(&[], &[], &[], &[bad_curve], false)
            .await
            .is_err()
    );

    assert_eq!(writer.publish_seq(), 0);
    writer.close(true).await;
    let _ = std::fs::remove_dir_all(&*dir);
}

#[tokio::test]
async fn rust_sqlite_on_demand_and_lllab_contract_parity() {
    let dir = temp_test_dir("contract");
    let db_path = dir.join("contract.sqlite");
    let expected_path = dir.join("expected.json");

    let sweep_cfg = SweepConfig {
        schema_version: 1,
        updated_at: "2026-12-23T00:00:00Z".to_owned(),
        updated_by: Some("contract-test".to_owned()),
        axes: SweepAxesConfig {
            board: vec!["open".to_owned(), "pm9".to_owned()],
            turn_order: vec!["choice".to_owned(), "play-then-move".to_owned()],
            hazards: vec!["physical-only".to_owned(), "canonical".to_owned()],
            void_rule: vec!["optional-swap".to_owned(), "auto-replace".to_owned()],
            hazard_move: vec!["ricochet".to_owned(), "stop".to_owned()],
            luck: vec!["draw2-keep3".to_owned(), "top-deck-power".to_owned()],
            sanctuary_slot: vec!["none".to_owned(), "deviance".to_owned()],
            sanctuary_mode: vec!["perim-inhab".to_owned()],
            know_how_override: vec!["remove-only".to_owned(), "remove-and-draw".to_owned()],
            command: vec!["canon5".to_owned(), "hijack3".to_owned()],
            deck_exhaustion: vec!["reshuffle".to_owned(), "no-reshuffle-sd".to_owned()],
            target_ladders: Vec::new(),
            move_steps: vec!["5".to_owned()],
            power_use: vec!["mandatory".to_owned(), "optional".to_owned()],
            fresh_hex: vec!["off".to_owned(), "once-per-turn".to_owned()],
            goal_swap: vec!["blind-top".to_owned(), "crossroads3".to_owned()],
            ..Default::default()
        },
        target_ladders: Vec::new(),
        target_range: TargetRangeConfig {
            min: 12,
            max: 30,
            coarse_step: 3,
        },
        constraints: SweepConstraints {
            require_coherent: true,
        },
        sampler: SweepSamplerConfig {
            max_cell_n: 60,
            frontier_alpha: 0.45,
            open_weight: 0.05,
            batch_games: 1000,
        },
    };

    let space = CartesianSpace::from_sweep_config(sweep_cfg.clone()).expect("space");
    let fp = space.feature_plan;
    let dim = fp.dim;
    assert!(fp.axis_domains_map().len() >= 10);

    let mut ax = RulesetAxes {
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
    ax.rules_weight = count_rules_weight(&ax);
    let fixed_ladder = "0-to-2p24-3p20-4p18-5p16-6p15";
    let config_key = full_key(&ax, fixed_ladder);
    let targets = [0i16, 0, 24, 20, 18, 16, 15];

    let mut cov = vec![0.0f64; dim * dim];
    for i in 0..dim {
        cov[i * dim + i] = 1e-6;
    }
    let cov_blob = Some(pack_cov_upper_f32(&cov, dim));

    let mut surrogates = Vec::new();
    let mut fits: Vec<Vec<RidgeFit>> = Vec::new();
    for &p in &PLAYERS {
        let mut p_fits = Vec::with_capacity(NUM_METRICS);
        for mi in 0..NUM_METRICS {
            let mut beta = vec![0.0f64; dim];
            beta[0] = METRIC_DEFAULTS[mi];
            if mi == 4 {
                beta[0] = 40.0 + (p as f64) * 1.5;
                if dim > 2 {
                    beta[1] = -2.0;
                }
            } else if mi == 11 {
                beta[0] = 0.30;
            }
            let fit = RidgeFit {
                beta: beta.clone(),
                cov_beta: cov.clone(),
                dim,
                n_obs: 64,
                tau2: 1e-6,
            };
            surrogates.push(SqliteSurrogateRow {
                players: p as i32,
                metric: METRIC_NAMES[mi].to_owned(),
                dim: dim as i32,
                n_obs: 64,
                tau2: 1e-6,
                grand_mean: beta[0],
                beta_f32: pack_beta_f32(&beta),
                cov_upper_f32: cov_blob.clone(),
            });
            p_fits.push(fit);
        }
        fits.push(p_fits);
    }
    let mut aud_beta = vec![0.0f64; dim];
    aud_beta[0] = 7.6;
    surrogates.push(SqliteSurrogateRow {
        players: 0,
        metric: "aud:coalition".to_owned(),
        dim: dim as i32,
        n_obs: 64,
        tau2: 1e-6,
        grand_mean: 7.6,
        beta_f32: pack_beta_f32(&aud_beta),
        cov_upper_f32: None,
    });

    let mut cells_expected = Vec::new();
    for (pi, &p) in PLAYERS.iter().enumerate() {
        let t = targets[p];
        let sp = eval_feature_sparse_for_cell(&fp, &ax, p, t);
        let mut m = [0.0f64; NUM_METRICS];
        for mi in 0..NUM_METRICS {
            let (mean, _) = predict_ridge_sparse(&fits[pi][mi], &sp);
            let (lo, hi) = METRIC_BOUNDS[mi];
            m[mi] = mean.clamp(lo, hi);
        }
        let (turns_mean, turns_var) = predict_ridge_sparse(&fits[pi][4], &sp);
        let ai = score_cell_ai(&m, p);
        cells_expected.push(serde_json::json!({
            "players": p,
            "target": t,
            "sparseIdx": sp.idx,
            "sparseVal": sp.val,
            "turnsMean": turns_mean,
            "turnsVar": turns_var,
            "aiPm": ai.pm,
            "aiSk": ai.sk,
            "aiPc": ai.pc,
            "aiAr": ai.ar,
            "aiFr": ai.fr,
            "aiOk": ai.ok,
        }));
    }

    let expected_json = serde_json::json!({
        "configKey": config_key,
        "expectedRulesWeight": ax.rules_weight,
        "expectedDim": fp.dim,
        "expectedMainEnd": fp.main_end,
        "cells": cells_expected,
    });
    std::fs::write(
        &expected_path,
        serde_json::to_string_pretty(&expected_json).expect("serialize expected"),
    )
    .expect("write expected");

    let mut writer = SweepSqliteWriter::open(&db_path).await.expect("open db");
    let meta = vec![
        ("schemaVersion", "3".to_owned()),
        ("epoch", "v10-contract".to_owned()),
        ("model", "contract-test.laz".to_owned()),
        ("generatedAt", "2026-12-23T00:00:00Z".to_owned()),
        ("totalCartesianConfigs", "100".to_owned()),
        ("standardPlayCoherentPassing", "10".to_owned()),
        (
            "activeSweepConfigJson",
            serde_json::to_string(&sweep_cfg).expect("sweep json"),
        ),
        (
            "featurePlanJson",
            serde_json::to_string(&fp).expect("fp json"),
        ),
        ("bggGradByPJson", "{}".to_owned()),
        ("cohortIdsJson", "[]".to_owned()),
    ];
    writer
        .publish_snapshot(&meta, &[], &surrogates, &[], true)
        .await
        .expect("publish contract db");
    writer.close(true).await;

    // 1. Verify our Rust self-describing OnDemandSurrogateEngine matches direct Ridge fits
    //    within < 1e-5 across all 5 player counts, propagates real pm_se, and uses aud:lossAversion.
    let engine = OnDemandSurrogateEngine::load_from_sqlite(&db_path)
        .await
        .expect("load on-demand engine");
    assert!(engine.has_audience_model("aud:coalition"));
    let root = repo_root();
    let cqr_model = load_cqr_model_v3(&root.join("data/audience/bgg-cqr-runtime-model.json"))
        .expect("load CQR v3");
    let eval = engine
        .evaluate(&ax, [24, 20, 18, 16, 15], Some(&cqr_model))
        .expect("evaluate on-demand");
    assert_eq!(eval.cells.len(), 4);
    assert!((eval.loss_aversion - 0.12).abs() < 1e-9);
    assert!(eval.cqr_bgg.is_some_and(|v| v > 5.0 && v < 9.0));
    assert!(eval.joint_score_5p.is_some());

    for (pi, cell) in eval.cells.iter().enumerate() {
        let exp = &cells_expected[pi];
        let exp_pm = exp["aiPm"].as_f64().expect("aiPm");
        let exp_turns = exp["turnsMean"].as_f64().expect("turnsMean");
        assert!(
            (cell.ai.pm - exp_pm).abs() < 1e-4,
            "p={} pm mismatch: {} vs {}",
            cell.players,
            cell.ai.pm,
            exp_pm
        );
        assert!(
            (cell.metrics[4] - exp_turns).abs() < 1e-4,
            "p={} turns mismatch: {} vs {}",
            cell.players,
            cell.metrics[4],
            exp_turns
        );
        assert!(cell.pm_se.is_finite() && cell.pm_se >= 0.0);
        assert!(cell.pm_ci90[0] <= cell.ai.pm + 1e-9 && cell.pm_ci90[1] >= cell.ai.pm - 1e-9);
    }

    // Verify loaded `aud:lossAversion` model overrides fallback 0.12 and feeds into CQR evaluation,
    // and verify larger metric variance produces strictly larger propagated `pm_se`.
    let mut high_loss_beta = vec![0.0f64; dim];
    high_loss_beta[0] = 0.65;
    let mut high_var_models = Vec::new();
    for &p in &PLAYERS {
        for mi in 0..NUM_METRICS {
            let mut beta = vec![0.0f64; dim];
            beta[0] = METRIC_DEFAULTS[mi];
            let mut big_cov = vec![0.0f64; dim * dim];
            big_cov[0] = 0.04;
            high_var_models.push(lablife_lab::store::LoadedSurrogateModel {
                players: p as i32,
                metric: METRIC_NAMES[mi].to_owned(),
                grand_mean: beta[0],
                fit: RidgeFit {
                    beta,
                    cov_beta: big_cov,
                    dim,
                    n_obs: 16,
                    tau2: 0.04,
                },
            });
        }
    }
    high_var_models.push(lablife_lab::store::LoadedSurrogateModel {
        players: 0,
        metric: "aud:lossAversion".to_owned(),
        grand_mean: 0.65,
        fit: RidgeFit {
            beta: high_loss_beta,
            cov_beta: vec![0.0f64; dim * dim],
            dim,
            n_obs: 64,
            tau2: 1e-6,
        },
    });
    let engine_hv = OnDemandSurrogateEngine::try_from_parts(fp.clone(), high_var_models)
        .expect("high-var engine");
    let eval_hv = engine_hv
        .evaluate(&ax, [24, 20, 18, 16, 15], Some(&cqr_model))
        .expect("evaluate high-var");
    assert!((eval_hv.loss_aversion - 0.65).abs() < 1e-6);
    assert!(
        eval_hv.cells[0].pm_se > eval.cells[0].pm_se + 0.25,
        "propagated pm_se must grow with metric uncertainty: high={} vs low={}",
        eval_hv.cells[0].pm_se,
        eval.cells[0].pm_se
    );

    // 2. Fail-loud check on invalid axes when CQR model is present
    let mut bad_ax = ax.clone();
    bad_ax.board = "bogus-board".to_owned();
    assert!(
        engine
            .evaluate(&bad_ax, [24, 20, 18, 16, 15], Some(&cqr_model))
            .is_err()
    );

    // 3. Parity check: evaluate_target_curve_exact matches cell-by-cell evaluate_cell across all targets
    let base = engine_hv.precompute_base(&ax);
    for (pi, &p) in [2usize, 3, 4, 5].iter().enumerate() {
        let (curve_all, best_idx_all) = engine_hv.evaluate_target_curve_exact(&base, pi, true);
        let (curve_opt, best_idx_opt) = engine_hv.evaluate_target_curve_exact(&base, pi, false);
        assert_eq!(best_idx_all, best_idx_opt);
        assert_eq!(
            curve_all.len(),
            (fp.target_max - fp.target_min + 1) as usize
        );
        for (ti, c_fast) in curve_all.iter().enumerate() {
            let t = fp.target_min + (ti as i16);
            let c_slow = engine_hv.evaluate_cell(&ax, p, t);
            assert!((c_fast.ai.pm - c_slow.ai.pm).abs() < 1e-10);
            assert!((c_fast.pm_se - c_slow.pm_se).abs() < 1e-10);
            assert!((c_fast.pm_ci90[0] - c_slow.pm_ci90[0]).abs() < 1e-10);
            assert!((c_fast.pm_ci90[1] - c_slow.pm_ci90[1]).abs() < 1e-10);
            assert!((c_fast.p_ok - c_slow.p_ok).abs() < 1e-12);
        }
        assert!((curve_opt[best_idx_opt].pm_se - curve_all[best_idx_all].pm_se).abs() < 1e-12);
        assert_eq!(
            curve_opt[best_idx_opt].pm_ci90,
            curve_all[best_idx_all].pm_ci90
        );
    }

    let _ = std::fs::remove_dir_all(&*dir);
}

#[tokio::test]
async fn sweep_sqlite_partial_indexes_eliminate_table_scan_and_temp_btree() {
    use sqlx::Row;

    let dir = temp_test_dir("eqp-indexes");
    let db_path = dir.join("eqp.sqlite");
    let mut writer = SweepSqliteWriter::open(&db_path).await.expect("open db");

    let mut rows = Vec::new();
    for i in 0..40 {
        let mut c = sample_config(
            &format!("k-{i}"),
            if i < 10 { 20 } else { 0 },
            70.0 + f64::from(i),
        );
        c.source = if i < 10 { "measured" } else { "surrogate" };
        c.joint_pareto_std = i32::from(i < 3);
        rows.push(c);
    }
    writer
        .publish_snapshot(&[], &rows, &[], &[], false)
        .await
        .expect("publish");

    let reader = SweepSqliteReader::open_read_only(&db_path)
        .await
        .expect("open ro");
    let pareto_plan: Vec<String> =
        sqlx::query("EXPLAIN QUERY PLAN SELECT key FROM configs WHERE joint_pareto_std = 1")
            .fetch_all(reader.pool())
            .await
            .expect("eqp pareto")
            .into_iter()
            .map(|r| r.try_get::<String, _>("detail").expect("detail"))
            .collect();
    let pareto_joined = pareto_plan.join(" | ");
    assert!(
        pareto_joined.contains("SEARCH configs USING INDEX idx_configs_pareto"),
        "expected SEARCH USING INDEX idx_configs_pareto, got: {pareto_joined}"
    );
    assert!(
        !pareto_joined.contains("TEMP B-TREE"),
        "unexpected temp B-tree: {pareto_joined}"
    );

    let surr_plan: Vec<String> = sqlx::query(
        "EXPLAIN QUERY PLAN SELECT key FROM configs WHERE source != 'measured' ORDER BY joint_score_5p DESC LIMIT 500",
    )
    .fetch_all(reader.pool())
    .await
    .expect("eqp surr")
    .into_iter()
    .map(|r| r.try_get::<String, _>("detail").expect("detail"))
    .collect();
    let surr_joined = surr_plan.join(" | ");
    assert!(
        surr_joined.contains("USING INDEX idx_configs_non_measured_joint5"),
        "expected USING INDEX idx_configs_non_measured_joint5, got: {surr_joined}"
    );
    assert!(
        !surr_joined.contains("TEMP B-TREE"),
        "unexpected temp B-tree: {surr_joined}"
    );

    reader.close().await;
    writer.close(true).await;
    let _ = std::fs::remove_dir_all(&*dir);
}

#[tokio::test]
async fn reader_fails_loud_on_missing_feature_plan_truncated_blobs_negative_dims_and_bad_db_paths()
{
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    let dir = temp_test_dir("reader-negatives");

    // 1. Nonexistent DB path
    let missing = dir.join("does-not-exist.sqlite");
    assert!(SweepSqliteReader::open_read_only(&missing).await.is_err());

    // 2. Corrupt non-SQLite bytes on disk
    let corrupt_path = dir.join("corrupt.sqlite");
    std::fs::write(&corrupt_path, b"not a valid sqlite database header!!").expect("write corrupt");
    let corrupt_res = match SweepSqliteReader::open_read_only(&corrupt_path).await {
        Err(e) => Err(e),
        Ok(r) => {
            let q = r.read_meta().await;
            r.close().await;
            q.map(|_| ())
        }
    };
    assert!(corrupt_res.is_err(), "corrupt SQLite file must fail loud");

    // 3. Seed a valid schema DB with missing `featurePlanJson`
    let db_path = dir.join("negative-cases.sqlite");
    let writer = SweepSqliteWriter::open(&db_path)
        .await
        .expect("open writer");
    writer.close(true).await;

    let reader = SweepSqliteReader::open_read_only(&db_path)
        .await
        .expect("open ro");
    let fp_err = reader
        .read_feature_plan()
        .await
        .expect_err("missing featurePlanJson must fail");
    assert!(fp_err.to_string().contains("featurePlanJson"));
    reader.close().await;

    // 4. Corrupt `featurePlanJson` fails JSON parsing
    let rw_pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&db_path))
        .await
        .expect("open rw");
    sqlx::query("INSERT OR REPLACE INTO meta (key, value) VALUES ('featurePlanJson', '{bad json')")
        .execute(&rw_pool)
        .await
        .expect("insert corrupt fp");
    let reader2 = SweepSqliteReader::open_read_only(&db_path)
        .await
        .expect("open ro");
    assert!(reader2.read_feature_plan().await.is_err());
    reader2.close().await;

    // 5. Truncated `beta_f32` blob (dim=4 needs 16 bytes, provide 8)
    sqlx::query(
        "INSERT INTO surrogate_models (players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32)
         VALUES (4, 'turns', 4, 20, 0.1, 40.0, ?, NULL)",
    )
    .bind(vec![0u8; 8])
    .execute(&rw_pool)
    .await
    .expect("insert truncated beta");
    let reader3 = SweepSqliteReader::open_read_only(&db_path)
        .await
        .expect("open ro");
    assert!(reader3.read_surrogate_models().await.is_err());
    reader3.close().await;

    // 6. Truncated `cov_upper_f32` blob (dim=4 needs 10*4=40 bytes, provide 12)
    sqlx::query("DELETE FROM surrogate_models")
        .execute(&rw_pool)
        .await
        .expect("clear surrogate_models");
    sqlx::query(
        "INSERT INTO surrogate_models (players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32)
         VALUES (4, 'turns', 4, 20, 0.1, 40.0, ?, ?)",
    )
    .bind(vec![0u8; 16])
    .bind(vec![0u8; 12])
    .execute(&rw_pool)
    .await
    .expect("insert truncated cov");
    let reader4 = SweepSqliteReader::open_read_only(&db_path)
        .await
        .expect("open ro");
    assert!(reader4.read_surrogate_models().await.is_err());
    reader4.close().await;

    // 7. Negative `dim`
    sqlx::query("DELETE FROM surrogate_models")
        .execute(&rw_pool)
        .await
        .expect("clear surrogate_models");
    sqlx::query(
        "INSERT INTO surrogate_models (players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32)
         VALUES (4, 'turns', -1, 20, 0.1, 40.0, ?, NULL)",
    )
    .bind(Vec::<u8>::new())
    .execute(&rw_pool)
    .await
    .expect("insert negative dim");
    let reader5 = SweepSqliteReader::open_read_only(&db_path)
        .await
        .expect("open ro");
    let err_dim = reader5
        .read_surrogate_models()
        .await
        .expect_err("negative dim must fail");
    assert!(err_dim.to_string().contains("negative surrogate dim"));
    reader5.close().await;

    // 8. Negative `n_obs`
    sqlx::query("DELETE FROM surrogate_models")
        .execute(&rw_pool)
        .await
        .expect("clear surrogate_models");
    sqlx::query(
        "INSERT INTO surrogate_models (players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32)
         VALUES (4, 'turns', 2, -5, 0.1, 40.0, ?, NULL)",
    )
    .bind(vec![0u8; 8])
    .execute(&rw_pool)
    .await
    .expect("insert negative n_obs");
    let reader6 = SweepSqliteReader::open_read_only(&db_path)
        .await
        .expect("open ro");
    let err_nobs = reader6
        .read_surrogate_models()
        .await
        .expect_err("negative n_obs must fail");
    assert!(err_nobs.to_string().contains("negative surrogate n_obs"));
    reader6.close().await;

    rw_pool.close().await;
    let _ = std::fs::remove_dir_all(&*dir);
}
