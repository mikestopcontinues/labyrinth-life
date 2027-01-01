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

fn brute_force_rank_candidates(
    posts: &[crate::surrogate::CellPosterior],
    alpha: f64,
    beta: f64,
    seed: u64,
    use_base_sd: bool,
) -> Vec<(f64, u64, MultiModeCellId)> {
    let s_sd: Vec<f64> = posts
        .iter()
        .map(|p| {
            if use_base_sd {
                p.base_score_sd
            } else {
                p.score_sd
            }
        })
        .collect();
    let a_sd: Vec<f64> = posts
        .iter()
        .map(|p| {
            if use_base_sd {
                p.base_appeal_sd
            } else {
                p.appeal_sd
            }
        })
        .collect();
    let s_ucb: Vec<f64> = posts
        .iter()
        .zip(&s_sd)
        .map(|(p, &sd)| p.score_mean + beta * sd)
        .collect();
    let a_ucb: Vec<f64> = posts
        .iter()
        .zip(&a_sd)
        .map(|(p, &sd)| p.appeal_mean + beta * sd)
        .collect();
    let norm = |xs: &[f64]| -> Vec<f64> {
        let lo = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if !((hi - lo).is_finite() && (hi - lo) > 1e-12) {
            return vec![0.5; xs.len()];
        }
        xs.iter().map(|&v| (v - lo) / (hi - lo)).collect()
    };
    let su = norm(&s_ucb);
    let au = norm(&a_ucb);
    let ss = norm(&s_sd);
    let aa = norm(&a_sd);
    let is_front: Vec<bool> = (0..posts.len())
        .map(|i| {
            !(0..posts.len()).any(|j| {
                j != i
                    && s_ucb[j] >= s_ucb[i]
                    && a_ucb[j] >= a_ucb[i]
                    && (s_ucb[j] > s_ucb[i] || a_ucb[j] > a_ucb[i])
            })
        })
        .collect();
    let hash_cell = |c: MultiModeCellId| -> u64 {
        let mut x = seed
            ^ (c.mode_idx as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (c.local_cell_idx as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    };
    let mut ranked: Vec<(f64, u64, MultiModeCellId)> = posts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let ex = f64::midpoint(su[i], au[i]) + if is_front[i] { 0.25 } else { 0.0 };
            let ep = f64::midpoint(ss[i], aa[i]);
            (alpha * ex + (1.0 - alpha) * ep, hash_cell(p.cell), p.cell)
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    ranked
}

fn rebuild_precision_cov(
    base_rows: &[(SparseRow, f64)],
    dim: usize,
    main_end: usize,
    prior_sd: f64,
    tau2: f64,
) -> Vec<f64> {
    let base_tau2 = prior_sd * prior_sd;
    let mut prec = vec![0.0f64; dim * dim];
    for &(ref row, se) in base_rows {
        let w = 1.0 / (se * se + tau2);
        for (&ia, &va) in row.idx.iter().zip(&row.val) {
            for (&ib, &vb) in row.idx.iter().zip(&row.val) {
                prec[usize::from(ia) * dim + usize::from(ib)] += w * va * vb;
            }
        }
    }
    for a in 0..dim {
        let lam = if a == 0 {
            1e-4
        } else if a < main_end {
            1.5 / base_tau2
        } else {
            6.0 / base_tau2
        };
        prec[a * dim + a] += lam;
    }
    crate::surrogate::cholesky_invert(&prec, dim)
}

fn rebuild_delta_cov(
    pairs: &[(usize, f64)],
    mode_count: usize,
    prior_sd: f64,
    floor2: f64,
) -> Vec<f64> {
    let d = 1 + mode_count;
    let mut prec = vec![0.0f64; d * d];
    for &(m, pair_se2) in pairs {
        let w = 1.0 / (pair_se2 + floor2).max(1e-6);
        let idx = [0usize, 1 + m];
        for &a in &idx {
            for &b in &idx {
                prec[a * d + b] += w;
            }
        }
    }
    prec[0] += 1e-4;
    for m in 0..mode_count {
        prec[(1 + m) * d + (1 + m)] += 1.0 / (prior_sd * prior_sd);
    }
    crate::surrogate::cholesky_invert(&prec, d)
}

#[test]
fn kb_on_matches_independent_bruteforce_recomputed_reference() {
    let space = build_small_space();
    let all = space.enumerate_coherent_cells();
    let surr_cfg = MultiModeSurrogateConfig::default();
    let mut obs = Vec::new();
    let mut scr_rows_s = Vec::new();
    let mut scr_rows_a = Vec::new();
    let mut delta_pairs_s = Vec::new();
    let mut delta_pairs_a = Vec::new();
    for (idx, &cell) in all.iter().enumerate() {
        if idx % 2 == 0 {
            let s = 70.0 + 3.0 * (cell.local_cell_idx as f64) + 2.0 * (cell.mode_idx as f64);
            let a = 7.1 + 0.04 * (cell.local_cell_idx as f64);
            obs.push(MultiModeObservation {
                cell,
                fidelity: EvalFidelity::Screen,
                score: s,
                score_se: 2.5,
                appeal: a,
                appeal_se: 0.09,
            });
            let row = space
                .encode_cell(cell)
                .unwrap_or_else(|e| unreachable!("{e}"));
            scr_rows_s.push((row.clone(), 2.5));
            scr_rows_a.push((row, 0.09));
            if idx == 0 {
                obs.push(MultiModeObservation {
                    cell,
                    fidelity: EvalFidelity::High,
                    score: s + 2.0,
                    score_se: 1.5,
                    appeal: a + 0.05,
                    appeal_se: 0.06,
                });
                delta_pairs_s.push((cell.mode_idx, 2.5_f64 * 2.5 + 1.5 * 1.5));
                delta_pairs_a.push((cell.mode_idx, 0.09_f64 * 0.09 + 0.06 * 0.06));
            }
        }
    }
    let surr =
        fit_multi_mode_surrogate(&space, &obs, &surr_cfg).unwrap_or_else(|e| unreachable!("{e}"));
    let sb = surr.score_base_fit();
    let ab = surr.appeal_base_fit();
    let (typ_scr_s, typ_scr_a) = surr.typical_screen_se();
    let (typ_hi_s, typ_hi_a) = surr.typical_high_se();
    let mut saw_kb_diff = false;

    for seed in [7u64, 42, 123] {
        let bcfg = MultiModeBatchConfig {
            screen_budget: 5,
            promote_budget: 3,
            min_per_mode_screen: 1,
            min_pairs_per_mode: 2,
            frontier_alpha: 0.65,
            ucb_beta: 1.0,
            seed,
        };
        let kb_on = select_multi_mode_batch_masked_with_kb(&space, &surr, &bcfg, None, true)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let kb_off = select_multi_mode_batch_masked_with_kb(&space, &surr, &bcfg, None, false)
            .unwrap_or_else(|e| unreachable!("{e}"));
        if kb_on != kb_off {
            saw_kb_diff = true;
        }

        // Independent Stage A brute-force precision rebuild.
        let mut scr_posts: Vec<_> = all
            .iter()
            .filter_map(|&c| {
                let p = surr.predict_cell(&space, c).ok()?;
                (!p.has_screen && !p.has_high).then_some(p)
            })
            .collect();
        let scr_enc: Vec<SparseRow> = scr_posts
            .iter()
            .map(|p| {
                space
                    .encode_cell(p.cell)
                    .unwrap_or_else(|e| unreachable!("{e}"))
            })
            .collect();
        let mut ref_s_rows = scr_rows_s.clone();
        let mut ref_a_rows = scr_rows_a.clone();
        let mut picked_a = vec![false; scr_posts.len()];
        let mut cnt_a = vec![0usize; space.mode_count()];
        let mut ref_screen = Vec::new();
        for _ in 0..bcfg.screen_budget.min(scr_posts.len()) {
            let ranked = brute_force_rank_candidates(
                &scr_posts,
                bcfg.frontier_alpha,
                bcfg.ucb_beta,
                seed,
                true,
            );
            let min_need = ranked
                .iter()
                .filter_map(|&(_, _, c)| {
                    let pos = scr_posts.iter().position(|p| p.cell == c)?;
                    (!picked_a[pos] && cnt_a[c.mode_idx] < bcfg.min_per_mode_screen)
                        .then_some(cnt_a[c.mode_idx])
                })
                .min();
            let chosen = ranked
                .iter()
                .find_map(|&(_, _, c)| {
                    let pos = scr_posts.iter().position(|p| p.cell == c)?;
                    let ok = !picked_a[pos] && min_need.is_none_or(|m| cnt_a[c.mode_idx] < m + 1);
                    ok.then_some((pos, c))
                })
                .unwrap_or_else(|| unreachable!());
            picked_a[chosen.0] = true;
            cnt_a[chosen.1.mode_idx] += 1;
            ref_screen.push(chosen.1);
            ref_s_rows.push((scr_enc[chosen.0].clone(), typ_scr_s));
            ref_a_rows.push((scr_enc[chosen.0].clone(), typ_scr_a));
            let cs = rebuild_precision_cov(
                &ref_s_rows,
                space.dim(),
                space.main_end(),
                surr_cfg.score_prior_sd,
                sb.tau2,
            );
            let ca = rebuild_precision_cov(
                &ref_a_rows,
                space.dim(),
                space.main_end(),
                surr_cfg.appeal_prior_sd,
                ab.tau2,
            );
            for (j, p) in scr_posts.iter_mut().enumerate() {
                p.base_score_sd =
                    (quad_form_sparse(&cs, &scr_enc[j], space.dim()) + sb.tau2).sqrt();
                p.base_appeal_sd =
                    (quad_form_sparse(&ca, &scr_enc[j], space.dim()) + ab.tau2).sqrt();
            }
        }
        assert_eq!(
            kb_on.screen_cells, ref_screen,
            "Stage A brute-force KB parity failed (seed={seed})"
        );

        // Independent Stage B brute-force discrepancy precision rebuild.
        let mut pro_posts: Vec<_> = all
            .iter()
            .filter_map(|&c| {
                let p = surr.predict_cell(&space, c).ok()?;
                (p.has_screen && !p.has_high).then_some(p)
            })
            .collect();
        let mut ref_ds = delta_pairs_s.clone();
        let mut ref_da = delta_pairs_a.clone();
        let mut picked_b = vec![false; pro_posts.len()];
        let mut cnt_b: Vec<usize> = (0..space.mode_count())
            .map(|m| surr.pair_count(m))
            .collect();
        let mut ref_promote = Vec::new();
        let f2s = surr_cfg.score_delta_noise_floor * surr_cfg.score_delta_noise_floor;
        let f2a = surr_cfg.appeal_delta_noise_floor * surr_cfg.appeal_delta_noise_floor;
        for _ in 0..bcfg.promote_budget.min(pro_posts.len()) {
            let ranked = brute_force_rank_candidates(
                &pro_posts,
                bcfg.frontier_alpha,
                bcfg.ucb_beta,
                seed.wrapping_add(1),
                false,
            );
            let min_need = ranked
                .iter()
                .filter_map(|&(_, _, c)| {
                    let pos = pro_posts.iter().position(|p| p.cell == c)?;
                    (!picked_b[pos] && cnt_b[c.mode_idx] < bcfg.min_pairs_per_mode)
                        .then_some(cnt_b[c.mode_idx])
                })
                .min();
            let chosen = ranked
                .iter()
                .find_map(|&(_, _, c)| {
                    let pos = pro_posts.iter().position(|p| p.cell == c)?;
                    let ok = !picked_b[pos] && min_need.is_none_or(|m| cnt_b[c.mode_idx] < m + 1);
                    ok.then_some((pos, c))
                })
                .unwrap_or_else(|| unreachable!());
            picked_b[chosen.0] = true;
            cnt_b[chosen.1.mode_idx] += 1;
            ref_promote.push(chosen.1);
            let (ss, sa) = surr
                .direct_screen_obs(chosen.1)
                .map_or((typ_scr_s, typ_scr_a), |((_, s), (_, a))| (s, a));
            ref_ds.push((chosen.1.mode_idx, ss * ss + typ_hi_s * typ_hi_s));
            ref_da.push((chosen.1.mode_idx, sa * sa + typ_hi_a * typ_hi_a));
            let cds = rebuild_delta_cov(
                &ref_ds,
                space.mode_count(),
                surr_cfg.score_delta_prior_sd,
                f2s,
            );
            let cda = rebuild_delta_cov(
                &ref_da,
                space.mode_count(),
                surr_cfg.appeal_delta_prior_sd,
                f2a,
            );
            let dd = 1 + space.mode_count();
            for p in &mut pro_posts {
                let jr = SparseRow {
                    idx: vec![0, (1 + p.cell.mode_idx) as u16],
                    val: vec![1.0, 1.0],
                };
                p.score_delta_sd = quad_form_sparse(&cds, &jr, dd).sqrt();
                p.appeal_delta_sd = quad_form_sparse(&cda, &jr, dd).sqrt();
                p.score_sd = p
                    .base_score_sd
                    .hypot(p.score_delta_sd)
                    .hypot(surr_cfg.score_delta_noise_floor);
                p.appeal_sd = p
                    .base_appeal_sd
                    .hypot(p.appeal_delta_sd)
                    .hypot(surr_cfg.appeal_delta_noise_floor);
            }
        }
        assert_eq!(
            kb_on.promote_cells, ref_promote,
            "Stage B brute-force KB parity failed (seed={seed})"
        );
    }
    assert!(
        saw_kb_diff,
        "positive control: KB-on must alter selection vs KB-off on at least one seed"
    );
}
