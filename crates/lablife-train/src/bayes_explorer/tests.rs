use super::batch_builder::build_batch_from_plan;
use super::surrogate_fit::{SurrogateStageOutput, fit_surrogate_stage};
use super::target_opt::{
    Stage25Context, Stage25Scratch, evaluate_config_target_opt, reconcile_target_curve_with_opt,
};
use super::types::{
    BggGradVec, PosteriorCell, SnapshotPlan, TargetCurvePoint, WeightedCellCandidate,
    adaptive_publish_cadence, format_loop5_model_name, is_pruned_scout_cell, is_pruned_scout_rule,
    stage3_mc_seed,
};
use crate::bayes_worker::{CellOutput, CellUncertaintySummary, block_size_for_players};
use crate::explorer_publish::PriorityRequest;
use crate::rules_lab::{RawCellAccumulator, build_rules_lab_row};
use lablife_lab::surrogate::{
    AiCellScore, BoardId, CartesianSpace, NUM_METRICS, PLAYERS, SweepAxesConfig, SweepConfig,
    SweepConstraints, SweepSamplerConfig, TargetCurveBasis, TargetRangeConfig, semantic_cell_key,
};
use lablife_store::io::spawn_shutdown_signal_listener;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[test]
fn reconcile_target_curve_propagates_cokriging_smoothly_without_crater_at_opt() {
    let mut curve: Vec<TargetCurvePoint> = (24i16..=34i16)
        .map(|t| {
            let d = f64::from(t - 29);
            let pm = 86.4 - 0.08 * d * d;
            let se = 2.5;
            let bgg_delta = -0.01 * d;
            let bgg_norm = ((7.65 + bgg_delta - 3.0) * 20.0).clamp(0.0, 100.0);
            TargetCurvePoint {
                target: t,
                n: if t == 29 { 12 } else { 0 },
                sym_n: if t == 29 { 12 } else { 0 },
                ec_n: 0,
                pm,
                se,
                ci90: [pm - 1.64 * se, pm + 1.64 * se],
                turns: 38.0 + 1.2 * d,
                p95: 55.0 + 1.4 * d,
                sd_pct: 1.0,
                skill: 85.0,
                pacing: 92.0,
                arc: 84.0,
                fairness: 83.0,
                loss_pct: 9.0,
                p_ok: 1.0,
                bgg_delta,
                joint_p: 0.55 * pm + 0.45 * bgg_norm,
            }
        })
        .collect();

    let mut post_mean = [0.0f64; NUM_METRICS];
    post_mean[4] = 39.5;
    post_mean[5] = 56.5;
    post_mean[7] = 0.012;
    post_mean[12] = 0.095;
    let pc = PosteriorCell {
        n: 12,
        ec_n: 0,
        curve_sym_n: 12,
        curve_ec_n: 0,
        curve_max_p_ok: 1.0,
        post_mean,
        prior_pm: 86.4,
        point_ai: AiCellScore {
            pm: 82.66,
            sk: 81.0,
            pc: 91.0,
            ar: 81.5,
            fr: 80.5,
            ok: true,
        },
        pm_draws: Vec::new(),
        bgg_delta_draws: Vec::new(),
        ok_draws: Vec::new(),
        pm_mean: 82.66,
        se_pm: 3.1,
        ci90_pm: [77.5, 87.8],
        p_ok: 1.0,
    };

    reconcile_target_curve_with_opt(&mut curve, 29, &pc, 7.60);

    let pt28 = &curve[4];
    let pt29 = &curve[5];
    let pt30 = &curve[6];
    assert!((pt29.pm - 82.66).abs() < 1e-9);
    assert!((pt29.joint_p - (0.55 * 82.66 + 0.45 * 92.0)).abs() < 1e-9);
    // Must remain smooth at opt_t (no 1-point crater relative to immediate neighbors!)
    let mid_pm = f64::midpoint(pt28.pm, pt30.pm);
    let mid_j = f64::midpoint(pt28.joint_p, pt30.joint_p);
    assert!(
        (pt29.pm - mid_pm).abs() < 0.15,
        "unexpected discontinuity in pm at opt_t: {} vs neighbors {} / {}",
        pt29.pm,
        pt28.pm,
        pt30.pm
    );
    assert!(
        (pt29.joint_p - mid_j).abs() < 0.15,
        "unexpected discontinuity in joint_p at opt_t: {} vs neighbors {} / {}",
        pt29.joint_p,
        pt28.joint_p,
        pt30.joint_p
    );
}

#[test]
fn build_batch_from_plan_respects_block_alignment_non_overlap_and_scout_gate() {
    let sweep_cfg = SweepConfig {
        schema_version: 4,
        updated_at: "2026-12-31T00:00:00Z".to_owned(),
        updated_by: None,
        axes: SweepAxesConfig {
            board: vec!["open".to_owned()],
            hazard_move: vec!["ricochet".to_owned(), "stop".to_owned()],
            fresh_hex: vec!["off".to_owned()],
            goal_swap: vec!["blind-top".to_owned()],
            sanctuary_slot: vec!["none".to_owned()],
            sanctuary_mode: Vec::new(),
            luck: vec!["draw2-keep3".to_owned()],
            philosophy_mode: vec!["discard-blind-top".to_owned()],
            command: vec!["canon5".to_owned()],
            stealth_mode: vec!["white-only".to_owned()],
            charm_mode: vec!["flip-only".to_owned()],
            chapters_mode: vec!["off".to_owned()],
            side_hustle_mode: vec!["off".to_owned()],
            greed_reinvention: vec!["off".to_owned()],
        },
        target_range: TargetRangeConfig {
            min: 12,
            max: 28,
            coarse_step: 4,
        },
        constraints: SweepConstraints {
            require_coherent: true,
        },
        sampler: SweepSamplerConfig {
            max_cell_n: 60,
            frontier_alpha: 0.5,
            open_weight: 0.5,
            batch_games: 60,
        },
    };
    let space = CartesianSpace::from_sweep_config(sweep_cfg.clone()).expect("space");
    let fp = space.feature_plan.clone();
    let dim = fp.dim;
    let mut d_opt_cov = vec![0.0f64; dim * dim];
    for i in 0..dim {
        d_opt_cov[i * dim + i] = 0.25;
    }

    let cfgs = space.enumerate_all();
    assert_eq!(cfgs.len(), 2);
    let cfg0 = Arc::new(cfgs[0].clone());
    let cfg1 = Arc::new(cfgs[1].clone());
    let ax0 = cfg0.axes.clone();
    let ax1 = cfg1.axes.clone();

    let sk_scouted = semantic_cell_key(&ax0, 4, 18);
    let sk_inflight = semantic_cell_key(&ax1, 4, 18);

    let dummy_acc = RawCellAccumulator::new("cfg0".to_owned(), 4, 18);
    let dummy_row = build_rules_lab_row(
        10,
        "cfg0",
        "cfg0",
        &ax0,
        4,
        18,
        0,
        dummy_acc.sym.finalize(),
        None,
        None,
        None,
    );
    let dummy_unc = CellUncertaintySummary {
        key: sk_scouted.clone(),
        players: 4,
        target: 18,
        games_per_match: 0,
        sym_games: 3,
        ec_games: 0,
        cp_games: 0,
        pol0_games: 0,
        ec_block_count: 0,
        ec_gap_se: None,
        cp_block_count: 0,
        cp_gap_se: None,
        ec_margin_mean: None,
        ec_margin_se: None,
        ec_gap_margin_corr: None,
        cp_margin_mean: None,
        cp_margin_se: None,
        cp_gap_margin_corr: None,
        pol0_means: None,
        sym_by_deal: Vec::new(),
        pol0_by_deal: Vec::new(),
        turns_se: Some(2.0),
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
        unclamp_tot: 10,
        scoring_turn_tot: 50,
        pturn_tot: 100,
        max_fizzle_num: 0,
        max_fizzle_den: 0,
    };
    let mut measured = BTreeMap::new();
    measured.insert(
        sk_scouted.clone(),
        CellOutput {
            cell_key: sk_scouted.clone(),
            row: dummy_row,
            uncertainty: dummy_unc,
        },
    );

    let c0 = WeightedCellCandidate {
        cfg: Arc::clone(&cfg0),
        p: 4,
        target: 18,
        p_ok: 0.9,
        w_front: 10.0,
        w_equal: 5.0,
    };
    let c1 = WeightedCellCandidate {
        cfg: Arc::clone(&cfg1),
        p: 4,
        target: 18,
        p_ok: 0.9,
        w_front: 10.0,
        w_equal: 5.0,
    };
    let mut frontier_by_board = HashMap::new();
    frontier_by_board.insert(BoardId::Open, vec![c0.clone(), c1.clone()]);
    let mut measured_equal_by_board = HashMap::new();
    measured_equal_by_board.insert(BoardId::Open, vec![c0.clone()]);
    let mut all_exact_by_board = HashMap::new();
    all_exact_by_board.insert(BoardId::Open, vec![c0, c1]);

    let plan = SnapshotPlan {
        is_lazy_mode: false,
        feature_plan: fp,
        frontier_by_board,
        measured_equal_by_board,
        all_exact_by_board,
        unmeas_board_count: HashMap::from([(BoardId::Open, 1)]),
        u_eff_by_board: HashMap::from([(BoardId::Open, 1)]),
        avg_unmeas_equal_w: HashMap::from([(BoardId::Open, 1.0)]),
        measured_keys_by_board: HashMap::from([(BoardId::Open, HashSet::new())]),
        d_opt_cov,
        d_opt_dim: dim,
        turns_beta_by_p: std::array::from_fn(|_| Vec::new()),
        turns_n_obs: 0,
        has_any_eligible: true,
    };

    let board_weights = HashMap::from([(BoardId::Open, 1.0)]);
    let in_flight = HashSet::from([sk_inflight.clone()]);
    let pending_scout_refresh = HashSet::from([sk_scouted.clone()]);
    let newly_measured_rule_keys = HashSet::new();

    let batch = build_batch_from_plan(
        1,
        &plan,
        &sweep_cfg,
        &space,
        &board_weights,
        &measured,
        &in_flight,
        &pending_scout_refresh,
        &newly_measured_rule_keys,
        &[],
    );

    let mut seen = HashSet::new();
    for t in &batch.tasks {
        let sk = semantic_cell_key(&t.axes, t.players, t.target);
        assert!(seen.insert(sk.clone()), "duplicate cell_key in batch: {sk}");
        assert!(
            !in_flight.contains(&sk),
            "batch overlapped in_flight cell {sk}"
        );
        assert_ne!(
            sk, sk_scouted,
            "pending_scout_refresh cell must NOT be promoted to Ec/Cp before surrogate scoring"
        );
        let bsz = block_size_for_players(t.players);
        if let Some(ec) = t.target_n_ec
            && ec > 0
        {
            assert_eq!(
                ec % bsz,
                0,
                "target_n_ec={ec} not aligned to block_size={bsz}"
            );
        }
        if let Some(cp) = t.target_n_cp
            && cp > 0
        {
            assert_eq!(
                cp % bsz,
                0,
                "target_n_cp={cp} not aligned to block_size={bsz}"
            );
        }
    }

    // Verify 2P priority request with sym=16, ec=16, cp=0 shortfall is NOT skipped!
    let sk_2p = semantic_cell_key(&ax0, 2, 20);
    let mut unc_2p = measured[&sk_scouted].uncertainty.clone();
    unc_2p.key = sk_2p.clone();
    unc_2p.players = 2;
    unc_2p.target = 20;
    unc_2p.sym_games = 16;
    unc_2p.ec_games = 16;
    unc_2p.cp_games = 0;
    let mut row_2p = measured[&sk_scouted].row.clone();
    row_2p.players = 2;
    row_2p.target = 20;
    row_2p.games_per_match = 16;
    let mut measured_2p = measured.clone();
    measured_2p.insert(
        sk_2p.clone(),
        CellOutput {
            cell_key: sk_2p,
            row: row_2p,
            uncertainty: unc_2p,
        },
    );
    let prio_2p = PriorityRequest {
        id: "req-2p-cp-short".to_owned(),
        axes: ax0,
        players: 2,
        target: 20,
        min_games: 16,
        requested_at: "2026-12-28T00:00:00Z".to_owned(),
    };
    let prio_batch = build_batch_from_plan(
        2,
        &plan,
        &sweep_cfg,
        &space,
        &board_weights,
        &measured_2p,
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &[prio_2p],
    );
    let scheduled_2p = prio_batch
        .tasks
        .iter()
        .find(|t| t.players == 2 && t.target == 20)
        .expect("2P priority request with cp=0 shortfall must be scheduled");
    assert_eq!(scheduled_2p.target_n_cp, Some(16));
}

#[test]
fn stage3_mc_seed_is_deterministic_by_config_key() {
    let k1 = "open|ricochet|off|blind-top|none|none|draw3-keep3|discard-blind-top|canon5|white-only|flip-only|off|off|off";
    let k2 = "pm18|ricochet|off|blind-top|none|none|draw3-keep3|discard-blind-top|canon5|white-only|flip-only|off|off|off";
    assert_eq!(stage3_mc_seed(k1), stage3_mc_seed(k1));
    assert_ne!(stage3_mc_seed(k1), stage3_mc_seed(k2));
}

#[test]
fn loop5_model_name_and_adaptive_cadence_behave_as_expected() {
    assert_eq!(
        format_loop5_model_name("alphazero-generalist-v11.laz"),
        "v11 AlphaZero"
    );
    assert_eq!(
        format_loop5_model_name("alphazero-generalist-v12.laz"),
        "v12 AlphaZero"
    );
    assert_eq!(
        format_loop5_model_name("custom-net.laz"),
        "custom-net AlphaZero"
    );
    assert_eq!(adaptive_publish_cadence(500), 1);
    assert_eq!(adaptive_publish_cadence(5_000), 3);
    assert_eq!(adaptive_publish_cadence(20_000), 6);
    assert_eq!(adaptive_publish_cadence(50_000), 8);
    assert_eq!(adaptive_publish_cadence(85_000), 10);
    assert_eq!(adaptive_publish_cadence(180_000), 12);
}

#[test]
fn host_aware_workers_and_prep_threads_preserve_headroom() {
    assert_eq!(super::default_bayes_workers(4), 8);
    assert_eq!(super::default_bayes_workers(8), 8);
    assert_eq!(super::default_bayes_workers(12), 10);
    assert_eq!(super::default_bayes_workers(14), 12);
    assert_eq!(super::default_bayes_workers(32), 12);

    assert_eq!(super::recommended_prep_threads(12, 10), 2);
    assert_eq!(super::recommended_prep_threads(12, 8), 4);
    assert_eq!(super::recommended_prep_threads(8, 8), 2);
    assert_eq!(super::recommended_prep_threads(16, 8), 4);
}

#[test]
fn pruned_scout_detects_off_peak_sym_scouts_without_false_positives() {
    let mk_cell = |ec_n, curve_sym_n, curve_ec_n, p_ok, curve_max_p_ok| PosteriorCell {
        n: ec_n,
        ec_n,
        curve_sym_n,
        curve_ec_n,
        curve_max_p_ok,
        post_mean: [0.0; NUM_METRICS],
        prior_pm: 70.0,
        point_ai: AiCellScore {
            pm: 70.0,
            sk: 70.0,
            pc: 70.0,
            ar: 70.0,
            fr: 70.0,
            ok: p_ok >= 0.5,
        },
        pm_draws: Vec::new(),
        bgg_delta_draws: Vec::new(),
        ok_draws: Vec::new(),
        pm_mean: 70.0,
        se_pm: 2.0,
        ci90_pm: [66.0, 74.0],
        p_ok,
    };

    // Case 1: Phase-1 Sym scout ran at cand_t != opt_t (`curve_sym_n == 3`),
    // zero full-skill games, and every target fails the 0.10 gate -> MUST prune cell & rule!
    let off_peak_dead = mk_cell(0, 3, 0, 0.02, 0.04);
    assert!(is_pruned_scout_cell(&off_peak_dead));
    let unmeas = mk_cell(0, 0, 0, 0.50, 0.50);
    let dead_rule = [
        unmeas.clone(),
        unmeas.clone(),
        off_peak_dead.clone(),
        unmeas.clone(),
        unmeas.clone(),
    ];
    assert!(is_pruned_scout_rule(&dead_rule, 0.02));
    // If joint p_gate_pass >= 0.10, rule is NOT pruned even if one cell failed.
    assert!(!is_pruned_scout_rule(&dead_rule, 0.25));

    // Case 2: Off-peak full-skill games (`curve_ec_n > 0`) must NEVER be treated as a pruned scout.
    let off_peak_skill = mk_cell(0, 12, 12, 0.02, 0.04);
    assert!(!is_pruned_scout_cell(&off_peak_skill));

    // Case 3: Another target on the curve passes >= 0.10 (`curve_max_p_ok >= 0.10`) -> NOT pruned!
    let salvageable = mk_cell(0, 3, 0, 0.05, 0.25);
    assert!(!is_pruned_scout_cell(&salvageable));
}

#[test]
fn lazy_target_opt_matches_materialized_curves_bit_for_bit() {
    let sweep_cfg = SweepConfig {
        schema_version: 4,
        updated_at: "2026-12-31T00:00:00Z".to_owned(),
        updated_by: None,
        axes: SweepAxesConfig {
            board: vec!["open".to_owned()],
            hazard_move: vec!["ricochet".to_owned()],
            fresh_hex: vec!["off".to_owned()],
            goal_swap: vec!["blind-top".to_owned()],
            sanctuary_slot: vec!["none".to_owned()],
            sanctuary_mode: Vec::new(),
            luck: vec!["draw2-keep3".to_owned()],
            philosophy_mode: vec!["discard-blind-top".to_owned()],
            command: vec!["canon5".to_owned()],
            stealth_mode: vec!["white-only".to_owned()],
            charm_mode: vec!["flip-only".to_owned()],
            chapters_mode: vec!["off".to_owned()],
            side_hustle_mode: vec!["off".to_owned()],
            greed_reinvention: vec!["off".to_owned()],
        },
        target_range: TargetRangeConfig {
            min: 10,
            max: 34,
            coarse_step: 1,
        },
        constraints: SweepConstraints {
            require_coherent: true,
        },
        sampler: SweepSamplerConfig {
            max_cell_n: 180,
            frontier_alpha: 0.75,
            open_weight: 0.8,
            batch_games: 1000,
        },
    };

    let space = CartesianSpace::from_sweep_config(sweep_cfg).expect("space");
    let cfg = space.enumerate_all().into_iter().next().expect("cfg");
    let fp = &space.feature_plan;
    let measured: BTreeMap<String, CellOutput> = BTreeMap::new();
    let SurrogateStageOutput {
        crn_cv,
        hier_results,
        ec_margin_aux,
        ec_margin_rho,
        cp_margin_aux,
        cp_margin_rho,
    } = fit_surrogate_stage(&measured, fp);
    let t_min = space.target_range.min;
    let t_max = space.target_range.max;
    let target_basis = TargetCurveBasis::new(fp, t_min, t_max);
    let bgg_grad_by_p: HashMap<usize, BggGradVec> = PLAYERS
        .into_iter()
        .map(|p| (p, BggGradVec::default()))
        .collect();
    let measured_targets_by_rule: HashMap<String, Vec<(usize, i16)>> = HashMap::new();
    let ctx = Stage25Context {
        fp,
        hier_results: &hier_results,
        crn_cv: &crn_cv,
        ec_margin_aux: &ec_margin_aux,
        ec_margin_rho,
        cp_margin_aux: &cp_margin_aux,
        cp_margin_rho,
        target_basis: &target_basis,
        bgg_grad_by_p: &bgg_grad_by_p,
        measured: &measured,
        measured_targets_by_rule: &measured_targets_by_rule,
        t_min,
        t_max,
    };

    let mut sc_lazy = Stage25Scratch::new(target_basis.n_t);
    let mut sc_full = Stage25Scratch::new(target_basis.n_t);
    let (opt_lazy, curves_lazy) = evaluate_config_target_opt(&ctx, &mut sc_lazy, &cfg, false);
    let (opt_full, curves_full) = evaluate_config_target_opt(&ctx, &mut sc_full, &cfg, true);

    assert!(curves_lazy.is_none());
    let curves = curves_full.expect("full curves");
    assert_eq!(curves[0].len(), target_basis.n_t);
    assert_eq!(opt_lazy.optimal, opt_full.optimal);
    assert_eq!(opt_lazy.monotonic, opt_full.monotonic);
    assert_eq!(opt_lazy.at_bounds, opt_full.at_bounds);
    assert_eq!(opt_lazy.curve_sym_n, opt_full.curve_sym_n);
    assert_eq!(opt_lazy.curve_ec_n, opt_full.curve_ec_n);
    assert_eq!(opt_lazy.curve_max_p_ok, opt_full.curve_max_p_ok);
    assert_eq!(opt_lazy.gp_pseudo_obs, opt_full.gp_pseudo_obs);
}

#[test]
fn shutdown_signal_listener_registers_synchronously_off_tokio_thread() {
    let stop_flag = Arc::new(AtomicBool::new(false));
    spawn_shutdown_signal_listener(Arc::clone(&stop_flag))
        .expect("signal listener thread registers handlers immediately");
    assert!(!stop_flag.load(Ordering::SeqCst));
}
