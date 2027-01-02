use super::batch_builder::build_batch_from_plan;
use super::snapshot_bgg::run_stage4_and_stage5;
use super::snapshot_mc::run_stage3_mc;
use super::snapshot_plan::build_snapshot_plan;
use super::snapshot_pool::{build_active_pool, make_historical_grid_config};
use super::snapshot_rows::{build_config_rows, build_target_curve_rows};
use super::surrogate_fit::fit_surrogate_stage;
use super::target_opt::{Stage25Context, Stage25Scratch, evaluate_config_target_opt};
use super::types::{
    BayesExploreCliConfig, BggGradVec, RulesetTargetOpt, SnapshotCtx, SnapshotPlan,
};
use crate::bayes_worker::{CellOutput, CellUncertaintySummary};
use crate::rules_lab::{RawCellAccumulator, RulesLabAxes, build_rules_lab_row};
use lablife_audience::{AvatarCohortCard, AvatarCohortDeck};
use lablife_lab::surrogate::{
    BoardId, CartesianSpace, PLAYERS, PRIMARY_PLAYERS, SweepAxesConfig, SweepConfig,
    SweepConstraints, SweepSamplerConfig, TargetCurveBasis, TargetRangeConfig,
    eval_feature_sparse_avg, format_decoupled_label, rule_only_key, semantic_cell_key,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

fn mk_cli_cfg() -> BayesExploreCliConfig {
    BayesExploreCliConfig {
        checkpoint: PathBuf::from("checkpoints/dummy.llnn"),
        model_label: "alphazero-generalist-v13.llnn".to_owned(),
        state_dir: PathBuf::from("state"),
        sweep_config_path: PathBuf::from("sweep-config.json"),
        sqlite_path: PathBuf::from("mp-sweep.sqlite"),
        loops_path: PathBuf::from("loops.json"),
        sweep_status_path: PathBuf::from("sweep-status.json"),
        cohorts_path: PathBuf::from("avatar-cohorts.json"),
        wave: 1,
        workers: 2,
        fibers_per_bank: 4,
        max_iterations: 1,
        max_games: 0,
        mc_draws: 32,
        continuous: false,
        dry_run: true,
        load_wal_in_dry_run: false,
    }
}

fn mk_empty_deck() -> AvatarCohortDeck {
    AvatarCohortDeck {
        cohorts: vec![AvatarCohortCard {
            cohort_id: "test-euro".to_owned(),
            market_role: "core".to_owned(),
            weight: 1.0,
        }],
    }
}

fn mk_measured_cell(
    axes: &RulesLabAxes,
    players: usize,
    target: i16,
    sym_games: usize,
    ec_games: usize,
    pareto_mean: f32,
) -> CellOutput {
    let rk = rule_only_key(axes);
    let sk = semantic_cell_key(axes, players, target);
    let acc = RawCellAccumulator::new(rk.clone(), players, target);
    let eff = sym_games.max(ec_games);
    let mut row = build_rules_lab_row(
        13,
        &rk,
        &rk,
        axes,
        players,
        target,
        eff,
        acc.sym.finalize(),
        None,
        None,
        None,
    );
    let lift = ((pareto_mean - 60.0) / 80.0).clamp(0.15, 0.70);
    row.pareto_mean = pareto_mean;
    row.hard_gate_passed = true;
    row.exp_minus_clb_rank = lift;
    row.clb_minus_pol_rank = lift + 0.05;
    row.avg_kl_policy_prior = 0.25;
    row.avg_q_spread = 0.08;
    row.avg_turns = 40.0;
    row.p95_turns = 56.0;
    row.turns_cv = 0.20;
    row.avg_late_lead_changes = 2.6;
    row.second_half_close_tension = 0.55;
    row.midpoint_leader_conversion_lift = 1.6;
    row.avg_runner_up_margin = 0.14;
    row.unclamped_punished_turn_rate = 0.06;
    row.scoring_turn_rate = 0.48;
    row.max_seat_skew = 0.02;
    row.min_power_hand_play_ratio = 0.35;
    row.max_power_fizzle_rate = 0.03;
    row.power_bt_spread = 1.4;
    row.void_rate_when_goal_live = 0.5;
    row.dead_end_dodge_rate = 0.2;
    row.avg_dead_ends = 1.4;
    row.avg_voids = 1.8;
    CellOutput {
        cell_key: sk.clone(),
        row,
        uncertainty: CellUncertaintySummary {
            key: sk,
            players,
            target,
            games_per_match: eff,
            sym_games,
            ec_games,
            cp_games: ec_games,
            pol0_games: 0,
            ec_block_count: if ec_games > 0 { 3 } else { 0 },
            ec_gap_se: (ec_games > 0).then_some(0.05),
            cp_block_count: if ec_games > 0 { 3 } else { 0 },
            cp_gap_se: (ec_games > 0).then_some(0.05),
            ec_margin_mean: None,
            ec_margin_se: None,
            ec_gap_margin_corr: None,
            cp_margin_mean: None,
            cp_margin_se: None,
            cp_gap_margin_corr: None,
            pol0_means: None,
            sym_by_deal: Vec::new(),
            pol0_by_deal: Vec::new(),
            turns_se: Some(1.5),
            late_lc_se: None,
            close_2nd_se: None,
            ru_margin_se: None,
            kl_se: None,
            q_spread_se: None,
            dead_ends_se: None,
            voids_se: None,
            sd_count: 0,
            draw_count: 0,
            sd_or_draw_count: Some(0),
            vvl_tot: 0,
            ded_tot: 0,
            mv_tot: 100,
            unclamp_tot: 5,
            scoring_turn_tot: 60,
            pturn_tot: 100,
            max_fizzle_num: 0,
            max_fizzle_den: 0,
        },
    }
}

fn insert_ruleset_cells(
    measured: &mut BTreeMap<String, CellOutput>,
    axes: &RulesLabAxes,
    pareto_mean: f32,
) {
    for &p in &PRIMARY_PLAYERS {
        let t = match p {
            2 => 24,
            3 => 20,
            4 => 18,
            _ => 16,
        };
        let cell = mk_measured_cell(axes, p, t, 12, 12, pareto_mean);
        measured.insert(cell.cell_key.clone(), cell);
    }
}

struct PipelineRunOutput {
    pool_stage: super::snapshot_pool::ActivePoolStage,
    plan_stage: super::snapshot_plan::PlanStageOutput,
    rows_out: super::snapshot_rows::ConfigRowsOutput,
    curves: Vec<lablife_store::mp::SqliteTargetCurveRow>,
    carry_over: HashMap<BoardId, Vec<String>>,
    snapshot_plan: SnapshotPlan,
    space: CartesianSpace,
}

fn run_pipeline_stages(
    sweep_cfg: &SweepConfig,
    measured: &BTreeMap<String, CellOutput>,
) -> PipelineRunOutput {
    let space = CartesianSpace::from_sweep_config(sweep_cfg.clone()).expect("space");
    let board_weights = space.board_weights();
    let cfg = mk_cli_cfg();
    let deck = mk_empty_deck();
    let cohort_ids = vec!["test-euro".to_owned()];
    let bgg_grad_by_p: HashMap<usize, BggGradVec> = PLAYERS
        .into_iter()
        .map(|p| (p, BggGradVec::default()))
        .collect();
    let ctx = SnapshotCtx {
        status: "running",
        cfg: &cfg,
        sweep_cfg,
        space: &space,
        board_weights: &board_weights,
        measured,
        cohort_deck: &deck,
        cohort_ids: &cohort_ids,
        cqr_model: None,
        bgg_grad_by_p: &bgg_grad_by_p,
        raw_other_loops: &[],
        iteration: 1,
        total_games: 1000,
        total_leaves: 10_000,
        last_evals_per_sec: 1000.0,
        last_games_per_sec: 10.0,
        last_batch_summary: "test",
        last_config_warning: None,
        mechanic_totals: None,
    };

    let mut carry_over_by_board: HashMap<BoardId, Vec<String>> =
        BoardId::ALL.into_iter().map(|b| (b, Vec::new())).collect();
    let mut pool_stage = build_active_pool(&ctx, &carry_over_by_board);
    let surr = fit_surrogate_stage(ctx.measured, &pool_stage.fp_owned);
    let target_basis =
        TargetCurveBasis::new(&pool_stage.fp_owned, pool_stage.t_min, pool_stage.t_max);
    let n_t_global = target_basis.n_t;
    let s25_ctx = Stage25Context {
        fp: &pool_stage.fp_owned,
        hier_results: &surr.hier_results,
        crn_cv: &surr.crn_cv,
        ec_margin_aux: &surr.ec_margin_aux,
        ec_margin_rho: surr.ec_margin_rho,
        cp_margin_aux: &surr.cp_margin_aux,
        cp_margin_rho: surr.cp_margin_rho,
        target_basis: &target_basis,
        bgg_grad_by_p: ctx.bgg_grad_by_p,
        measured: ctx.measured,
        measured_targets_by_rule: &pool_stage.measured_targets_by_rule,
        t_min: pool_stage.t_min,
        t_max: pool_stage.t_max,
    };
    let mut sc = Stage25Scratch::new(n_t_global);
    let target_opts: Vec<RulesetTargetOpt> = pool_stage
        .pool
        .iter()
        .map(|c| evaluate_config_target_opt(&s25_ctx, &mut sc, c, false).0)
        .collect();
    for (c, opt) in pool_stage.pool.iter_mut().zip(target_opts.iter()) {
        c.targets_by_p = opt.optimal;
        c.label = format_decoupled_label(&c.axes, c.board, &c.targets_by_p);
        c.sparse = eval_feature_sparse_avg(&pool_stage.fp_owned, &c.axes, &c.targets_by_p);
    }

    let stage3 = run_stage3_mc(
        &ctx,
        &pool_stage.fp_owned,
        &pool_stage.pool,
        &surr.hier_results,
        &target_opts,
    );
    let stage45 = run_stage4_and_stage5(
        &ctx,
        &pool_stage.fp_owned,
        &pool_stage.pool,
        &pool_stage.in_active_sweep,
        &pool_stage.measured_targets_by_rule,
        &stage3,
    )
    .expect("stage45");
    let mut plan_stage = build_snapshot_plan(
        &ctx,
        &pool_stage,
        &s25_ctx,
        n_t_global,
        &target_opts,
        &stage3,
        &stage45,
        &mut carry_over_by_board,
    );
    let rows_out = build_config_rows(
        &ctx,
        &pool_stage,
        &target_opts,
        &stage3,
        &stage45,
        &plan_stage,
    )
    .expect("build_config_rows");
    let curves = build_target_curve_rows(
        &ctx,
        &pool_stage,
        &s25_ctx,
        n_t_global,
        &target_opts,
        &stage3,
        &stage45,
        &mut plan_stage,
    );
    let snapshot_plan = SnapshotPlan {
        is_lazy_mode: pool_stage.is_lazy_mode,
        feature_plan: pool_stage.fp_owned.clone(),
        frontier_by_board: plan_stage.frontier_by_board.clone(),
        measured_equal_by_board: plan_stage.measured_equal_by_board.clone(),
        all_exact_by_board: plan_stage.all_exact_by_board.clone(),
        unmeas_board_count: plan_stage.unmeas_board_count.clone(),
        u_eff_by_board: plan_stage.u_eff_by_board.clone(),
        avg_unmeas_equal_w: plan_stage.avg_unmeas_equal_w.clone(),
        measured_keys_by_board: pool_stage.measured_keys_by_board.clone(),
        d_opt_cov: stage3.d_opt_cov,
        d_opt_dim: stage3.d_opt_dim,
        turns_beta_by_p: std::array::from_fn(|_| Vec::new()),
        turns_n_obs: 0,
        has_any_eligible: plan_stage.has_any_eligible,
    };
    PipelineRunOutput {
        pool_stage,
        plan_stage,
        rows_out,
        curves,
        carry_over: carry_over_by_board,
        snapshot_plan,
        space,
    }
}

fn mk_sweep_cfg(axes: SweepAxesConfig, min: i16, max: i16, batch_games: usize) -> SweepConfig {
    SweepConfig {
        schema_version: 4,
        updated_at: "2027-01-02T00:00:00Z".to_owned(),
        updated_by: None,
        axes,
        target_range: TargetRangeConfig {
            min,
            max,
            coarse_step: 4,
        },
        constraints: SweepConstraints {
            require_coherent: true,
        },
        sampler: SweepSamplerConfig {
            max_cell_n: 60,
            frontier_alpha: 0.75,
            open_weight: 0.8,
            batch_games,
        },
    }
}

fn vec_s(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|s| (*s).to_owned()).collect()
}

fn mk_baseline_axes() -> RulesLabAxes {
    let mut ax = RulesLabAxes::canonical_baseline();
    ax.board = "open".to_owned();
    ax.hazard_move = "stop".to_owned();
    ax.fresh_hex = "off".to_owned();
    ax.goal_swap = "blind-top".to_owned();
    ax.sanctuary_slot = "none".to_owned();
    ax.sanctuary_mode = "none".to_owned();
    ax.luck = "draw3-keep3".to_owned();
    ax.philosophy_mode = "discard-blind-top".to_owned();
    ax.command = "canon5".to_owned();
    ax.stealth_mode = "white-only".to_owned();
    ax.charm_mode = "flip-only".to_owned();
    ax.chapters_mode = "off".to_owned();
    ax.side_hustle_mode = "off".to_owned();
    ax.greed_reinvention = "off".to_owned();
    ax
}

#[test]
fn make_historical_grid_config_matches_cartesian_space_exactly() {
    let sweep_cfg = mk_sweep_cfg(
        SweepAxesConfig {
            board: vec_s(&["open", "pm18"]),
            hazard_move: vec_s(&["stop", "ricochet"]),
            fresh_hex: vec_s(&["off", "once-per-turn"]),
            goal_swap: vec_s(&["blind-top", "draw2-pick1"]),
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
}

#[test]
fn narrowed_sweep_preserves_historical_measured_rows_with_zero_gpu_weight_exact_mode() {
    let active_meas = mk_baseline_axes();
    let mut hist_open_champ = active_meas.clone();
    hist_open_champ.hazard_move = "ricochet".to_owned();
    hist_open_champ.fresh_hex = "once-per-turn".to_owned();
    hist_open_champ.luck = "replace-hand".to_owned();
    hist_open_champ.philosophy_mode = "keep-goal-hand".to_owned();
    hist_open_champ.command = "hijack3".to_owned();

    let mut hist_pm18 = hist_open_champ.clone();
    hist_pm18.board = "pm18".to_owned();
    hist_pm18.sanctuary_slot = "know-how".to_owned();
    hist_pm18.sanctuary_mode = "self-and-perim".to_owned();

    let mut measured = BTreeMap::new();
    insert_ruleset_cells(&mut measured, &active_meas, 72.0);
    // Give unchecked historical rulesets dramatically higher scores to confirm they do NOT
    // leak into active Pareto flags, acquisition weights, or active-sweep progress counts!
    insert_ruleset_cells(&mut measured, &hist_open_champ, 95.0);
    insert_ruleset_cells(&mut measured, &hist_pm18, 96.0);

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
        curves,
        carry_over,
        snapshot_plan,
        space,
    } = run_pipeline_stages(&narrowed_cfg, &measured);

    assert!(!pool_stage.is_lazy_mode);
    assert_eq!(pool_stage.total_cartesian, 2);
    assert_eq!(pool_stage.pool.len(), 4);
    assert_eq!(rows_out.sqlite_config_rows.len(), 4);
    assert_eq!(rows_out.total_measured_configs, 1);
    assert_eq!(rows_out.historical_measured_configs, 3);
    assert_eq!(plan_stage.unmeas_board_count[&BoardId::Open], 1);

    let key_active = format!("{}|opt", rule_only_key(&active_meas));
    let key_hist_open = format!("{}|opt", rule_only_key(&hist_open_champ));
    let key_hist_pm18 = format!("{}|opt", rule_only_key(&hist_pm18));
    let inactive_keys: HashSet<&str> = [key_hist_open.as_str(), key_hist_pm18.as_str()].into();

    for c in &pool_stage.pool {
        if inactive_keys.contains(c.key.as_str()) {
            assert!(!pool_stage.in_active_sweep[c.idx]);
            assert_eq!(plan_stage.cfg_acq_score[c.idx], 0.0);
            assert_eq!(plan_stage.cfg_front_score[c.idx], 0.0);
            assert_eq!(plan_stage.cfg_equal_score[c.idx], 0.0);
            assert!(!plan_stage.pareto_set.contains(&c.idx));
        }
    }

    for row in &rows_out.sqlite_config_rows {
        let bayes: serde_json::Value = serde_json::from_str(&row.bayes_json).expect("bayes_json");
        if inactive_keys.contains(row.key.as_str()) {
            assert_eq!(row.source, "measured");
            assert_eq!(row.avg_n, 12, "historical row {} lost avg_n", row.key);
            assert!(row.joint_score_5p.is_finite());
            assert_eq!(row.acq_score, 0.0);
            assert_eq!(row.joint_pareto_std, 0);
            assert_eq!(bayes["inActiveSweep"], serde_json::json!(false));
            assert_eq!(bayes["acquisitionScore"], serde_json::json!(0.0));
            assert_eq!(bayes["acquisitionBucket"], serde_json::json!("settled"));
        } else {
            assert_eq!(bayes["inActiveSweep"], serde_json::json!(true));
        }
    }

    assert!(
        rows_out
            .sqlite_config_rows
            .iter()
            .any(|r| r.key == key_active && r.source == "measured" && r.avg_n == 12)
    );

    for bd in BoardId::ALL {
        for cand in plan_stage.frontier_by_board[&bd]
            .iter()
            .chain(&plan_stage.measured_equal_by_board[&bd])
            .chain(&plan_stage.all_exact_by_board[&bd])
        {
            assert!(!inactive_keys.contains(cand.cfg.key.as_str()));
        }
        if let Some(co) = carry_over.get(&bd) {
            for k in co {
                assert!(!inactive_keys.contains(k.as_str()));
            }
        }
    }

    // Target curves must stay materialized for unchecked historical measured configs too.
    assert!(curves.iter().any(|tc| tc.config_key == key_hist_open));
    assert!(curves.iter().any(|tc| tc.config_key == key_hist_pm18));

    let board_weights = space.board_weights();
    let batch = build_batch_from_plan(
        1,
        &snapshot_plan,
        &narrowed_cfg,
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
        let tk = format!("{}|opt", rule_only_key(&task.axes));
        assert!(
            !inactive_keys.contains(tk.as_str()),
            "batch_builder scheduled inactive historical config {tk}"
        );
    }
}

#[test]
fn narrowed_sweep_preserves_history_and_active_sym_scout_in_lazy_mode() {
    let mut active_scout = mk_baseline_axes();
    active_scout.sanctuary_slot = "know-how".to_owned();
    active_scout.sanctuary_mode = "self-or-perim".to_owned();

    let mut hist_pm18 = active_scout.clone();
    hist_pm18.board = "pm18".to_owned();
    hist_pm18.hazard_move = "ricochet".to_owned();

    let mut measured = BTreeMap::new();
    // Sym-only scout with games_per_match = 0, sym_games = 3 (missed by find_active_measured_configs).
    let mut sym_cell = mk_measured_cell(&active_scout, 4, 18, 3, 0, 75.0);
    sym_cell.row.games_per_match = 0;
    measured.insert(sym_cell.cell_key.clone(), sym_cell);
    insert_ruleset_cells(&mut measured, &hist_pm18, 92.0);

    // > 10,000 Cartesian configs forces LAZY mode while keeping `pm18` disabled!
    let lazy_cfg = mk_sweep_cfg(
        SweepAxesConfig {
            board: vec_s(&["open"]),
            hazard_move: vec_s(&["stop"]),
            fresh_hex: vec_s(&["off", "once-per-turn"]),
            goal_swap: vec_s(&["blind-top", "draw2-pick1", "draw1-pick-hand"]),
            sanctuary_slot: vec_s(&["know-how", "luck"]),
            sanctuary_mode: vec_s(&[
                "self-or-perim",
                "self-and-perim",
                "card-only",
                "self-or-card",
                "self-and-card",
            ]),
            luck: vec_s(&["draw3-keep3", "draw2-keep3"]),
            philosophy_mode: vec_s(&["discard-blind-top", "keep-goal-hand"]),
            command: vec_s(&["canon5", "hijack3"]),
            stealth_mode: vec_s(&["white-only", "white-or-same-card"]),
            charm_mode: vec_s(&["flip-only", "peek-and-swap"]),
            chapters_mode: vec_s(&["off", "midlife-50"]),
            side_hustle_mode: vec_s(&["off", "luck-only"]),
            greed_reinvention: vec_s(&["off", "on"]),
        },
        14,
        26,
        120,
    );

    let PipelineRunOutput {
        pool_stage,
        plan_stage,
        rows_out,
        carry_over,
        ..
    } = run_pipeline_stages(&lazy_cfg, &measured);

    assert!(pool_stage.is_lazy_mode);
    let key_scout = format!("{}|opt", rule_only_key(&active_scout));
    let key_hist_pm18 = format!("{}|opt", rule_only_key(&hist_pm18));

    assert!(pool_stage.measured_keys_by_board[&BoardId::Open].contains(&key_scout));
    assert!(!pool_stage.measured_keys_by_board[&BoardId::Pm18].contains(&key_hist_pm18));

    let scout_cfg = pool_stage
        .pool
        .iter()
        .find(|c| c.key == key_scout)
        .expect("active scout in pool");
    assert!(pool_stage.in_active_sweep[scout_cfg.idx]);

    let hist_cfg = pool_stage
        .pool
        .iter()
        .find(|c| c.key == key_hist_pm18)
        .expect("inactive pm18 retained in pool");
    assert!(!pool_stage.in_active_sweep[hist_cfg.idx]);
    assert_eq!(plan_stage.cfg_acq_score[hist_cfg.idx], 0.0);
    assert!(!plan_stage.pareto_set.contains(&hist_cfg.idx));

    let hist_row = rows_out
        .sqlite_config_rows
        .iter()
        .find(|r| r.key == key_hist_pm18)
        .expect("inactive pm18 row persisted");
    assert_eq!(hist_row.source, "measured");
    assert_eq!(hist_row.avg_n, 12);
    assert_eq!(hist_row.acq_score, 0.0);
    let bayes: serde_json::Value = serde_json::from_str(&hist_row.bayes_json).expect("bayes_json");
    assert_eq!(bayes["inActiveSweep"], serde_json::json!(false));

    for bd in BoardId::ALL {
        for cand in plan_stage.frontier_by_board[&bd]
            .iter()
            .chain(&plan_stage.measured_equal_by_board[&bd])
            .chain(&plan_stage.all_exact_by_board[&bd])
        {
            assert_ne!(cand.cfg.key, key_hist_pm18);
        }
        if let Some(co) = carry_over.get(&bd) {
            assert!(!co.contains(&key_hist_pm18));
        }
    }
}
