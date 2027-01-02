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
    // Small-n levels (n = 12 per target level) intentionally stay conservative via the `B Lambda B`
    // Bayes shrinkage term, so bound upper SE/SD ratios explicitly to catch arbitrary inflation.
    let expected_quiet_sd = 2.0 * (2.0f64 / 12.0).sqrt();
    let expected_noisy_sd = 8.0 * (2.0f64 / 12.0).sqrt();
    assert!(
        q_rate >= 0.92,
        "quiet mode 95% coverage must not be overconfident: {q_rate:.3}"
    );
    assert!(
        q_se_mean <= expected_quiet_sd * 1.9,
        "quiet mode SE inflated excessively (mean_se={q_se_mean:.3}, empirical_sd={expected_quiet_sd:.3})"
    );
    assert!(
        (0.90..=0.99).contains(&n_rate),
        "noisy mode 95% coverage out of bounds: {n_rate:.3}"
    );
    assert!(
        n_se_mean <= expected_noisy_sd * 1.35,
        "noisy mode SE inflated excessively (mean_se={n_se_mean:.3}, empirical_sd={expected_noisy_sd:.3})"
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
    // Fixed small lack-of-fit term (independent of game count) plus fresh independent noise per rung.
    let lack_of_fit: Vec<f64> = (0..cells.len()).map(|_| 0.5 * sampler.sample()).collect();
    let reps = 20usize;

    let mut prev_mean_se = f64::INFINITY;
    for games in [96u32, 192, 384, 768] {
        let game_se = 25.0 / f64::from(games).sqrt();
        let mut se_sum = 0.0f64;
        for _rep in 0..reps {
            let obs: Vec<MultiModeObservation> = cells
                .iter()
                .zip(lack_of_fit.iter())
                .map(|(&cell, &lof)| MultiModeObservation {
                    cell,
                    fidelity: EvalFidelity::High,
                    score: 82.0 + lof + game_se * sampler.sample(),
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
            se_sum += delta_mean_se(post, 3);
        }
        let mean_se = se_sum / (reps as f64);
        assert!(
            mean_se.is_finite() && mean_se > 0.0 && mean_se < prev_mean_se,
            "deepening {games} games must strictly shrink mean SE (cur={mean_se:.4}, prev={prev_mean_se:.4})"
        );
        prev_mean_se = mean_se;
    }
}

#[test]
fn undeclared_interaction_extrapolation_covers_imbalanced_level_and_leaves_balanced_unchanged() {
    // Undeclared `target x torches` interaction (`t3` only observed at `torches = 3`, mimicking
    // Wave 6.5 `shadow-hunt.target_points = 10`!), while `t0..t2` span all 3 torch levels.
    let space = build_2mode_space(false);
    let cfg = MultiModeSurrogateConfig::default();
    let mut sampler = NormalSampler::new(0xCAFE_BABE);
    let all_cells = space.enumerate_mode_cells(0);
    let cell_lvls: Vec<(&str, &str)> = all_cells
        .iter()
        .map(|&cell| {
            let lvls = space
                .cell_axis_levels(cell)
                .unwrap_or_else(|e| unreachable!("{e}"));
            let t = match lvls.get("target").map(String::as_str) {
                Some("t0") => "t0",
                Some("t1") => "t1",
                Some("t2") => "t2",
                _ => "t3",
            };
            let k = match lvls.get("torches").map(String::as_str) {
                Some("2") => "2",
                Some("3") => "3",
                _ => "4",
            };
            (t, k)
        })
        .collect();

    let mut covered_t3 = 0usize;
    let trials = 80usize;
    let mut bal_se_sum = 0.0f64;
    let mut imb_se_t3_sum = 0.0f64;
    let mut imb_se_t0_sum = 0.0f64;
    for _ in 0..trials {
        // Draw random zero-mean `target x torches` interaction matrix (SD = 4.0) per trial.
        let mut inter = [[0.0f64; 3]; 4];
        for row in &mut inter {
            let raw = [sampler.sample(), sampler.sample(), sampler.sample()];
            let mean = (raw[0] + raw[1] + raw[2]) / 3.0;
            for (slot, &v) in row.iter_mut().zip(raw.iter()) {
                *slot = 4.0 * (v - mean);
            }
        }
        let mut obs_bal = Vec::with_capacity(all_cells.len());
        let mut obs_imb = Vec::new();
        for (&cell, &(t, k)) in all_cells.iter().zip(cell_lvls.iter()) {
            let ti = match t {
                "t0" => 0,
                "t1" => 1,
                "t2" => 2,
                _ => 3,
            };
            let ki = match k {
                "2" => 0,
                "3" => 1,
                _ => 2,
            };
            let o = MultiModeObservation {
                cell,
                fidelity: EvalFidelity::High,
                score: 80.0 + inter[ti][ki] + 1.5 * sampler.sample(),
                score_se: 1.5,
                appeal: 7.3,
                appeal_se: 0.05,
            };
            obs_bal.push(o);
            if !(ti == 3 && ki != 1) {
                obs_imb.push(o);
            }
        }
        let surr_bal = fit_multi_mode_surrogate(&space, &obs_bal, &cfg)
            .unwrap_or_else(|e| unreachable!("bal fit: {e}"));
        let post_bal = &surr_bal
            .predict_marginal_axes_for_mode(&space, 0)
            .unwrap_or_else(|e| unreachable!("{e}"))[0];
        // On a balanced design, `p_bar == p_hat`, so `cov_matrix` matches `X_bar cov_hc2 X_bar^T`
        // with zero extrapolation penalty (verified via `calibrated_score_marginal_cov`).
        bal_se_sum += post_bal.cov_matrix[3 * 4 + 3].sqrt();

        let surr_imb = fit_multi_mode_surrogate(&space, &obs_imb, &cfg)
            .unwrap_or_else(|e| unreachable!("imb fit: {e}"));
        let post_imb = &surr_imb
            .predict_marginal_axes_for_mode(&space, 0)
            .unwrap_or_else(|e| unreachable!("{e}"))[0];
        let t3_se = post_imb.cov_matrix[3 * 4 + 3].sqrt();
        imb_se_t3_sum += t3_se;
        imb_se_t0_sum += post_imb.cov_matrix[0].sqrt();
        // True population marginal mean for `t3` is `80.0` (since row interactions sum to 0).
        if (post_imb.level_means[3] - 80.0).abs() <= 1.959_964 * t3_se {
            covered_t3 += 1;
        }
    }

    let cov_rate = (covered_t3 as f64) / (trials as f64);
    assert!(
        cov_rate >= 0.90,
        "imbalanced t3 with undeclared target x torches interaction must achieve >= 90% coverage, got {cov_rate:.3}"
    );
    assert!(
        imb_se_t3_sum / (trials as f64) > imb_se_t0_sum / (trials as f64) * 1.4
            && imb_se_t3_sum > bal_se_sum * 1.4,
        "extrapolated t3 SE must exceed balanced levels (imb_t3={:.3}, imb_t0={:.3}, bal_t3={:.3})",
        imb_se_t3_sum / (trials as f64),
        imb_se_t0_sum / (trials as f64),
        bal_se_sum / (trials as f64)
    );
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
    let inter_col = space.main_end();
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

    // 2. Tiny sample (`n = 8 < 12`) must fall back identically to `mode_score_marginal_fit(0).cov_beta`.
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
    let adapter = space
        .mode_adapter(0)
        .unwrap_or_else(|| unreachable!("mode 0"));
    let basis = adapter.basis();
    let sp = adapter.space();
    let mode_fit = small_surr
        .mode_score_marginal_fit(0)
        .unwrap_or_else(|| unreachable!("mode 0 marginal fit"));
    let local_dim = basis.dim();
    let local_avg = |target_lvl: &str| -> Vec<f64> {
        let mut acc = vec![0.0f64; local_dim];
        let mut cnt = 0usize;
        for &cell in &small_cells {
            let lvls = space
                .cell_axis_levels(cell)
                .unwrap_or_else(|e| unreachable!("{e}"));
            if lvls.get("target").map(String::as_str) == Some(target_lvl) {
                let coords = sp
                    .decode_index(cell.local_cell_idx)
                    .unwrap_or_else(|| unreachable!("coords"));
                let row = basis
                    .encode_coords(&coords)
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
    let diff: Vec<f64> = local_avg("t3")
        .into_iter()
        .zip(local_avg("t0"))
        .map(|(a, b)| a - b)
        .collect();
    let mut expected_var = 0.0f64;
    for r in 0..local_dim {
        for c in 0..local_dim {
            expected_var += diff[r] * mode_fit.cov_beta[r * local_dim + c] * diff[c];
        }
    }
    let expected_small = expected_var.max(0.0).sqrt();
    let got_small = contrast_se_ij(small_post, 3, 0);
    assert!(
        (got_small - expected_small).abs() < 1e-11,
        "small-sample fallback must match mode_score_marginal_fit(0).cov_beta (got={got_small}, expected={expected_small})"
    );
}
