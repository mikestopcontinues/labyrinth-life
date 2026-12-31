#![allow(clippy::expect_used, clippy::panic)]

use jiff::Timestamp;
use lablife_store::io::{
    RunMetadata, ShutdownGuard, atomic_write_bytes, atomic_write_with_tmp, open_sqlite_read_only,
    unique_sibling_tmp_path, wal_checkpoint_truncate, write_json_atomic,
};
use lablife_store::mp::{
    IN_CLAUSE_CHUNK_SIZE, MP_SWEEP_SCHEMA_META_KEY, MP_SWEEP_SCHEMA_VERSION, SqliteConfigRow,
    SqliteSurrogateRow, SqliteTargetCurveRow, SweepSqliteReader, SweepSqliteWriter,
};
use lablife_store::solo::{
    SoloAblationRow, SoloConfigRow, SoloEvalRow, SoloScoreRow, SoloSqliteReader, SoloSqliteWriter,
    validate_solo_snapshot_finite,
};
use std::path::PathBuf;
use tempfile::TempDir;

fn test_temp_dir(tag: &str) -> TempDir {
    tempfile::Builder::new()
        .prefix(&format!("ll-store-{tag}-"))
        .tempdir()
        .expect("create test temp dir")
}

fn sample_config(key: &str, avg_n: i32, joint: f64) -> SqliteConfigRow {
    SqliteConfigRow {
        key: key.to_owned(),
        id: key.to_owned(),
        label: format!("Label {key}"),
        board: "open".to_owned(),
        hazard_move: "stop".to_owned(),
        fresh_hex: "off".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw3-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "on".to_owned(),
        target_seg: "opt".to_owned(),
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
        tags_json: "[]".to_owned(),
        axes_json: "{}".to_owned(),
        ai_json: "{}".to_owned(),
        audience_summary_json: "{}".to_owned(),
        bayes_json: "{}".to_owned(),
        detail_json: format!(r#"{{"key":"{key}","cells":[]}}"#),
    }
}

fn sample_curve(key: &str, players: i32, target: i32, pm: f64) -> SqliteTargetCurveRow {
    SqliteTargetCurveRow {
        config_key: key.to_owned(),
        players,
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

fn sample_solo_eval(run_id: &str, config_id: &str, tier: &str) -> SoloEvalRow {
    SoloEvalRow {
        run_id: run_id.to_owned(),
        config_id: config_id.to_owned(),
        agent_tier: tier.to_owned(),
        num_games: 32,
        win_rate: 0.55,
        avg_turns: 24.0,
        avg_progress_norm: 0.82,
        zero_exit_rate: 0.02,
        pure_rotary_rate: 0.03,
        stall_rotary_rate: 0.01,
        unique_coord_ratio: 0.92,
        charm_cmd_pick_rate: 0.48,
        charm_cmd_offer_rate: 1.8,
        sanctuary_use_rate: 0.4,
        clutch_rate: 0.22,
        walking_dead_frac: 0.04,
        avg_q_gap: 0.11,
        avg_max_no_progress: 2.5,
        min_power_pick_rate: 0.18,
        defeat_reasons_json: "{}".to_owned(),
        power_offered_json: "[]".to_owned(),
        power_picked_json: "[]".to_owned(),
        mode_metrics_json: r#"{"victory_lap_frac":0.12}"#.to_owned(),
    }
}

fn sample_solo_score(run_id: &str, config_id: &str, total: f64) -> SoloScoreRow {
    SoloScoreRow {
        run_id: run_id.to_owned(),
        config_id: config_id.to_owned(),
        total,
        sk: 80.0,
        dr: 82.0,
        tn: 84.0,
        ae: 86.0,
        sf: 85.0,
        mn: 78.0,
        pass_phase0: true,
        notes: "ok".to_owned(),
    }
}

#[test]
fn atomic_io_writes_and_cleans_up_on_error() {
    let dir = test_temp_dir("atomic-io");
    let bin_path = dir.path().join("nested/payload.bin");
    atomic_write_bytes(&bin_path, b"hello-atomic").expect("atomic bytes");
    assert_eq!(
        std::fs::read(&bin_path).expect("read bytes"),
        b"hello-atomic"
    );

    let json_path = dir.path().join("nested/state.json");
    write_json_atomic(&json_path, &serde_json::json!({"round": 7}), true).expect("atomic json");
    let raw = std::fs::read_to_string(&json_path).expect("read json");
    assert!(raw.ends_with('\n'));
    let parsed: serde_json::Value = serde_json::from_str(&raw).expect("parse json");
    assert_eq!(parsed["round"], 7);

    let tmp_bpk = unique_sibling_tmp_path(&dir.path().join("best.bpk"), ".bpk");
    assert!(tmp_bpk.to_string_lossy().ends_with(".bpk"));
    assert!(tmp_bpk.to_string_lossy().contains(".tmp."));

    let target = dir.path().join("nested/checkpoint.bpk");
    atomic_write_with_tmp(&target, ".bpk", |tmp| -> Result<(), std::io::Error> {
        std::fs::write(tmp, b"v1-good")
    })
    .expect("v1");

    let mut observed_tmp = None;
    let err = atomic_write_with_tmp(&target, ".bpk", |tmp| -> Result<(), &'static str> {
        observed_tmp = Some(tmp.to_path_buf());
        let _ = std::fs::write(tmp, b"partial-bad");
        Err("simulated serialization failure")
    })
    .expect_err("failing callback must error");
    assert!(err.to_string().contains("simulated serialization failure"));
    assert!(!observed_tmp.expect("tmp recorded").exists());
    assert_eq!(std::fs::read(&target).expect("v1 intact"), b"v1-good");

    let missing_err = atomic_write_with_tmp(&target, ".bpk", |_tmp| Ok::<(), &str>(()))
        .expect_err("missing temp file must fail at fsync");
    assert!(missing_err.to_string().contains("fsync temp"));
    assert_eq!(std::fs::read(&target).expect("v1 still intact"), b"v1-good");
}

#[test]
fn run_metadata_capture_and_shutdown_guard_work() {
    let meta_a = RunMetadata::capture(
        "lablife-az sweep --dry-run",
        r#"{"axis":"board","players":4}"#,
        Some("abc123def456".to_owned()),
        Some("seed-42".to_owned()),
    );
    let meta_b = RunMetadata::capture(
        "lablife-az sweep --dry-run",
        r#"{"axis":"board","players":4}"#,
        None,
        None,
    );
    assert!(meta_a.run_id.starts_with("run-"));
    assert!(meta_a.started_at.parse::<Timestamp>().is_ok());
    assert_eq!(meta_a.config_hash, meta_b.config_hash);

    let guard = ShutdownGuard::install().expect("install shutdown guard");
    assert!(!guard.is_triggered());

    #[cfg(unix)]
    {
        let status = std::process::Command::new("kill")
            .args(["-TERM", &std::process::id().to_string()])
            .status()
            .expect("kill -TERM");
        assert!(status.success());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !guard.is_triggered() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(guard.is_triggered(), "SIGTERM must trigger ShutdownGuard");
    }
}

#[tokio::test]
async fn wal_checkpoint_truncate_flushes_wal_to_zero_bytes() {
    use sqlx::Row;
    use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

    let tmp = test_temp_dir("wal-truncate");
    let db_path = tmp.path().join("wal.sqlite");
    let wal_path = PathBuf::from(format!("{}-wal", db_path.display()));
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&db_path)
                .create_if_missing(true)
                .journal_mode(SqliteJournalMode::Wal),
        )
        .await
        .expect("open WAL db");

    sqlx::query("PRAGMA wal_autocheckpoint = 0;")
        .execute(&pool)
        .await
        .expect("disable autocheckpoint");
    sqlx::query("CREATE TABLE items (id INTEGER PRIMARY KEY, payload TEXT NOT NULL) STRICT;")
        .execute(&pool)
        .await
        .expect("create items");
    let payload = "x".repeat(2048);
    let mut tx = pool.begin().await.expect("tx");
    for id in 0..40i64 {
        sqlx::query("INSERT INTO items (id, payload) VALUES (?, ?);")
            .bind(id)
            .bind(&payload)
            .execute(&mut *tx)
            .await
            .expect("insert");
    }
    tx.commit().await.expect("commit");
    assert!(
        std::fs::metadata(&wal_path).expect("wal meta").len() > 0,
        "expected non-empty WAL"
    );

    wal_checkpoint_truncate(&pool).await;
    let wal_len_after = std::fs::metadata(&wal_path).map_or(0, |m| m.len());
    assert_eq!(wal_len_after, 0);
    pool.close().await;

    let ro = open_sqlite_read_only(&db_path, 1).await.expect("reopen ro");
    let count: i64 = sqlx::query("SELECT COUNT(*) FROM items;")
        .fetch_one(&ro)
        .await
        .expect("count")
        .try_get(0)
        .expect("decode");
    assert_eq!(count, 40);
    ro.close().await;
}

#[tokio::test]
async fn mp_incremental_publish_sorts_target_curves_deterministically_and_chunks_queries() {
    let dir = test_temp_dir("mp-incremental");
    let db_path = dir.path().join("mp.sqlite");
    let mut writer = SweepSqliteWriter::open(&db_path).await.expect("open db");

    let run_meta = RunMetadata::capture(
        "lablife-store test",
        r#"{"test":true}"#,
        Some("886962fc5fb6bea045d55399ed4d348aab7adba968d051648ab01f8eea0422be".to_owned()),
        Some("seed-42".to_owned()),
    );
    writer
        .record_run_metadata(&run_meta)
        .await
        .expect("record run metadata");

    // Seed > IN_CLAUSE_CHUNK_SIZE (256) configs so chunked IN (...) helpers span multiple batches.
    let n_cfgs = IN_CLAUSE_CHUNK_SIZE + 44;
    let cfgs: Vec<SqliteConfigRow> = (0..n_cfgs)
        .map(|i| {
            let mut c = sample_config(
                &format!("k-{i:04}"),
                10 + (i as i32),
                80.0 + (i as f64) * 0.01,
            );
            c.joint_pareto_std = i32::from(i < 5);
            c
        })
        .collect();
    let curves_order_a = vec![
        sample_curve("k-0000", 2, 18, 82.0),
        sample_curve("k-0000", 2, 20, 84.0),
        sample_curve("k-0000", 4, 16, 85.0),
        sample_curve("k-0299", 4, 18, 88.0),
    ];
    let pub1 = writer
        .publish_snapshot(
            &[("model", "v12".to_owned())],
            &cfgs,
            &[],
            &curves_order_a,
            false,
        )
        .await
        .expect("publish 1");
    assert_eq!(pub1.seq, 1);
    assert_eq!(pub1.dirty_configs, n_cfgs);
    assert_eq!(pub1.dirty_curves, 4);

    // Re-publish identical target_curves in REVERSED order -> dirty_curves MUST be 0!
    let mut curves_order_b = curves_order_a.clone();
    curves_order_b.reverse();
    let pub2 = writer
        .publish_snapshot(
            &[("model", "v12".to_owned())],
            &cfgs,
            &[],
            &curves_order_b,
            false,
        )
        .await
        .expect("publish 2");
    assert_eq!(pub2.seq, 2);
    assert_eq!(pub2.dirty_configs, 0);
    assert_eq!(
        pub2.dirty_curves, 0,
        "reordered identical target_curves must NOT trigger spurious delete/re-insert"
    );

    writer.close(true).await;

    let reader = SweepSqliteReader::open_read_only(&db_path)
        .await
        .expect("open reader");
    let mut tx = reader.pool().begin().await.expect("begin tx");
    let meta = SweepSqliteReader::read_meta(&mut tx).await.expect("meta");
    assert_eq!(meta.get("lastRunId"), Some(&run_meta.run_id));
    assert_eq!(
        SweepSqliteReader::read_publish_seq(&mut tx)
            .await
            .expect("seq"),
        Some("2".to_owned())
    );
    let runs = SweepSqliteReader::read_runs(&mut tx).await.expect("runs");
    assert_eq!(runs, vec![run_meta]);

    let all_keys: Vec<String> = (0..n_cfgs).map(|i| format!("k-{i:04}")).collect();
    let summaries = SweepSqliteReader::read_summary_configs_by_keys(&mut tx, &all_keys)
        .await
        .expect("chunked summaries");
    assert_eq!(summaries.len(), n_cfgs);

    let details = SweepSqliteReader::read_config_details_by_keys(&mut tx, &all_keys)
        .await
        .expect("chunked details");
    assert_eq!(details.len(), n_cfgs);

    let curves_map = SweepSqliteReader::read_target_curves_by_keys(&mut tx, &all_keys)
        .await
        .expect("chunked target curves");
    let k0_curves = curves_map.get("k-0000").expect("k-0000 curves");
    assert_eq!(k0_curves.len(), 3);
    assert_eq!(
        k0_curves
            .iter()
            .map(|c| (c.players, c.target))
            .collect::<Vec<_>>(),
        vec![(2, 18), (2, 20), (4, 16)]
    );

    tx.commit().await.expect("commit");
    reader.close().await;
}

#[tokio::test]
async fn mp_rejects_non_finite_floats_and_corrupt_blobs_and_uses_partial_indexes() {
    use sqlx::Row;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    let dir = test_temp_dir("mp-validation");
    let db_path = dir.path().join("mp.sqlite");
    let mut writer = SweepSqliteWriter::open(&db_path).await.expect("open db");

    assert!(
        writer
            .publish_snapshot(&[], &[sample_config("bad", 10, f64::NAN)], &[], &[], false)
            .await
            .is_err()
    );
    assert!(
        writer
            .publish_snapshot(
                &[],
                &[],
                &[SqliteSurrogateRow {
                    players: 4,
                    metric: "turns".to_owned(),
                    dim: 2,
                    n_obs: 10,
                    tau2: 0.1,
                    grand_mean: 40.0,
                    beta_f32: [1.0f32.to_le_bytes(), f32::INFINITY.to_le_bytes()].concat(),
                    cov_upper_f32: None,
                }],
                &[],
                false,
            )
            .await
            .is_err()
    );
    let mut bad_curve = sample_curve("k1", 4, 18, 82.0);
    bad_curve.bgg_delta = f64::NEG_INFINITY;
    assert!(
        writer
            .publish_snapshot(&[], &[], &[], &[bad_curve], false)
            .await
            .is_err()
    );
    assert_eq!(writer.publish_seq(), 0);

    // Partial index EQP check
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
        .expect("publish valid");
    writer.close(true).await;

    let reader = SweepSqliteReader::open_read_only(&db_path)
        .await
        .expect("open ro");
    let pareto_plan: String =
        sqlx::query("EXPLAIN QUERY PLAN SELECT key FROM configs WHERE joint_pareto_std = 1")
            .fetch_all(reader.pool())
            .await
            .expect("eqp pareto")
            .into_iter()
            .map(|r| r.try_get::<String, _>("detail").expect("detail"))
            .collect::<Vec<_>>()
            .join(" | ");
    assert!(pareto_plan.contains("idx_configs_pareto"));
    assert!(!pareto_plan.contains("TEMP B-TREE"));

    let mut conn = reader.acquire().await.expect("acquire");
    let fp_err = SweepSqliteReader::read_feature_plan_json(&mut conn)
        .await
        .expect_err("missing featurePlanJson");
    assert!(fp_err.to_string().contains("featurePlanJson"));
    drop(conn);
    reader.close().await;

    // Negative surrogate blob tests
    let rw = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&db_path))
        .await
        .expect("open rw");
    sqlx::query(
        "INSERT INTO surrogate_models (players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32)
         VALUES (4, 'turns', 4, 20, 0.1, 40.0, ?, NULL)",
    )
    .bind(vec![0u8; 8])
    .execute(&rw)
    .await
    .expect("insert truncated beta");
    let ro = SweepSqliteReader::open_read_only(&db_path)
        .await
        .expect("ro");
    let mut c = ro.acquire().await.expect("acq");
    assert!(
        SweepSqliteReader::read_surrogate_models(&mut c)
            .await
            .is_err()
    );
    drop(c);
    ro.close().await;

    sqlx::query("DELETE FROM surrogate_models")
        .execute(&rw)
        .await
        .expect("del");
    sqlx::query(
        "INSERT INTO surrogate_models (players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32)
         VALUES (4, 'turns', -1, 20, 0.1, 40.0, ?, NULL)",
    )
    .bind(Vec::<u8>::new())
    .execute(&rw)
    .await
    .expect("insert neg dim");
    let ro2 = SweepSqliteReader::open_read_only(&db_path)
        .await
        .expect("ro2");
    let mut c2 = ro2.acquire().await.expect("acq2");
    let err_dim = SweepSqliteReader::read_surrogate_models(&mut c2)
        .await
        .expect_err("neg dim");
    assert!(err_dim.to_string().contains("negative surrogate dim"));
    drop(c2);
    ro2.close().await;
    rw.close().await;
}

#[tokio::test]
async fn solo_strict_store_embeds_run_metadata_validates_floats_and_reads_legacy_dbs() {
    use sqlx::Row;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    let dir = test_temp_dir("solo-strict");
    let db_path = dir.path().join("solo wave5.sqlite");
    let writer = SoloSqliteWriter::open(&db_path)
        .await
        .expect("open solo db");

    // Verify tables are created STRICT
    let strict_sql: String = sqlx::query(
        "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'solo_evaluations'",
    )
    .fetch_one(writer.pool())
    .await
    .expect("table sql")
    .try_get(0)
    .expect("decode sql");
    assert!(
        strict_sql.to_uppercase().contains("STRICT"),
        "solo tables must be STRICT: {strict_sql}"
    );

    let run_meta = RunMetadata::capture(
        "lablife-solo-az sweep --matrix wave5",
        "matrix=wave5;games=32",
        None,
        Some("p15".to_owned()),
    );
    writer
        .insert_run("wave5-run-1", &run_meta, 32, "strict solo test")
        .await
        .expect("insert_run");
    writer
        .upsert_config(&SoloConfigRow {
            config_id: "cfg-tour-1".to_owned(),
            archetype: "patron-tour".to_owned(),
            label: "Tour Champ".to_owned(),
            is_control: false,
            config_json: r#"{"common":{}}"#.to_owned(),
        })
        .await
        .expect("upsert_config");

    let eval_ok = sample_solo_eval("wave5-run-1", "cfg-tour-1", "az");
    let score_ok = sample_solo_score("wave5-run-1", "cfg-tour-1", 86.5);
    let abl_ok = SoloAblationRow {
        run_id: "wave5-run-1".to_owned(),
        base_config_id: "cfg-tour-1".to_owned(),
        ablation_config_id: "cfg-tour-abl".to_owned(),
        ablation_kind: "no-sanctuary".to_owned(),
        win_rate_delta: -0.12,
        progress_delta: -0.05,
        policy_jsd: 0.19,
        num_seeds: 120,
    };
    validate_solo_snapshot_finite(
        std::slice::from_ref(&eval_ok),
        std::slice::from_ref(&score_ok),
        std::slice::from_ref(&abl_ok),
    )
    .expect("valid finite snapshot");

    // Non-finite floats must be rejected before SQLite writes
    let mut bad_eval = eval_ok.clone();
    bad_eval.win_rate = f64::NAN;
    assert!(writer.insert_eval(&bad_eval).await.is_err());

    let mut bad_score = score_ok.clone();
    bad_score.total = f64::INFINITY;
    assert!(writer.insert_score(&bad_score).await.is_err());

    let mut bad_abl = abl_ok.clone();
    bad_abl.policy_jsd = f64::NEG_INFINITY;
    assert!(writer.insert_ablation(&bad_abl).await.is_err());

    writer.insert_eval(&eval_ok).await.expect("insert_eval");
    writer.insert_score(&score_ok).await.expect("insert_score");
    writer
        .insert_ablation(&abl_ok)
        .await
        .expect("insert_ablation");
    writer.close(true).await;

    let reader = SoloSqliteReader::open_read_only(&db_path)
        .await
        .expect("open solo ro");
    let mut tx = reader.pool().begin().await.expect("tx");
    let runs = SoloSqliteReader::read_runs(&mut tx).await.expect("runs");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].run_id, "wave5-run-1");
    assert_eq!(runs[0].command, run_meta.command);
    assert_eq!(runs[0].config_hash, run_meta.config_hash);

    let wave = SoloSqliteReader::read_wave_snapshot(&mut tx)
        .await
        .expect("wave");
    assert_eq!(wave.games_per_tier, 32);
    assert_eq!(wave.best_by_arch["patron-tour"].label, "Tour Champ");
    assert_eq!(wave.evals_by_config["cfg-tour-1"].len(), 1);

    let ds = SoloSqliteReader::read_dataset_snapshot(&mut tx)
        .await
        .expect("dataset");
    assert_eq!(ds.run.as_ref().expect("run").run_id, "wave5-run-1");
    assert_eq!(ds.configs.len(), 1);
    assert_eq!(ds.evals.len(), 1);
    assert_eq!(ds.ablations.len(), 1);
    tx.commit().await.expect("commit");
    reader.close().await;

    // Legacy non-STRICT solo DB lacking `pure_rotary_rate`, `stall_rotary_rate`, and `solo_ablations`
    let legacy_path = dir.path().join("solo-legacy.sqlite");
    let legacy_rw = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&legacy_path)
                .create_if_missing(true),
        )
        .await
        .expect("open legacy");
    for ddl in [
        "CREATE TABLE solo_runs (run_id TEXT, started_at TEXT, git_sha TEXT, host TEXT, games_per_tier INTEGER, notes TEXT)",
        "CREATE TABLE solo_configs (config_id TEXT, archetype TEXT, label TEXT, is_control INTEGER, config_json TEXT)",
        "CREATE TABLE solo_scores (run_id TEXT, config_id TEXT, total REAL, sk REAL, dr REAL, tn REAL, ae REAL, sf REAL, mn REAL, pass_phase0 INTEGER, notes TEXT)",
        "CREATE TABLE solo_evaluations (run_id TEXT, config_id TEXT, agent_tier TEXT, num_games INTEGER, win_rate REAL, avg_turns REAL, avg_progress_norm REAL, zero_exit_rate REAL, unique_coord_ratio REAL, charm_cmd_pick_rate REAL, charm_cmd_offer_rate REAL, sanctuary_use_rate REAL, clutch_rate REAL, walking_dead_frac REAL, avg_q_gap REAL, avg_max_no_progress REAL, min_power_pick_rate REAL, defeat_reasons_json TEXT, power_offered_json TEXT, power_picked_json TEXT, mode_metrics_json TEXT)",
    ] {
        sqlx::query(ddl).execute(&legacy_rw).await.expect("ddl");
    }
    sqlx::query(
        "INSERT INTO solo_runs VALUES ('r0', '2026-12-01T00:00:00Z', 'abc', 'local', 64, 'legacy')",
    )
    .execute(&legacy_rw)
    .await
    .expect("ins run");
    sqlx::query("INSERT INTO solo_configs VALUES ('c0', 'shadow-hunt', 'Old Hunt', 0, '{}')")
        .execute(&legacy_rw)
        .await
        .expect("ins cfg");
    sqlx::query("INSERT INTO solo_scores VALUES ('r0', 'c0', 79.0, 75.0, 80.0, 80.0, 80.0, 80.0, 80.0, 1, 'old')")
        .execute(&legacy_rw)
        .await
        .expect("ins score");
    sqlx::query("INSERT INTO solo_evaluations VALUES ('r0', 'c0', 'clb32', 64, 0.5, 25.0, 0.8, 0.02, 0.9, 0.4, 1.5, 0.3, 0.2, 0.05, 0.1, 2.0, 0.2, '{}', '[]', '[]', '{}')")
        .execute(&legacy_rw)
        .await
        .expect("ins eval");
    legacy_rw.close().await;

    let legacy_ro = SoloSqliteReader::open_read_only(&legacy_path)
        .await
        .expect("open legacy ro");
    let mut tx = legacy_ro.pool().begin().await.expect("tx");
    let legacy_ds = SoloSqliteReader::read_dataset_snapshot(&mut tx)
        .await
        .expect("legacy read");
    assert_eq!(legacy_ds.configs.len(), 1);
    assert_eq!(legacy_ds.evals[0].pure_rotary_rate, 0.0);
    assert_eq!(legacy_ds.evals[0].stall_rotary_rate, None);
    assert!(legacy_ds.ablations.is_empty());
    tx.commit().await.expect("commit");
    legacy_ro.close().await;

    // Negative control 1: corrupt `solo_ablations` schema MUST fail loud rather than silently returning empty
    let corrupt_ab_path = dir.path().join("solo-corrupt-ablations.sqlite");
    let corrupt_ab_rw = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&corrupt_ab_path)
                .create_if_missing(true),
        )
        .await
        .expect("open corrupt ab");
    for ddl in [
        "CREATE TABLE solo_runs (run_id TEXT, started_at TEXT, git_sha TEXT, host TEXT, games_per_tier INTEGER, notes TEXT)",
        "CREATE TABLE solo_configs (config_id TEXT, archetype TEXT, label TEXT, is_control INTEGER, config_json TEXT)",
        "CREATE TABLE solo_scores (run_id TEXT, config_id TEXT, total REAL, sk REAL, dr REAL, tn REAL, ae REAL, sf REAL, mn REAL, pass_phase0 INTEGER, notes TEXT)",
        "CREATE TABLE solo_evaluations (run_id TEXT, config_id TEXT, agent_tier TEXT, num_games INTEGER, win_rate REAL, avg_turns REAL, avg_progress_norm REAL, zero_exit_rate REAL, unique_coord_ratio REAL, charm_cmd_pick_rate REAL, charm_cmd_offer_rate REAL, sanctuary_use_rate REAL, clutch_rate REAL, walking_dead_frac REAL, avg_q_gap REAL, avg_max_no_progress REAL, min_power_pick_rate REAL, defeat_reasons_json TEXT, power_offered_json TEXT, power_picked_json TEXT, mode_metrics_json TEXT)",
        "CREATE TABLE solo_ablations (run_id TEXT, bad_col TEXT)",
    ] {
        sqlx::query(ddl).execute(&corrupt_ab_rw).await.expect("ddl");
    }
    corrupt_ab_rw.close().await;
    let corrupt_ab_ro = SoloSqliteReader::open_read_only(&corrupt_ab_path)
        .await
        .expect("open corrupt ab ro");
    let mut tx = corrupt_ab_ro.pool().begin().await.expect("tx");
    let corrupt_ab_err = SoloSqliteReader::read_dataset_snapshot(&mut tx).await;
    assert!(
        corrupt_ab_err.is_err(),
        "corrupt solo_ablations schema must fail loud"
    );
    tx.rollback().await.expect("rollback");
    corrupt_ab_ro.close().await;

    // Negative control 2: missing `solo_evaluations` table MUST fail loud
    let missing_eval_path = dir.path().join("solo-missing-evals.sqlite");
    let missing_eval_rw = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&missing_eval_path)
                .create_if_missing(true),
        )
        .await
        .expect("open missing eval");
    for ddl in [
        "CREATE TABLE solo_runs (run_id TEXT, started_at TEXT, git_sha TEXT, host TEXT, games_per_tier INTEGER, notes TEXT)",
        "CREATE TABLE solo_configs (config_id TEXT, archetype TEXT, label TEXT, is_control INTEGER, config_json TEXT)",
        "CREATE TABLE solo_scores (run_id TEXT, config_id TEXT, total REAL, sk REAL, dr REAL, tn REAL, ae REAL, sf REAL, mn REAL, pass_phase0 INTEGER, notes TEXT)",
    ] {
        sqlx::query(ddl)
            .execute(&missing_eval_rw)
            .await
            .expect("ddl");
    }
    missing_eval_rw.close().await;
    let missing_eval_ro = SoloSqliteReader::open_read_only(&missing_eval_path)
        .await
        .expect("open missing eval ro");
    let mut tx = missing_eval_ro.pool().begin().await.expect("tx");
    let missing_eval_err = SoloSqliteReader::read_dataset_snapshot(&mut tx).await;
    assert!(
        missing_eval_err.is_err(),
        "missing solo_evaluations table must fail loud"
    );
    tx.rollback().await.expect("rollback");
    missing_eval_ro.close().await;
}

#[test]
fn gpu_lease_acquire_busy_stale_recovery_and_drop_ownership() {
    use lablife_store::{
        GpuLease, GpuLeaseRecord, StoreError, inspect_gpu_lease, is_pid_alive_os, write_json_atomic,
    };

    let dir = tempfile::Builder::new()
        .prefix("lablife-gpu-lock-test-")
        .tempdir()
        .expect("temp dir");
    let lock_path = dir.path().join("gpu.lock");

    // 1. Clean acquisition writes valid JSON and cleans up on drop.
    {
        let lease = GpuLease::acquire_with_liveness(
            &lock_path,
            "ll-multi-rules",
            "lablife-az train",
            |_| true,
        )
        .expect("initial acquire");
        assert_eq!(lease.record().owner, "ll-multi-rules");
        assert_eq!(lease.record().pid, std::process::id());
        let inspected = inspect_gpu_lease(&lock_path)
            .expect("inspect")
            .expect("present");
        assert_eq!(inspected, *lease.record());

        // 2. Concurrent acquisition while holder is live MUST fail with GpuBusy.
        let busy = GpuLease::acquire_with_liveness(
            &lock_path,
            "ll-solo-rules",
            "lablife-solo-az train",
            |_| true,
        )
        .expect_err("second acquire must fail with GpuBusy");
        let StoreError::GpuBusy { holder, .. } = busy else {
            panic!("expected GpuBusy, got {busy:?}");
        };
        assert_eq!(holder.owner, "ll-multi-rules");
        assert_eq!(holder.pid, std::process::id());
    }
    assert!(
        inspect_gpu_lease(&lock_path)
            .expect("inspect after drop")
            .is_none(),
        "dropping GpuLease must remove the lock file"
    );

    // 3. Stale lease from an exited PID on the same host is recovered automatically.
    let probe = GpuLease::acquire_with_liveness(&lock_path, "probe", "probe", |_| false)
        .expect("probe lease");
    let host = probe.record().host.clone();
    probe.release().expect("release probe");

    let stale_pid = std::process::id().wrapping_add(10_000).max(2);
    let stale_record = GpuLeaseRecord {
        owner: "ll-multi-rules".to_owned(),
        pid: stale_pid,
        command: "lablife-az bayes-explore".to_owned(),
        started_at: "2026-01-01T00:00:00Z".to_owned(),
        host: host.clone(),
    };
    write_json_atomic(&lock_path, &stale_record, true).expect("write stale record");

    let recovered = GpuLease::acquire_with_liveness(
        &lock_path,
        "ll-solo-rules",
        "lablife-solo-az train",
        |pid| pid != stale_pid,
    )
    .expect("stale lease must be recovered");
    assert_eq!(recovered.record().owner, "ll-solo-rules");

    // 4. Drop MUST NOT delete a lease if the file was replaced by another holder.
    let foreign_record = GpuLeaseRecord {
        owner: "other-host-owner".to_owned(),
        pid: 4242,
        command: "lablife-az train".to_owned(),
        started_at: "2026-12-29T00:00:00Z".to_owned(),
        host: "other-host".to_owned(),
    };
    write_json_atomic(&lock_path, &foreign_record, true).expect("write foreign record");
    drop(recovered);
    let surviving = inspect_gpu_lease(&lock_path)
        .expect("inspect surviving")
        .expect("foreign lock must survive stale drop");
    assert_eq!(surviving, foreign_record);

    // 5. Remote-host lease MUST NOT be evicted even if local PID liveness says false.
    let remote_err =
        GpuLease::acquire_with_liveness(&lock_path, "ll-multi-rules", "lablife-az train", |_| {
            false
        })
        .expect_err("remote-host lease must not be evicted");
    assert!(matches!(remote_err, StoreError::GpuBusy { .. }));

    // 6. Corrupt lock file MUST fail loud instead of silently overwriting.
    std::fs::write(&lock_path, "{corrupt json").expect("write corrupt");
    let corrupt_err =
        GpuLease::acquire_with_liveness(&lock_path, "ll-multi-rules", "lablife-az train", |_| {
            false
        })
        .expect_err("corrupt lock must fail loud");
    assert!(matches!(corrupt_err, StoreError::InvalidData(_)));

    // 7. OS PID liveness checks: pid 0 and > i32::MAX are rejected; current process is alive.
    assert!(!is_pid_alive_os(0));
    assert!(!is_pid_alive_os(u32::MAX));
    assert!(is_pid_alive_os(std::process::id()));

    // 8. "unknown-host" stale lock MUST NOT be evicted across hosts.
    let unknown_host_record = GpuLeaseRecord {
        owner: "unknown-owner".to_owned(),
        pid: stale_pid,
        command: "lablife-az train".to_owned(),
        started_at: "2026-12-29T00:00:00Z".to_owned(),
        host: "unknown-host".to_owned(),
    };
    write_json_atomic(&lock_path, &unknown_host_record, true).expect("write unknown-host");
    let unknown_err =
        GpuLease::acquire_with_liveness(&lock_path, "ll-multi-rules", "lablife-az train", |_| {
            false
        })
        .expect_err("unknown-host lock must not be evicted");
    assert!(matches!(unknown_err, StoreError::GpuBusy { .. }));

    // 9. Multi-threaded Barrier contention over a stale lock: strictly 1 winner, N-1 GpuBusy.
    let race_dir = tempfile::Builder::new()
        .prefix("lablife-gpu-lock-race-")
        .tempdir()
        .expect("race temp dir");
    let race_lock = race_dir.path().join("gpu.lock");
    write_json_atomic(&race_lock, &stale_record, true).expect("seed stale race lock");

    let n_threads = 8;
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(n_threads));
    let mut handles = Vec::with_capacity(n_threads);
    for idx in 0..n_threads {
        let bar = std::sync::Arc::clone(&barrier);
        let lp = race_lock.clone();
        handles.push(std::thread::spawn(move || {
            bar.wait();
            GpuLease::acquire_with_liveness(
                &lp,
                format!("worker-{idx}"),
                "lablife-az train",
                |pid| pid != stale_pid,
            )
        }));
    }

    let mut winners = Vec::new();
    let mut busy_count = 0usize;
    for handle in handles {
        match handle.join().expect("thread join") {
            Ok(lease) => winners.push(lease),
            Err(err) => {
                if matches!(err, StoreError::GpuBusy { .. }) {
                    busy_count += 1;
                } else {
                    panic!("unexpected contention error: {err:?}");
                }
            }
        }
    }
    assert_eq!(
        winners.len(),
        1,
        "exactly one contender must win stale-lock recovery"
    );
    assert_eq!(busy_count, n_threads - 1);
    let active = inspect_gpu_lease(&race_lock)
        .expect("inspect race winner")
        .expect("winner lease present");
    assert_eq!(active, *winners[0].record());
    winners.pop().expect("winner").release().expect("release");
    assert!(
        inspect_gpu_lease(&race_lock)
            .expect("inspect after race release")
            .is_none()
    );
}

#[tokio::test]
async fn solo_upsert_cell_atomic_commits_all_rows_and_rolls_back_on_error() {
    use lablife_store::{
        RunMetadata, SoloAblationRow, SoloConfigRow, SoloSqliteReader, SoloSqliteWriter,
    };
    use sqlx::Row;

    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-atomic-test-")
        .tempdir()
        .expect("temp dir");
    let db_path = dir.path().join("solo-atomic.sqlite");
    let writer = SoloSqliteWriter::open(&db_path)
        .await
        .expect("open solo db");
    let run_meta = RunMetadata::capture(
        "lablife-solo-az bayes-explore",
        "mode=cross;games=16",
        None,
        Some("atomic".to_owned()),
    );
    writer
        .insert_run("atomic-run-1", &run_meta, 16, "atomic cell test")
        .await
        .expect("insert_run");

    let cfg = SoloConfigRow {
        config_id: "cfg-hunt-atomic".to_owned(),
        archetype: "shadow-hunt".to_owned(),
        label: "Hunt Atomic".to_owned(),
        is_control: false,
        config_json: r#"{"common":{},"archetype":"shadow-hunt"}"#.to_owned(),
    };
    let evals = vec![
        sample_solo_eval("atomic-run-1", "cfg-hunt-atomic", "greedy"),
        sample_solo_eval("atomic-run-1", "cfg-hunt-atomic", "clb32"),
    ];
    let score = sample_solo_score("atomic-run-1", "cfg-hunt-atomic", 84.25);
    let ablations = vec![SoloAblationRow {
        run_id: "atomic-run-1".to_owned(),
        base_config_id: "cfg-hunt-atomic".to_owned(),
        ablation_config_id: "cfg-hunt-abl".to_owned(),
        ablation_kind: "no-torch".to_owned(),
        win_rate_delta: -0.15,
        progress_delta: -0.08,
        policy_jsd: 0.22,
        num_seeds: 64,
    }];

    // 1. Non-finite score rejects BEFORE opening the transaction, leaving zero partial rows.
    let mut nan_score = score.clone();
    nan_score.total = f64::NAN;
    assert!(
        writer
            .upsert_cell_atomic(&cfg, &evals, &nan_score, &ablations)
            .await
            .is_err()
    );

    // 2. Non-finite ablation rejects BEFORE opening the transaction, leaving zero partial rows.
    let mut nan_abl = ablations.clone();
    nan_abl[0].progress_delta = f64::NAN;
    assert!(
        writer
            .upsert_cell_atomic(&cfg, &evals, &score, &nan_abl)
            .await
            .is_err()
    );

    for (table, sql) in [
        ("solo_configs", "SELECT COUNT(*) FROM solo_configs"),
        ("solo_evaluations", "SELECT COUNT(*) FROM solo_evaluations"),
        ("solo_scores", "SELECT COUNT(*) FROM solo_scores"),
        ("solo_ablations", "SELECT COUNT(*) FROM solo_ablations"),
    ] {
        let count: i64 = sqlx::query(sql)
            .fetch_one(writer.pool())
            .await
            .expect("count query")
            .try_get(0)
            .expect("decode count");
        assert_eq!(count, 0, "{table} must have zero rows after rejected batch");
    }

    // 3. Mid-transaction SQL failure rolls back config and evaluations cleanly.
    sqlx::query(
        "CREATE TRIGGER fail_score_insert BEFORE INSERT ON solo_scores
         WHEN NEW.config_id = 'cfg-hunt-rollback'
         BEGIN SELECT RAISE(ABORT, 'simulated score failure'); END",
    )
    .execute(writer.pool())
    .await
    .expect("create rollback trigger");
    let rb_cfg = SoloConfigRow {
        config_id: "cfg-hunt-rollback".to_owned(),
        ..cfg.clone()
    };
    let rb_evals = vec![sample_solo_eval(
        "atomic-run-1",
        "cfg-hunt-rollback",
        "greedy",
    )];
    let rb_score = sample_solo_score("atomic-run-1", "cfg-hunt-rollback", 70.0);
    assert!(
        writer
            .upsert_cell_atomic(&rb_cfg, &rb_evals, &rb_score, &[])
            .await
            .is_err()
    );
    for (table, sql) in [
        ("solo_configs", "SELECT COUNT(*) FROM solo_configs"),
        ("solo_evaluations", "SELECT COUNT(*) FROM solo_evaluations"),
        ("solo_scores", "SELECT COUNT(*) FROM solo_scores"),
    ] {
        let count: i64 = sqlx::query(sql)
            .fetch_one(writer.pool())
            .await
            .expect("count query after rollback")
            .try_get(0)
            .expect("decode count after rollback");
        assert_eq!(
            count, 0,
            "{table} must have zero rows after mid-tx rollback"
        );
    }

    // 4. Valid batch commits config + multi-tier evals + score + ablations atomically.
    writer
        .upsert_cell_atomic(&cfg, &evals, &score, &ablations)
        .await
        .expect("atomic upsert");
    writer.close(true).await;

    let reader = SoloSqliteReader::open_read_only(&db_path)
        .await
        .expect("open solo ro");
    let mut tx = reader.pool().begin().await.expect("tx");
    let ds = SoloSqliteReader::read_dataset_snapshot(&mut tx)
        .await
        .expect("read dataset");
    tx.commit().await.expect("commit");
    reader.close().await;

    assert_eq!(ds.configs.len(), 1);
    assert_eq!(ds.configs[0].config_id, cfg.config_id);
    assert_eq!(ds.configs[0].archetype, cfg.archetype);
    assert_eq!(ds.configs[0].label, cfg.label);
    assert_eq!(ds.configs[0].config_json, cfg.config_json);
    assert_eq!(ds.configs[0].total, score.total);
    assert_eq!(ds.evals.len(), 2);
    let mut tiers: Vec<&str> = ds.evals.iter().map(|e| e.agent_tier.as_str()).collect();
    tiers.sort_unstable();
    assert_eq!(tiers, vec!["clb32", "greedy"]);
    assert_eq!(ds.ablations.len(), 1);
    assert_eq!(ds.ablations[0].ablation_config_id, "cfg-hunt-abl");
    assert_eq!(ds.ablations[0].policy_jsd, ablations[0].policy_jsd);
}

#[tokio::test]
async fn mp_v4_strict_schema_fails_closed_on_legacy_dbs_and_roundtrips_14_axes() {
    use sqlx::Row;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    let dir = test_temp_dir("mp-v4-strict");
    let v4_path = dir.path().join("mp-v4.sqlite");
    let mut writer = SweepSqliteWriter::open(&v4_path).await.expect("open v4 db");

    for table in [
        "meta",
        "runs",
        "configs",
        "surrogate_models",
        "target_curves",
    ] {
        let ddl: String =
            sqlx::query("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?")
                .bind(table)
                .fetch_one(writer.pool())
                .await
                .expect("table ddl")
                .try_get(0)
                .expect("decode ddl");
        assert!(
            ddl.to_uppercase().contains("STRICT"),
            "{table} must be STRICT: {ddl}"
        );
    }

    // Attempt to overwrite meta.schemaVersion with wrong value must fail before bumping seq.
    let bad_meta = [(MP_SWEEP_SCHEMA_META_KEY, "3".to_owned())];
    assert!(
        writer
            .publish_snapshot(&bad_meta, &[], &[], &[], false)
            .await
            .is_err()
    );
    assert_eq!(writer.publish_seq(), 0);

    let cfg = sample_config("v13-k0", 24, 88.5);
    writer
        .publish_snapshot(&[], &[cfg], &[], &[], false)
        .await
        .expect("publish v4 row");
    writer.close(true).await;

    let ro = SweepSqliteReader::open_read_only(&v4_path)
        .await
        .expect("open v4 ro");
    let mut conn = ro.acquire().await.expect("acquire");
    let meta = SweepSqliteReader::read_meta(&mut conn).await.expect("meta");
    assert_eq!(
        meta.get(MP_SWEEP_SCHEMA_META_KEY),
        Some(&MP_SWEEP_SCHEMA_VERSION.to_string())
    );
    let cols: Vec<String> = sqlx::query("PRAGMA table_info(configs)")
        .fetch_all(&mut *conn)
        .await
        .expect("pragma table_info")
        .into_iter()
        .map(|r| r.try_get::<String, _>("name").expect("col name"))
        .collect();
    for expected_col in [
        "board",
        "hazard_move",
        "fresh_hex",
        "goal_swap",
        "sanctuary_slot",
        "sanctuary_mode",
        "luck",
        "philosophy_mode",
        "command",
        "stealth_mode",
        "charm_mode",
        "chapters_mode",
        "side_hustle_mode",
        "greed_reinvention",
    ] {
        assert!(
            cols.iter().any(|c| c == expected_col),
            "missing v4 column {expected_col}"
        );
    }
    let stored_phil: String =
        sqlx::query_scalar("SELECT philosophy_mode FROM configs WHERE key = 'v13-k0'")
            .fetch_one(&mut *conn)
            .await
            .expect("select philosophy_mode");
    assert_eq!(stored_phil, "discard-blind-top");
    drop(conn);
    ro.close().await;

    // 1. Legacy v12-style DB (no schemaVersion meta, old v3 columns) must fail closed on BOTH open paths.
    let legacy_path = dir.path().join("legacy-v12.sqlite");
    let legacy_rw = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&legacy_path)
                .create_if_missing(true),
        )
        .await
        .expect("create legacy");
    sqlx::query("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT")
        .execute(&legacy_rw)
        .await
        .expect("legacy meta");
    sqlx::query("CREATE TABLE configs (key TEXT PRIMARY KEY, turn_order TEXT NOT NULL) STRICT")
        .execute(&legacy_rw)
        .await
        .expect("legacy configs");
    sqlx::query("INSERT INTO meta VALUES ('publishSeq', '42')")
        .execute(&legacy_rw)
        .await
        .expect("legacy seq");
    legacy_rw.close().await;

    assert!(SweepSqliteWriter::open(&legacy_path).await.is_err());
    assert!(
        SweepSqliteReader::open_read_only(&legacy_path)
            .await
            .is_err()
    );

    // 2. DB stamped schemaVersion = 3 must fail closed on BOTH open paths.
    let v3_path = dir.path().join("wrong-version.sqlite");
    let v3_rw = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&v3_path)
                .create_if_missing(true),
        )
        .await
        .expect("create v3");
    sqlx::query("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT")
        .execute(&v3_rw)
        .await
        .expect("v3 meta");
    sqlx::query("INSERT INTO meta VALUES ('schemaVersion', '3')")
        .execute(&v3_rw)
        .await
        .expect("v3 stamp");
    v3_rw.close().await;

    assert!(SweepSqliteWriter::open(&v3_path).await.is_err());
    assert!(SweepSqliteReader::open_read_only(&v3_path).await.is_err());

    // 3. Spoofed schemaVersion = 4 over legacy columns must fail closed.
    let spoof_path = dir.path().join("spoofed-v4.sqlite");
    let spoof_rw = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&spoof_path)
                .create_if_missing(true),
        )
        .await
        .expect("create spoof");
    sqlx::query("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT")
        .execute(&spoof_rw)
        .await
        .expect("spoof meta");
    sqlx::query("INSERT INTO meta VALUES ('schemaVersion', '4')")
        .execute(&spoof_rw)
        .await
        .expect("spoof stamp");
    sqlx::query("CREATE TABLE configs (key TEXT PRIMARY KEY, board TEXT NOT NULL) STRICT")
        .execute(&spoof_rw)
        .await
        .expect("spoof configs");
    spoof_rw.close().await;

    assert!(SweepSqliteWriter::open(&spoof_path).await.is_err());
    assert!(
        SweepSqliteReader::open_read_only(&spoof_path)
            .await
            .is_err()
    );
}
