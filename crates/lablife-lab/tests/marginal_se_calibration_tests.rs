//! Calibration, heteroscedasticity, deepening monotonicity, prior-protection, and non-regression
//! tests for [`MultiModeSurrogate::predict_marginal_axes_for_mode`]'s regularized HC2 marginal SEs.

use lablife_lab::surrogate::{
    EvalFidelity, FactorAxisSpec, MarginalAxisPosterior, ModeSliceSpec, MultiModeCellId,
    MultiModeFactorSpace, MultiModeObservation, MultiModeSpaceSpec, MultiModeSurrogateConfig,
    NormalSampler, SoloFactorSpaceSpec, fit_multi_mode_surrogate,
};

fn build_2mode_space(with_unobserved_interaction: bool) -> MultiModeFactorSpace {
    let interactions = if with_unobserved_interaction {
        vec![(
            "target".to_owned(),
            "t3".to_owned(),
            "deck".to_owned(),
            "d0".to_owned(),
        )]
    } else {
        Vec::new()
    };
    let make_mode = |mode_id: &str, inter: Vec<(String, String, String, String)>| ModeSliceSpec {
        mode_id: mode_id.to_owned(),
        space: SoloFactorSpaceSpec {
            axes: vec![
                FactorAxisSpec {
                    name: "target".to_owned(),
                    levels: vec![
                        "t0".to_owned(),
                        "t1".to_owned(),
                        "t2".to_owned(),
                        "t3".to_owned(),
                    ],
                },
                FactorAxisSpec {
                    name: "deck".to_owned(),
                    levels: vec![
                        "d0".to_owned(),
                        "d1".to_owned(),
                        "d2".to_owned(),
                        "d3".to_owned(),
                    ],
                },
                FactorAxisSpec {
                    name: "torches".to_owned(),
                    levels: vec!["2".to_owned(), "3".to_owned(), "4".to_owned()],
                },
            ],
            forbidden_pairs: Vec::new(),
            interactions: inter,
        },
    };
    MultiModeFactorSpace::try_new(&MultiModeSpaceSpec {
        modes: vec![
            make_mode("quiet", interactions),
            make_mode("noisy", Vec::new()),
        ],
        shared_axes: vec!["deck".to_owned()],
    })
    .unwrap_or_else(|e| unreachable!("valid space: {e}"))
}

fn contrast_se_ij(post: &MarginalAxisPosterior, i: usize, j: usize) -> f64 {
    let k = post.level_values.len();
    (post.cov_matrix[i * k + i] + post.cov_matrix[j * k + j] - 2.0 * post.cov_matrix[i * k + j])
        .max(0.0)
        .sqrt()
}

fn raw_contrast_se_ij(
    space: &MultiModeFactorSpace,
    surr: &lablife_lab::surrogate::MultiModeSurrogate,
    mode_idx: usize,
    lvl_i: &str,
    lvl_j: &str,
    restrict_cells: Option<&[MultiModeCellId]>,
) -> f64 {
    let d = space.dim();
    let cov = &surr.score_base_fit().cov_beta;
    let avg_vec = |target_lvl: &str| -> Vec<f64> {
        let mut acc = vec![0.0f64; d];
        let mut cnt = 0usize;
        let pool: Vec<MultiModeCellId> = restrict_cells.map_or_else(
            || space.enumerate_mode_cells(mode_idx),
            <[MultiModeCellId]>::to_vec,
        );
        for cell in pool {
            if cell.mode_idx != mode_idx {
                continue;
            }
            let lvls = space
                .cell_axis_levels(cell)
                .unwrap_or_else(|e| unreachable!("{e}"));
            if lvls.get("target").map(String::as_str) == Some(target_lvl) {
                let row = space
                    .encode_cell(cell)
                    .unwrap_or_else(|e| unreachable!("{e}"));
                for (&c, &v) in row.idx.iter().zip(row.val.iter()) {
                    acc[usize::from(c)] += v;
                }
                cnt += 1;
            }
        }
        let inv = 1.0 / (cnt.max(1) as f64);
        for v in &mut acc {
            *v *= inv;
        }
        acc
    };
    let a = avg_vec(lvl_i);
    let b = avg_vec(lvl_j);
    let diff: Vec<f64> = a.iter().zip(b.iter()).map(|(x, y)| x - y).collect();
    let mut var = 0.0f64;
    for r in 0..d {
        let row_off = r * d;
        for c in 0..d {
            var += diff[r] * cov[row_off + c] * diff[c];
        }
    }
    var.max(0.0).sqrt()
}

fn delta_mean_se(post: &MarginalAxisPosterior, idx: usize) -> f64 {
    let k = post.level_values.len();
    let kf = k as f64;
    let mut var = 0.0f64;
    for a in 0..k {
        let ca = if a == idx { 1.0 - 1.0 / kf } else { -1.0 / kf };
        for b in 0..k {
            let cb = if b == idx { 1.0 - 1.0 / kf } else { -1.0 / kf };
            var += ca * cb * post.cov_matrix[a * k + b];
        }
    }
    var.max(0.0).sqrt()
}

#[test]
fn pure_null_heteroscedastic_maintains_honest_95_coverage_per_mode() {
    let space = build_2mode_space(false);
    let cfg = MultiModeSurrogateConfig::default();
    let mut sampler = NormalSampler::new(0x5EED_CAFE);
    let n_trials = 80usize;
    let mut cov_quiet = 0usize;
    let mut cov_noisy = 0usize;
    let mut total_per_mode = 0usize;
    let mut se_quiet_sum = 0.0f64;
    let mut se_noisy_sum = 0.0f64;

    // Mode 0 (`quiet`) has true noise SD = 2.0; mode 1 (`noisy`) has true noise SD = 8.0,
    // while both report identical nominal `score_se = 4.0` (strong cross-mode heteroscedasticity).
    for _trial in 0..n_trials {
        let mut obs = Vec::new();
        for cell in space.enumerate_coherent_cells() {
            let sigma = if cell.mode_idx == 0 { 2.0 } else { 8.0 };
            obs.push(MultiModeObservation {
                cell,
                fidelity: EvalFidelity::High,
                score: 75.0 + sigma * sampler.sample(),
                score_se: 4.0,
                appeal: 7.2,
                appeal_se: 0.05,
            });
        }
        let surr = fit_multi_mode_surrogate(&space, &obs, &cfg)
            .unwrap_or_else(|e| unreachable!("fit: {e}"));
        let q_post = &surr
            .predict_marginal_axes_for_mode(&space, 0)
            .unwrap_or_else(|e| unreachable!("{e}"))[0];
        let n_post = &surr
            .predict_marginal_axes_for_mode(&space, 1)
            .unwrap_or_else(|e| unreachable!("{e}"))[0];
        for i in 0..4 {
            for j in (i + 1)..4 {
                let q_se = contrast_se_ij(q_post, i, j);
                let n_se = contrast_se_ij(n_post, i, j);
                if (q_post.level_means[i] - q_post.level_means[j]).abs() <= 1.959_964 * q_se {
                    cov_quiet += 1;
                }
                if (n_post.level_means[i] - n_post.level_means[j]).abs() <= 1.959_964 * n_se {
                    cov_noisy += 1;
                }
                se_quiet_sum += q_se;
                se_noisy_sum += n_se;
                total_per_mode += 1;
            }
        }
    }

    let q_rate = (cov_quiet as f64) / (total_per_mode as f64);
    let n_rate = (cov_noisy as f64) / (total_per_mode as f64);
    let q_se_mean = se_quiet_sum / (total_per_mode as f64);
    let n_se_mean = se_noisy_sum / (total_per_mode as f64);
    assert!(
        q_rate >= 0.92,
        "quiet mode 95% coverage must not be overconfident: {q_rate:.3}"
    );
    assert!(
        (0.90..=0.99).contains(&n_rate),
        "noisy mode 95% coverage out of bounds: {n_rate:.3}"
    );
    assert!(
        n_se_mean > q_se_mean * 1.8,
        "regularized HC2 must adapt SEs across heteroscedastic modes (quiet={q_se_mean:.3}, noisy={n_se_mean:.3})"
    );
}

#[test]
fn well_sampled_homoscedastic_null_is_tightly_calibrated_near_95_percent() {
    let space = MultiModeFactorSpace::try_new(&MultiModeSpaceSpec {
        modes: vec![ModeSliceSpec {
            mode_id: "null".to_owned(),
            space: SoloFactorSpaceSpec {
                axes: vec![
                    FactorAxisSpec {
                        name: "target".to_owned(),
                        levels: vec![
                            "t0".to_owned(),
                            "t1".to_owned(),
                            "t2".to_owned(),
                            "t3".to_owned(),
                        ],
                    },
                    FactorAxisSpec {
                        name: "deck".to_owned(),
                        levels: (0..8).map(|i| format!("d{i}")).collect(),
                    },
                    FactorAxisSpec {
                        name: "torches".to_owned(),
                        levels: (0..6).map(|i| format!("k{i}")).collect(),
                    },
                ],
                forbidden_pairs: Vec::new(),
                interactions: Vec::new(),
            },
        }],
        shared_axes: Vec::new(),
    })
    .unwrap_or_else(|e| unreachable!("valid space: {e}"));
    let cfg = MultiModeSurrogateConfig::default();
    let mut sampler = NormalSampler::new(0xABCD_1234);
    let mut covered = 0usize;
    let mut total = 0usize;
    // 48 cells per `target` level, true noise SD = 4.0, nominal `score_se = 4.0`.
    for _trial in 0..80 {
        let obs: Vec<MultiModeObservation> = space
            .enumerate_mode_cells(0)
            .into_iter()
            .map(|cell| MultiModeObservation {
                cell,
                fidelity: EvalFidelity::High,
                score: 75.0 + 4.0 * sampler.sample(),
                score_se: 4.0,
                appeal: 7.2,
                appeal_se: 0.05,
            })
            .collect();
        let surr = fit_multi_mode_surrogate(&space, &obs, &cfg)
            .unwrap_or_else(|e| unreachable!("fit: {e}"));
        let post = &surr
            .predict_marginal_axes_for_mode(&space, 0)
            .unwrap_or_else(|e| unreachable!("{e}"))[0];
        for i in 0..4 {
            for j in (i + 1)..4 {
                let se = contrast_se_ij(post, i, j);
                if (post.level_means[i] - post.level_means[j]).abs() <= 1.959_964 * se {
                    covered += 1;
                }
                total += 1;
            }
        }
    }
    let rate = (covered as f64) / (total as f64);
    assert!(
        (0.92..=0.985).contains(&rate),
        "well-sampled homoscedastic null 95% coverage out of bounds: {rate:.3}"
    );
}

#[test]
fn strong_signal_separates_sharply_without_tau100_clamp_while_leaving_base_fit_unchanged() {
    let space = build_2mode_space(false);
    let cfg = MultiModeSurrogateConfig::default();
    let mut sampler = NormalSampler::new(0x1337_BEEF);
    let mut obs = Vec::new();
    for cell in space.enumerate_mode_cells(0) {
        let lvls = space
            .cell_axis_levels(cell)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let eff = match lvls.get("target").map(String::as_str) {
            Some("t3") => 3.5,
            Some("t2") => 0.5,
            Some("t1") => -1.0,
            _ => -3.0,
        };
        obs.push(MultiModeObservation {
            cell,
            fidelity: EvalFidelity::High,
            score: 80.0 + eff + 2.0 * sampler.sample(),
            score_se: 5.0,
            appeal: 7.4,
            appeal_se: 0.05,
        });
    }
    let surr =
        fit_multi_mode_surrogate(&space, &obs, &cfg).unwrap_or_else(|e| unreachable!("fit: {e}"));
    // Exploration fit keeps default `tau2 >= 0.25 * 20^2 = 100.0` completely unchanged.
    assert!(
        surr.score_base_fit().tau2 >= 100.0 - 1e-9,
        "default fit tau2 must remain unchanged for exploration, got {}",
        surr.score_base_fit().tau2
    );

    let post = &surr
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"))[0];
    let cal_se = contrast_se_ij(post, 3, 0);
    let clamped_se = raw_contrast_se_ij(&space, &surr, 0, "t3", "t0", None);
    assert!(
        cal_se < clamped_se * 0.45,
        "calibrated SE ({cal_se:.3}) should be much tighter than tau2>=100 SE ({clamped_se:.3})"
    );
    let z_sep = (post.level_means[3] - post.level_means[0]) / cal_se;
    assert!(
        z_sep > 3.5,
        "genuine +6.5-pt effect must separate crisply, got z={z_sep:.2}"
    );
}

#[test]
fn continuous_deepening_monotonically_shrinks_marginal_se() {
    let space = build_2mode_space(false);
    let cfg = MultiModeSurrogateConfig::default();
    let cells = space.enumerate_mode_cells(0);
    let mut sampler = NormalSampler::new(0xD00D_F00D);
    let base_unit_noise: Vec<f64> = (0..cells.len()).map(|_| sampler.sample()).collect();

    let mut prev_se = f64::INFINITY;
    for games in [96u32, 192, 384, 768] {
        let game_se = 25.0 / f64::from(games).sqrt();
        let obs: Vec<MultiModeObservation> = cells
            .iter()
            .zip(base_unit_noise.iter())
            .map(|(&cell, &z)| MultiModeObservation {
                cell,
                fidelity: EvalFidelity::High,
                score: 82.0 + game_se * z,
                score_se: game_se,
                appeal: 7.4,
                appeal_se: 0.05,
            })
            .collect();
        let surr = fit_multi_mode_surrogate(&space, &obs, &cfg)
            .unwrap_or_else(|e| unreachable!("fit: {e}"));
        let post = &surr
            .predict_marginal_axes_for_mode(&space, 0)
            .unwrap_or_else(|e| unreachable!("{e}"))[0];
        let se = delta_mean_se(post, 3);
        assert!(
            se.is_finite() && se > 0.0 && se < prev_se,
            "deepening {games} games must strictly shrink SE (cur={se:.4}, prev={prev_se:.4})"
        );
        prev_se = se;
    }
}

#[test]
fn unobserved_interaction_column_retains_bayesian_prior_variance_and_small_n_falls_back() {
    // 1. Unobserved interaction `(target=t3, deck=d0)` must NOT collapse to 0 like naive HC2.
    let space = build_2mode_space(true);
    let cfg = MultiModeSurrogateConfig::default();
    let mut obs = Vec::new();
    for cell in space.enumerate_mode_cells(0) {
        let lvls = space
            .cell_axis_levels(cell)
            .unwrap_or_else(|e| unreachable!("{e}"));
        if lvls.get("target").map(String::as_str) == Some("t3")
            && lvls.get("deck").map(String::as_str) == Some("d0")
        {
            continue;
        }
        obs.push(MultiModeObservation {
            cell,
            fidelity: EvalFidelity::High,
            score: 80.0, // zero residuals everywhere!
            score_se: 2.0,
            appeal: 7.3,
            appeal_se: 0.05,
        });
    }
    let surr =
        fit_multi_mode_surrogate(&space, &obs, &cfg).unwrap_or_else(|e| unreachable!("fit: {e}"));
    let inter_col = space.dim() - 1;
    let d = space.dim();
    let post_t3 = &surr
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"))[0];
    let t3_var = post_t3.cov_matrix[3 * 4 + 3];
    // Prior variance on the unobserved interaction column is `score_prior_sd^2 / 6 = 400 / 6`.
    // With `deck` having 4 levels, `x_bar(t3)` places weight `0.25` on it -> `0.25^2 * 66.67 = 4.167`.
    assert!(
        t3_var > 4.0,
        "unobserved interaction must retain Bayesian prior variance (>4.0), got {t3_var:.4} (dim={d}, inter_col={inter_col})"
    );
    assert!((surr.score_base_fit().cov_beta[inter_col * d + inter_col] - 400.0 / 6.0).abs() < 1e-6);

    // 2. Tiny sample (`n = 8 < 12`) must fall back identically to `score_base.cov_beta`.
    let small_cells: Vec<MultiModeCellId> =
        space.enumerate_mode_cells(0).into_iter().take(8).collect();
    let small_obs: Vec<MultiModeObservation> = small_cells
        .iter()
        .map(|&cell| MultiModeObservation {
            cell,
            fidelity: EvalFidelity::High,
            score: 80.0,
            score_se: 2.0,
            appeal: 7.3,
            appeal_se: 0.05,
        })
        .collect();
    let small_surr = fit_multi_mode_surrogate(&space, &small_obs, &cfg)
        .unwrap_or_else(|e| unreachable!("fit: {e}"));
    let small_post = &small_surr
        .predict_marginal_axes_for_mode(&space, 0)
        .unwrap_or_else(|e| unreachable!("{e}"))[0];
    let expected_small = raw_contrast_se_ij(&space, &small_surr, 0, "t3", "t0", Some(&small_cells));
    let got_small = contrast_se_ij(small_post, 3, 0);
    assert!(
        (got_small - expected_small).abs() < 1e-11,
        "small-sample fallback must match score_base.cov_beta (got={got_small}, expected={expected_small})"
    );
}
