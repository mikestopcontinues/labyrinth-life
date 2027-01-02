use super::batch_builder::build_batch_from_plan;
use super::history_tests::{
    PipelineRunOutput, insert_ruleset_cells, mk_baseline_axes, mk_measured_cell, mk_sweep_cfg,
    run_pipeline_stages, vec_s,
};
use super::snapshot_pool::make_historical_grid_config;
use lablife_lab::surrogate::{BoardId, CartesianSpace, SweepAxesConfig, rule_only_key};
use lablife_store::mp::{MP_SWEEP_SCHEMA_VERSION, SweepSqliteReader, SweepSqliteWriter};
use std::collections::{BTreeMap, HashSet};

#[test]
fn make_historical_grid_config_matches_cartesian_space_exactly() {
    let goal_swaps: Vec<String> = lablife_core::canonical_axis_catalog()
        .axes
        .iter()
        .find(|a| a.id == lablife_core::AxisId::GoalSwap)
        .expect("goal_swap axis")
        .options
        .iter()
        .filter(|o| o.in_sweep)
        .map(|o| o.value.to_owned())
        .collect();
    assert!(goal_swaps.contains(&"draw1-pick-hand".to_owned()));
    assert!(goal_swaps.contains(&"keep-goal-hand".to_owned()));

    let sweep_cfg = mk_sweep_cfg(
        SweepAxesConfig {
            board: vec_s(&["open", "pm18"]),
            hazard_move: vec_s(&["stop", "ricochet"]),
            fresh_hex: vec_s(&["off", "once-per-turn"]),
            goal_swap: goal_swaps.clone(),
            sanctuary_slot: vec_s(&["none", "know-how", "luck", "philosophy"]),
            sanctuary_mode: vec_s(&["self-or-perim", "card-only"]),
            luck: vec_s(&["draw3-keep3", "replace-hand"]),
            philosophy_mode: vec_s(&["discard-blind-top", "keep-goal-hand"]),
            command: vec_s(&["canon5", "hijack3"]),
            stealth_mode: vec_s(&["white-only", "local-teleport"]),
            charm_mode: vec_s(&["flip-only", "peek-and-swap"]),
            chapters_mode: vec_s(&["off", "three-act-33-66"]),
            side_hustle_mode: vec_s(&["off", "greed-only"]),
            greed_reinvention: vec_s(&["off", "on"]),
        },
        12,
        28,
        60,
    );
    let space = CartesianSpace::from_sweep_config(sweep_cfg).expect("space");
    for idx in (0..space.per_board_total).step_by(97) {
        for &bd in &space.boards {
            let expected = space.decode_index(bd, idx);
            let actual =
                make_historical_grid_config(&expected.axes, space.target_range).expect("hist cfg");
            assert_eq!(actual.id, expected.id);
            assert_eq!(actual.key, expected.key);
            assert_eq!(actual.label, expected.label);
            assert_eq!(actual.board, expected.board);
            assert_eq!(actual.target_seg, expected.target_seg);
            assert_eq!(actual.ladder_id, expected.ladder_id);
            assert_eq!(actual.targets_by_p, expected.targets_by_p);
            assert_eq!(actual.coherent, expected.coherent);
            assert_eq!(actual.axes, expected.axes);
        }
    }

    // Explicitly verify every sweepable `goal_swap` option produces a distinct, matching ID.
    let mut seen_ids = HashSet::new();
    for gs in &goal_swaps {
        let mut ax = mk_baseline_axes();
        ax.goal_swap.clone_from(gs);
        let hist = make_historical_grid_config(&ax, space.target_range).expect("hist cfg");
        let parsed = space.parse_active_key(&hist.key).expect("active match");
        assert_eq!(hist.id, parsed.id);
        assert!(seen_ids.insert(hist.id), "duplicate id for goal_swap={gs}");
    }
}

#[test]
fn open_unchecked_pm18_only_sweep_retains_open_history_safely() {
    let mut active_pm18 = mk_baseline_axes();
    active_pm18.board = "pm18".to_owned();

    let mut hist_open = mk_baseline_axes();
    hist_open.board = "open".to_owned();
    hist_open.hazard_move = "ricochet".to_owned();
    hist_open.command = "hijack3".to_owned();

    let mut measured = BTreeMap::new();
    insert_ruleset_cells(&mut measured, &active_pm18, 74.0);
    insert_ruleset_cells(&mut measured, &hist_open, 94.0);

    let pm18_only_cfg = mk_sweep_cfg(
        SweepAxesConfig {
            board: vec_s(&["pm18"]),
            hazard_move: vec_s(&["stop"]),
            fresh_hex: vec_s(&["off"]),
            goal_swap: vec_s(&["blind-top"]),
            sanctuary_slot: vec_s(&["none"]),
            sanctuary_mode: Vec::new(),
            luck: vec_s(&["draw3-keep3"]),
            philosophy_mode: vec_s(&["discard-blind-top"]),
            command: vec_s(&["canon5", "canon3"]),
            stealth_mode: vec_s(&["white-only"]),
            charm_mode: vec_s(&["flip-only"]),
            chapters_mode: vec_s(&["off"]),
            side_hustle_mode: vec_s(&["off"]),
            greed_reinvention: vec_s(&["off"]),
        },
        14,
        26,
        120,
    );

    let PipelineRunOutput {
        pool_stage,
        plan_stage,
        rows_out,
        snapshot_plan,
        space,
        ..
    } = run_pipeline_stages(&pm18_only_cfg, &measured);

    assert_eq!(plan_stage.headline_board, BoardId::Pm18);
    assert_eq!(rows_out.total_measured_configs, 1);
    assert_eq!(rows_out.all_measured_configs, 2);

    let key_hist_open = format!("{}|opt", rule_only_key(&hist_open));
    let hist_row = rows_out
        .sqlite_config_rows
        .iter()
        .find(|r| r.key == key_hist_open)
        .expect("unchecked open history retained");
    assert_eq!(hist_row.source, "measured");
    assert_eq!(hist_row.avg_n, 12);
    assert_eq!(hist_row.acq_score, 0.0);
    assert_eq!(hist_row.joint_pareto_std, 0);
    let bayes: serde_json::Value = serde_json::from_str(&hist_row.bayes_json).expect("bayes_json");
    assert_eq!(bayes["inActiveSweep"], serde_json::json!(false));
    assert_eq!(bayes["acquisitionBucket"], serde_json::json!("settled"));

    for bd in BoardId::ALL {
        for cand in pool_stage
            .measured_keys_by_board
            .get(&bd)
            .into_iter()
            .flatten()
        {
            assert_ne!(cand, &key_hist_open);
        }
    }

    let board_weights = space.board_weights();
    let batch = build_batch_from_plan(
        1,
        &snapshot_plan,
        &pm18_only_cfg,
        &space,
        &board_weights,
        &measured,
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &[],
    );
    assert!(!batch.tasks.is_empty());
    for task in &batch.tasks {
        assert_ne!(format!("{}|opt", rule_only_key(&task.axes)), key_hist_open);
    }
}

#[test]
fn inactive_sym_only_micro_scouts_are_omitted_while_skill_history_is_retained() {
    let active_meas = mk_baseline_axes();
    let mut hist_skill = mk_baseline_axes();
    hist_skill.hazard_move = "ricochet".to_owned();
    let mut hist_sym_only = mk_baseline_axes();
    hist_sym_only.hazard_move = "ricochet".to_owned();
    hist_sym_only.command = "hijack3".to_owned();

    let mut measured = BTreeMap::new();
    insert_ruleset_cells(&mut measured, &active_meas, 72.0);
    insert_ruleset_cells(&mut measured, &hist_skill, 91.0);
    let scout = mk_measured_cell(&hist_sym_only, 4, 18, 3, 0, 88.0);
    measured.insert(scout.cell_key.clone(), scout);

    let narrowed_cfg = mk_sweep_cfg(
        SweepAxesConfig {
            board: vec_s(&["open"]),
            hazard_move: vec_s(&["stop"]),
            fresh_hex: vec_s(&["off"]),
            goal_swap: vec_s(&["blind-top"]),
            sanctuary_slot: vec_s(&["none"]),
            sanctuary_mode: Vec::new(),
            luck: vec_s(&["draw3-keep3"]),
            philosophy_mode: vec_s(&["discard-blind-top"]),
            command: vec_s(&["canon5"]),
            stealth_mode: vec_s(&["white-only"]),
            charm_mode: vec_s(&["flip-only"]),
            chapters_mode: vec_s(&["off"]),
            side_hustle_mode: vec_s(&["off"]),
            greed_reinvention: vec_s(&["off"]),
        },
        14,
        26,
        120,
    );

    let PipelineRunOutput {
        pool_stage,
        rows_out,
        ..
    } = run_pipeline_stages(&narrowed_cfg, &measured);

    let key_skill = format!("{}|opt", rule_only_key(&hist_skill));
    let key_sym = format!("{}|opt", rule_only_key(&hist_sym_only));
    let rk_sym = rule_only_key(&hist_sym_only);

    // Surrogate target index keeps the Sym-only scout cell for fitting.
    assert!(pool_stage.measured_targets_by_rule.contains_key(&rk_sym));
    // Inactive Sym-only 0-skill micro-scout must NOT bloat pool or mp-sweep.sqlite.
    assert!(!pool_stage.pool.iter().any(|c| c.key == key_sym));
    assert!(!rows_out.sqlite_config_rows.iter().any(|r| r.key == key_sym));
    // Inactive skill-measured config MUST remain retained.
    assert!(
        rows_out
            .sqlite_config_rows
            .iter()
            .any(|r| r.key == key_skill && r.source == "measured" && r.avg_n == 12)
    );
    assert_eq!(rows_out.total_measured_configs, 1);
    assert_eq!(rows_out.all_measured_configs, 2);
}

#[test]
fn wide_then_narrow_sqlite_roundtrip_preserves_all_skill_measured_rows() {
    let mut cfg_open_stop = mk_baseline_axes();
    cfg_open_stop.command = "canon5".to_owned();
    let mut cfg_open_rico = mk_baseline_axes();
    cfg_open_rico.hazard_move = "ricochet".to_owned();
    cfg_open_rico.command = "hijack3".to_owned();
    let mut cfg_pm18_rico = cfg_open_rico.clone();
    cfg_pm18_rico.board = "pm18".to_owned();

    let mut measured = BTreeMap::new();
    insert_ruleset_cells(&mut measured, &cfg_open_stop, 74.0);
    insert_ruleset_cells(&mut measured, &cfg_open_rico, 89.0);
    insert_ruleset_cells(&mut measured, &cfg_pm18_rico, 92.0);

    let wide_cfg = mk_sweep_cfg(
        SweepAxesConfig {
            board: vec_s(&["open", "pm18"]),
            hazard_move: vec_s(&["stop", "ricochet"]),
            fresh_hex: vec_s(&["off"]),
            goal_swap: vec_s(&["blind-top"]),
            sanctuary_slot: vec_s(&["none"]),
            sanctuary_mode: Vec::new(),
            luck: vec_s(&["draw3-keep3"]),
            philosophy_mode: vec_s(&["discard-blind-top"]),
            command: vec_s(&["canon5", "hijack3"]),
            stealth_mode: vec_s(&["white-only"]),
            charm_mode: vec_s(&["flip-only"]),
            chapters_mode: vec_s(&["off"]),
            side_hustle_mode: vec_s(&["off"]),
            greed_reinvention: vec_s(&["off"]),
        },
        14,
        26,
        120,
    );
    let narrow_cfg = mk_sweep_cfg(
        SweepAxesConfig {
            board: vec_s(&["open"]),
            hazard_move: vec_s(&["stop"]),
            fresh_hex: vec_s(&["off"]),
            goal_swap: vec_s(&["blind-top"]),
            sanctuary_slot: vec_s(&["none"]),
            sanctuary_mode: Vec::new(),
            luck: vec_s(&["draw3-keep3"]),
            philosophy_mode: vec_s(&["discard-blind-top"]),
            command: vec_s(&["canon5"]),
            stealth_mode: vec_s(&["white-only"]),
            charm_mode: vec_s(&["flip-only"]),
            chapters_mode: vec_s(&["off"]),
            side_hustle_mode: vec_s(&["off"]),
            greed_reinvention: vec_s(&["off"]),
        },
        14,
        26,
        120,
    );

    let wide_out = run_pipeline_stages(&wide_cfg, &measured);
    let narrow_out = run_pipeline_stages(&narrow_cfg, &measured);
    assert_eq!(wide_out.rows_out.all_measured_configs, 3);
    assert_eq!(narrow_out.rows_out.total_measured_configs, 1);
    assert_eq!(narrow_out.rows_out.all_measured_configs, 3);

    let tmp = tempfile::tempdir().expect("tempdir");
    let db_path = tmp.path().join("mp-sweep.sqlite");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    rt.block_on(async {
        let mut writer = SweepSqliteWriter::open(&db_path)
            .await
            .expect("open writer");
        let meta = vec![("schemaVersion", MP_SWEEP_SCHEMA_VERSION.to_string())];
        let _ = writer
            .publish_snapshot(
                &meta,
                &wide_out.rows_out.sqlite_config_rows,
                &[],
                &wide_out.curves,
                false,
            )
            .await
            .expect("publish wide");
        let _ = writer
            .publish_snapshot(
                &meta,
                &narrow_out.rows_out.sqlite_config_rows,
                &[],
                &narrow_out.curves,
                false,
            )
            .await
            .expect("publish narrow");
        let mut conn = writer.pool().acquire().await.expect("acquire");
        let scores = SweepSqliteReader::read_measured_axis_scores(&mut conn)
            .await
            .expect("read scores");
        assert_eq!(scores.len(), 3);
        assert!(
            scores
                .iter()
                .any(|r| r.board == "pm18" && r.hazard_move == "ricochet" && r.avg_n == 12)
        );
        assert!(
            scores
                .iter()
                .any(|r| r.board == "open" && r.hazard_move == "ricochet" && r.avg_n == 12)
        );
        assert!(
            scores
                .iter()
                .any(|r| r.board == "open" && r.hazard_move == "stop" && r.avg_n == 12)
        );
        drop(conn);
        writer.close(true).await;
    });
}
