use super::*;
use crate::surrogate::{
    EvalFidelity, FactorAxisSpec, ModeSliceSpec, MultiModeBatchConfig, MultiModeObservation,
    MultiModeSpaceSpec, MultiModeSurrogateConfig, SoloFactorSpaceSpec, fit_multi_mode_surrogate,
    quad_form_sparse, select_multi_mode_batch_masked, select_multi_mode_batch_masked_with_kb,
};
use std::collections::HashSet;

fn build_small_space() -> MultiModeFactorSpace {
    let spec = MultiModeSpaceSpec {
        modes: vec![
            ModeSliceSpec {
                mode_id: "m0".to_owned(),
                space: SoloFactorSpaceSpec {
                    axes: vec![
                        FactorAxisSpec::new("a", ["0", "1", "2"]),
                        FactorAxisSpec::new("b", ["x", "y"]),
                    ],
                    forbidden_pairs: Vec::new(),
                    interactions: Vec::new(),
                },
            },
            ModeSliceSpec {
                mode_id: "m1".to_owned(),
                space: SoloFactorSpaceSpec {
                    axes: vec![
                        FactorAxisSpec::new("a", ["0", "1", "2"]),
                        FactorAxisSpec::new("b", ["x", "y"]),
                    ],
                    forbidden_pairs: Vec::new(),
                    interactions: Vec::new(),
                },
            },
        ],
        shared_axes: vec!["a".to_owned()],
    };
    MultiModeFactorSpace::try_new(&spec).unwrap_or_else(|e| unreachable!("{e}"))
}

#[test]
fn stage_b_gaussian_draws_match_predict_cell_moments_and_joint_delta_kb() {
    let space = build_small_space();
    let mut obs = Vec::new();
    for cell in space.enumerate_coherent_cells() {
        let s = 72.0 + 3.0 * (cell.local_cell_idx as f64) + 2.0 * (cell.mode_idx as f64);
        let a = 7.1 + 0.04 * (cell.local_cell_idx as f64);
        obs.push(MultiModeObservation {
            cell,
            fidelity: EvalFidelity::Screen,
            score: s,
            score_se: 2.0,
            appeal: a,
            appeal_se: 0.08,
        });
        if cell.local_cell_idx < 2 {
            let delta_s = if cell.mode_idx == 0 { 4.5 } else { -3.5 };
            obs.push(MultiModeObservation {
                cell,
                fidelity: EvalFidelity::High,
                score: s + delta_s,
                score_se: 1.5,
                appeal: a + 0.05,
                appeal_se: 0.06,
            });
        }
    }
    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .unwrap_or_else(|e| unreachable!("{e}"));
    let test_cells: Vec<MultiModeCellId> = space
        .enumerate_coherent_cells()
        .into_iter()
        .filter(|c| c.local_cell_idx >= 2)
        .collect();
    let mut diag = AcqDiagnostics::default();
    let mut adapter = SoloStageBAdapter::try_new(&space, &surr, &test_cells, true, &mut diag)
        .unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(diag.cholesky_fallbacks, 0);

    let mut rng = StreamRng::from_seed_tag(12345, 7);
    let n_draws = 12_000usize;
    let mut buf = vec![JointActionDraw::default(); test_cells.len()];
    let mut sum_s = vec![0.0; test_cells.len()];
    let mut sq_s = vec![0.0; test_cells.len()];
    for _ in 0..n_draws {
        adapter.draw_joint_landscape(1.0, &mut rng, &mut diag, &mut buf);
        for (i, d) in buf.iter().enumerate() {
            sum_s[i] += d.obj0;
            sq_s[i] += d.obj0 * d.obj0;
        }
    }
    for (i, &cell) in test_cells.iter().enumerate() {
        let post = surr
            .predict_cell(&space, cell)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let emp_mean = sum_s[i] / (n_draws as f64);
        let emp_var = sq_s[i] / (n_draws as f64) - emp_mean * emp_mean;
        let expected_var =
            post.base_score_sd * post.base_score_sd + post.score_delta_sd * post.score_delta_sd;
        assert!(
            (emp_mean - post.score_mean).abs() < 0.35,
            "Stage B MC mean mismatch cell {i}: emp={emp_mean:.3}, exact={:.3}",
            post.score_mean
        );
        let rel_err = ((emp_var - expected_var) / expected_var.max(1e-6)).abs();
        assert!(
            rel_err < 0.08,
            "Stage B MC epistemic variance mismatch cell {i}: emp={emp_var:.3}, expected={expected_var:.3} (rel={rel_err:.3})"
        );
    }

    // M4 exact covariance parity: fantasy-updating cell 0 must match refitting with a real High
    // observation at cell 0 (identical fixed hyperparameters & Screen SE = 2.0, High SE = 1.5).
    adapter.apply_fantasy_update(0, &mut diag);
    let kb_var = quad_form_sparse(
        &adapter.score_delta_cov,
        &SparseRow {
            idx: vec![0, (1 + test_cells[0].mode_idx) as u16],
            val: vec![1.0, 1.0],
        },
        adapter.delta_dim,
    );
    let mut obs_refit = obs;
    obs_refit.push(MultiModeObservation {
        cell: test_cells[0],
        fidelity: EvalFidelity::High,
        score: 80.0,
        score_se: 1.5,
        appeal: 7.2,
        appeal_se: 0.06,
    });
    let surr_refit =
        fit_multi_mode_surrogate(&space, &obs_refit, &MultiModeSurrogateConfig::default())
            .unwrap_or_else(|e| unreachable!("{e}"));
    let (_, refit_cov, _) = surr_refit.delta_joint_posterior(false, space.mode_count());
    let refit_var = quad_form_sparse(
        &refit_cov,
        &SparseRow {
            idx: vec![0, (1 + test_cells[0].mode_idx) as u16],
            val: vec![1.0, 1.0],
        },
        adapter.delta_dim,
    );
    assert!(
        (kb_var - refit_var).abs() < 1e-6,
        "Stage B KB delta variance must match exact refit (kb={kb_var:.8}, refit={refit_var:.8})"
    );
}

#[test]
fn controlled_kb_off_matches_existing_solo_selector_bit_for_bit() {
    let space = build_small_space();
    let all = space.enumerate_coherent_cells();
    let mut obs = Vec::new();
    for (idx, &cell) in all.iter().enumerate() {
        if idx % 3 == 0 {
            let s = 70.0 + 2.5 * (cell.local_cell_idx as f64) + 3.0 * (cell.mode_idx as f64);
            let a = 7.15 + 0.03 * (cell.local_cell_idx as f64);
            obs.push(MultiModeObservation {
                cell,
                fidelity: EvalFidelity::Screen,
                score: s,
                score_se: 2.5,
                appeal: a,
                appeal_se: 0.09,
            });
            if idx == 0 {
                obs.push(MultiModeObservation {
                    cell,
                    fidelity: EvalFidelity::High,
                    score: s + 2.0,
                    score_se: 1.5,
                    appeal: a + 0.04,
                    appeal_se: 0.06,
                });
            }
        }
    }
    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .unwrap_or_else(|e| unreachable!("{e}"));
    for seed in [1u64, 42, 999] {
        let bcfg = MultiModeBatchConfig {
            screen_budget: 4,
            promote_budget: 2,
            min_per_mode_screen: 1,
            min_pairs_per_mode: 2,
            frontier_alpha: 0.65,
            ucb_beta: 1.0,
            seed,
        };
        let baseline = select_multi_mode_batch_masked(&space, &surr, &bcfg, None)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let kb_off = select_multi_mode_batch_masked_with_kb(&space, &surr, &bcfg, None, false)
            .unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(
            kb_off, baseline,
            "enable_kb=false must match select_multi_mode_batch_masked bit-for-bit (seed={seed})"
        );
        // KB-on must produce valid distinct picks respecting exact budgets & floors.
        let kb_on = select_multi_mode_batch_masked_with_kb(&space, &surr, &bcfg, None, true)
            .unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(kb_on.screen_cells.len(), baseline.screen_cells.len());
        assert_eq!(kb_on.promote_cells.len(), baseline.promote_cells.len());
        assert_eq!(kb_on.screen_cells[0], baseline.screen_cells[0]);
        let uniq_s: HashSet<MultiModeCellId> = kb_on.screen_cells.iter().copied().collect();
        assert_eq!(uniq_s.len(), kb_on.screen_cells.len());
    }
    // Typical SE extraction must reflect observed Screen/High SEs (2.5/0.09 and 1.5/0.06).
    assert!((surr.typical_screen_se().0 - 2.5).abs() < 1e-9);
    assert!((surr.typical_high_se().0 - 1.5).abs() < 1e-9);
}

#[test]
fn adapters_reject_mismatched_space_dimensions_and_active_mask_matches_subset() {
    let space = build_small_space();
    let other_spec = MultiModeSpaceSpec {
        modes: vec![ModeSliceSpec {
            mode_id: "only".to_owned(),
            space: SoloFactorSpaceSpec {
                axes: vec![FactorAxisSpec::new("k", ["1", "2"])],
                forbidden_pairs: Vec::new(),
                interactions: Vec::new(),
            },
        }],
        shared_axes: Vec::new(),
    };
    let other_space =
        MultiModeFactorSpace::try_new(&other_spec).unwrap_or_else(|e| unreachable!("{e}"));
    let all = space.enumerate_coherent_cells();
    let obs = vec![MultiModeObservation {
        cell: all[0],
        fidelity: EvalFidelity::Screen,
        score: 75.0,
        score_se: 2.0,
        appeal: 7.2,
        appeal_se: 0.08,
    }];
    let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
        .unwrap_or_else(|e| unreachable!("{e}"));
    let mut diag = AcqDiagnostics::default();
    assert!(SoloStageAAdapter::try_new(&other_space, &surr, &[], &mut diag).is_err());
    assert!(SoloStageBAdapter::try_new(&other_space, &surr, &[], false, &mut diag).is_err());

    let subset: HashSet<MultiModeCellId> =
        [all[0], all[3], all[all.len() - 1]].into_iter().collect();
    let mask = MultiModeActiveMask::from_cell_set(&space, &subset);
    assert_eq!(mask.active_cell_count(), subset.len());
    for c in &all {
        assert_eq!(mask.is_cell_active(*c), subset.contains(c));
    }
    assert!(mask.is_mode_enabled(all[0].mode_idx));
    assert!(mask.is_mode_enabled(all[all.len() - 1].mode_idx));
}
