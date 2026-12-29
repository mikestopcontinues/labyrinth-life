#![allow(clippy::expect_used, clippy::panic)]

use lablife_audience::{RulesetAxes, count_rules_weight, load_cqr_model_v3};
use lablife_lab::surrogate::{
    CartesianSpace, METRIC_BOUNDS, METRIC_DEFAULTS, METRIC_NAMES, NUM_METRICS, PLAYERS, RidgeFit,
    SweepAxesConfig, SweepConfig, SweepConstraints, SweepSamplerConfig, TargetRangeConfig,
    eval_feature_sparse_for_cell, pack_beta_f32, pack_cov_upper_f32, predict_ridge_sparse,
    score_cell_ai, unpack_beta_f32, unpack_cov_upper_f32,
};
use lablife_lab::{LoadedSurrogateModel, OnDemandSurrogateEngine};
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf()
}

#[test]
fn pure_on_demand_surrogate_and_cqr_v3_contract_parity() {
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

    let space = CartesianSpace::from_sweep_config(sweep_cfg).expect("space");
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
    let targets = [0i16, 0, 24, 20, 18, 16, 15];

    let mut cov = vec![0.0f64; dim * dim];
    for i in 0..dim {
        cov[i * dim + i] = 1e-6;
    }
    let cov_blob = pack_cov_upper_f32(&cov, dim);
    let cov_unpacked = unpack_cov_upper_f32(&cov_blob, dim).expect("unpack cov");

    let mut models = Vec::new();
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
            let beta_unpacked = unpack_beta_f32(&pack_beta_f32(&beta), dim).expect("unpack beta");
            let fit = RidgeFit {
                beta: beta_unpacked,
                cov_beta: cov_unpacked.clone(),
                dim,
                n_obs: 64,
                tau2: 1e-6,
            };
            models.push(LoadedSurrogateModel {
                players: p as i32,
                metric: METRIC_NAMES[mi].to_owned(),
                fit: fit.clone(),
                grand_mean: beta[0],
            });
            p_fits.push(fit);
        }
        fits.push(p_fits);
    }
    let mut aud_beta = vec![0.0f64; dim];
    aud_beta[0] = 7.6;
    models.push(LoadedSurrogateModel {
        players: 0,
        metric: "aud:coalition".to_owned(),
        grand_mean: 7.6,
        fit: RidgeFit {
            beta: aud_beta,
            cov_beta: vec![0.0; dim * dim],
            dim,
            n_obs: 64,
            tau2: 1e-6,
        },
    });

    let engine = OnDemandSurrogateEngine::try_from_parts(fp.clone(), models).expect("engine");
    assert!(engine.has_audience_model("aud:coalition"));
    let cqr_model =
        load_cqr_model_v3(&repo_root().join("data/audience/bgg-cqr-runtime-model.json"))
            .expect("load CQR v3");
    let eval = engine
        .evaluate(&ax, [24, 20, 18, 16, 15], Some(&cqr_model))
        .expect("evaluate on-demand");
    assert_eq!(eval.cells.len(), 4);
    assert!((eval.loss_aversion - 0.12).abs() < 1e-9);
    assert!(eval.cqr_bgg.is_some_and(|v| v > 5.0 && v < 9.0));
    assert!(eval.joint_score_5p.is_some());

    for (pi, cell) in eval.cells.iter().enumerate() {
        let p = PLAYERS[pi];
        let t = targets[p];
        let sp = eval_feature_sparse_for_cell(&fp, &ax, p, t);
        let mut m = [0.0f64; NUM_METRICS];
        for mi in 0..NUM_METRICS {
            let (mean, _) = predict_ridge_sparse(&fits[pi][mi], &sp);
            let (lo, hi) = METRIC_BOUNDS[mi];
            m[mi] = mean.clamp(lo, hi);
        }
        let (exp_turns, _) = predict_ridge_sparse(&fits[pi][4], &sp);
        let exp_ai = score_cell_ai(&m, p);
        assert!((cell.ai.pm - exp_ai.pm).abs() < 1e-4);
        assert!((cell.metrics[4] - exp_turns).abs() < 1e-4);
        assert!(cell.pm_se.is_finite() && cell.pm_se >= 0.0);
        assert!(cell.pm_ci90[0] <= cell.ai.pm + 1e-9 && cell.pm_ci90[1] >= cell.ai.pm - 1e-9);
    }

    // Verify loaded `aud:lossAversion` overrides fallback 0.12 and larger variance widens `pm_se`
    let mut high_loss_beta = vec![0.0f64; dim];
    high_loss_beta[0] = 0.65;
    let mut high_var_models = Vec::new();
    for &p in &PLAYERS {
        for mi in 0..NUM_METRICS {
            let mut beta = vec![0.0f64; dim];
            beta[0] = METRIC_DEFAULTS[mi];
            let mut big_cov = vec![0.0f64; dim * dim];
            big_cov[0] = 0.04;
            high_var_models.push(LoadedSurrogateModel {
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
    high_var_models.push(LoadedSurrogateModel {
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
    assert!(eval_hv.cells[0].pm_se > eval.cells[0].pm_se + 0.25);

    // Fail-loud check on invalid axes with CQR model
    let mut bad_ax = ax.clone();
    bad_ax.board = "bogus-board".to_owned();
    assert!(
        engine
            .evaluate(&bad_ax, [24, 20, 18, 16, 15], Some(&cqr_model))
            .is_err()
    );

    // Target-curve exact factorization matches evaluate_cell across all targets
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

    // Invalid blob unpacking returns typed LabError
    assert!(unpack_beta_f32(&[0u8; 3], 1).is_err());
    assert!(unpack_cov_upper_f32(&[0u8; 4], 3).is_err());
}
