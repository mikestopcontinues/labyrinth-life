use super::*;
use crate::surrogate::{SparseRow, sherman_morrison_update};
use std::collections::HashSet;

struct LinearTestAdapter {
    rows: Vec<SparseRow>,
    beta: Vec<f64>,
    cov: Vec<f64>,
    dim: usize,
    obs_noise_var: f64,
}

impl PosteriorAdapter for LinearTestAdapter {
    fn candidate_count(&self) -> usize {
        self.rows.len()
    }
    fn num_objectives(&self) -> usize {
        1
    }
    fn objective_scales(&self) -> [f64; 2] {
        [1.0, 1.0]
    }
    fn draw_joint_landscape(
        &self,
        scale_mult: f64,
        rng: &mut StreamRng,
        diag: &mut AcqDiagnostics,
        out: &mut [JointActionDraw],
    ) {
        let Ok(l) = cholesky_lower_with_diagnostics(&self.cov, self.dim, diag) else {
            diag.nonfinite_draws += out.len();
            return;
        };
        let mut z = vec![0.0; self.dim];
        let mut draw_beta = vec![0.0; self.dim];
        if draw_correlated_vector(
            &self.beta,
            &l,
            self.dim,
            scale_mult,
            rng,
            &mut z,
            &mut draw_beta,
        )
        .is_err()
        {
            diag.nonfinite_draws += out.len();
            return;
        }
        for (slot, row) in out.iter_mut().zip(&self.rows) {
            let mut v = 0.0;
            for (&c, &w) in row.idx.iter().zip(&row.val) {
                v += w * draw_beta[usize::from(c)];
            }
            *slot = JointActionDraw {
                obj0: v,
                obj1: 0.0,
                feasible: true,
                feasibility_prob: 1.0,
            };
        }
    }
    fn apply_fantasy_update(&mut self, action_idx: usize, _diag: &mut AcqDiagnostics) {
        sherman_morrison_update(
            &mut self.cov,
            &self.rows[action_idx],
            self.dim,
            self.obs_noise_var,
        );
    }
}

struct FixedDrawAdapter {
    n_obj: usize,
    draws: Vec<JointActionDraw>,
}

impl PosteriorAdapter for FixedDrawAdapter {
    fn candidate_count(&self) -> usize {
        self.draws.len()
    }
    fn num_objectives(&self) -> usize {
        self.n_obj
    }
    fn objective_scales(&self) -> [f64; 2] {
        [1.0, 1.0]
    }
    fn draw_joint_landscape(
        &self,
        _scale_mult: f64,
        _rng: &mut StreamRng,
        _diag: &mut AcqDiagnostics,
        out: &mut [JointActionDraw],
    ) {
        out.copy_from_slice(&self.draws);
    }
    fn apply_fantasy_update(&mut self, _action_idx: usize, _diag: &mut AcqDiagnostics) {}
}

#[test]
fn student_t_scale_preserves_variance_and_heavier_tail_kurtosis() {
    let mut rng_g = StreamRng::from_seed_tag(42, 10);
    let mut rng_t = StreamRng::from_seed_tag(42, 10);
    let n = 40_000usize;
    let mut sum_sq_t = 0.0;
    let mut tail_g = 0usize;
    let mut tail_t = 0usize;
    for _ in 0..n {
        let zg = rng_g.next_normal();
        if zg.abs() > 3.0 {
            tail_g += 1;
        }
        let st = sample_scale_mult(AcqDistribution::StudentT { df_nu: 5.0 }, 1.0, &mut rng_t);
        let zt = st * rng_t.next_normal();
        sum_sq_t += zt * zt;
        if zt.abs() > 3.0 {
            tail_t += 1;
        }
    }
    let var_t = sum_sq_t / (n as f64);
    assert!(
        (0.90..=1.10).contains(&var_t),
        "variance-normalized Student-t5 variance must stay near 1.0, got {var_t}"
    );
    assert!(
        tail_t > tail_g * 3,
        "Student-t5 must exhibit much heavier |z|>3 tails than Gaussian (t={tail_t}, g={tail_g})"
    );
}

#[test]
fn kriging_believer_diversifies_uncertainty_driven_collinear_clusters() {
    let dim = 4;
    let mut rows = Vec::new();
    let mut cands = Vec::new();
    for axis in 0..dim {
        for _ in 0..4 {
            rows.push(SparseRow {
                idx: vec![axis as u16],
                val: vec![1.0],
            });
            cands.push(AcqCandidateSpec {
                group: 0,
                cost: 1.0,
                eligible: true,
                converged: false,
            });
        }
    }
    let mut cov = vec![0.0; dim * dim];
    for i in 0..dim {
        cov[i * dim + i] = 9.0;
    }
    let mut distinct_kb = 0usize;
    let mut distinct_no_kb = 0usize;
    for seed in 1..=60u64 {
        for (kb, acc) in [(true, &mut distinct_kb), (false, &mut distinct_no_kb)] {
            let mut ad = LinearTestAdapter {
                rows: rows.clone(),
                beta: vec![0.0; dim],
                cov: cov.clone(),
                dim,
                obs_noise_var: 0.25,
            };
            let cfg = UnifiedAcqConfig {
                distribution: AcqDistribution::Gaussian,
                kappa: 1.0,
                selector: AcqSelector::Thompson,
                scalarization: ScalarizationMode::LinearWeighted,
                budget: AcqBudget::Count(4),
                enable_kriging_believer: kb,
                group_floors: Vec::new(),
                group_initial_counts: Vec::new(),
                seed,
            };
            let res =
                select_unified_batch(&cands, &mut ad, &cfg).unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!(res.selected_indices.len(), 4);
            assert_eq!(res.diagnostics.cholesky_fallbacks, 0);
            let dirs: HashSet<u16> = res
                .selected_indices
                .iter()
                .map(|&idx| rows[idx].idx[0])
                .collect();
            *acc += dirs.len();
        }
    }
    assert!(
        distinct_kb > distinct_no_kb + 20,
        "KB must cover far more orthogonal feature directions per 4-pick batch (kb={distinct_kb}, no_kb={distinct_no_kb})"
    );
}

#[test]
fn flat_landscape_is_numerically_stable_and_permutation_symmetric() {
    let dim = 6;
    let rows: Vec<SparseRow> = (0..dim)
        .map(|i| SparseRow {
            idx: vec![i as u16],
            val: vec![1.0],
        })
        .collect();
    let cands: Vec<AcqCandidateSpec> = (0..dim)
        .map(|g| AcqCandidateSpec {
            group: g,
            cost: 1.0,
            eligible: true,
            converged: false,
        })
        .collect();
    let mut cov = vec![0.0; dim * dim];
    for i in 0..dim {
        cov[i * dim + i] = 4.0;
    }
    let mut first_pick_counts = vec![0usize; dim];
    for seed in 0..600u64 {
        let mut ad = LinearTestAdapter {
            rows: rows.clone(),
            beta: vec![0.0; dim],
            cov: cov.clone(),
            dim,
            obs_noise_var: 1.0,
        };
        let cfg = UnifiedAcqConfig {
            distribution: AcqDistribution::StudentT { df_nu: 5.0 },
            budget: AcqBudget::Count(3),
            seed,
            ..UnifiedAcqConfig::default()
        };
        let res =
            select_unified_batch(&cands, &mut ad, &cfg).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(res.selected_indices.len(), 3);
        assert_eq!(res.diagnostics.cholesky_fallbacks, 0);
        assert_eq!(res.diagnostics.nonfinite_draws, 0);
        first_pick_counts[res.selected_indices[0]] += 1;
    }
    for (arm, &cnt) in first_pick_counts.iter().enumerate() {
        assert!(
            (60..=145).contains(&cnt),
            "arm {arm} showed index bias on flat symmetric landscape (cnt={cnt}/600)"
        );
    }
}

#[test]
fn cost_limit_prefilters_unaffordable_non_converged_arms() {
    let dim = 3;
    let rows: Vec<SparseRow> = (0..dim)
        .map(|i| SparseRow {
            idx: vec![i as u16],
            val: vec![1.0],
        })
        .collect();
    let cands = vec![
        AcqCandidateSpec {
            group: 0,
            cost: 5.0,
            eligible: true,
            converged: false,
        },
        AcqCandidateSpec {
            group: 0,
            cost: 10.0,
            eligible: true,
            converged: false,
        },
        AcqCandidateSpec {
            group: 0,
            cost: 4.0,
            eligible: true,
            converged: false,
        },
    ];
    let mut ad = LinearTestAdapter {
        rows,
        beta: vec![10.0, 9.0, 1.0],
        cov: vec![0.01, 0.0, 0.0, 0.0, 0.01, 0.0, 0.0, 0.0, 0.01],
        dim,
        obs_noise_var: 1.0,
    };
    let cfg = UnifiedAcqConfig {
        distribution: AcqDistribution::Gaussian,
        kappa: 0.0,
        selector: AcqSelector::Thompson,
        budget: AcqBudget::CostLimit {
            max_cost: 9.0,
            max_picks: 5,
            allow_overshoot_first: false,
        },
        seed: 7,
        ..UnifiedAcqConfig::default()
    };
    let res = select_unified_batch(&cands, &mut ad, &cfg).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(res.selected_indices, vec![0, 2]);
    assert!((res.total_cost - 9.0).abs() < 1e-9);
}

#[test]
fn multiple_converged_leaders_never_terminate_fillable_batch() {
    // H4 regression: A=100 (converged), B=90 (converged), C=80 (queryable), D=70 (queryable).
    let cands = vec![
        AcqCandidateSpec {
            group: 0,
            cost: 1.0,
            eligible: true,
            converged: true,
        },
        AcqCandidateSpec {
            group: 0,
            cost: 1.0,
            eligible: true,
            converged: true,
        },
        AcqCandidateSpec {
            group: 0,
            cost: 1.0,
            eligible: true,
            converged: false,
        },
        AcqCandidateSpec {
            group: 0,
            cost: 1.0,
            eligible: true,
            converged: false,
        },
    ];
    let draws = vec![
        JointActionDraw {
            obj0: 100.0,
            obj1: 0.0,
            feasible: true,
            feasibility_prob: 1.0,
        },
        JointActionDraw {
            obj0: 90.0,
            obj1: 0.0,
            feasible: true,
            feasibility_prob: 1.0,
        },
        JointActionDraw {
            obj0: 80.0,
            obj1: 0.0,
            feasible: true,
            feasibility_prob: 1.0,
        },
        JointActionDraw {
            obj0: 70.0,
            obj1: 0.0,
            feasible: true,
            feasibility_prob: 1.0,
        },
    ];
    for selector in [
        AcqSelector::Thompson,
        AcqSelector::TruncatedTopTwo {
            beta: 0.5,
            max_retries: 4,
        },
    ] {
        let mut ad = FixedDrawAdapter {
            n_obj: 1,
            draws: draws.clone(),
        };
        let cfg = UnifiedAcqConfig {
            selector,
            budget: AcqBudget::Count(2),
            ..UnifiedAcqConfig::default()
        };
        let res =
            select_unified_batch(&cands, &mut ad, &cfg).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(res.selected_indices, vec![2, 3]);
        if matches!(selector, AcqSelector::TruncatedTopTwo { .. }) {
            assert_eq!(res.diagnostics.ttts_runner_up_fallbacks, 2);
        }
    }
}

#[test]
fn api_boundary_validation_rejects_invalid_inputs_without_panicking() {
    let mut diag = AcqDiagnostics::default();
    assert!(cholesky_lower_with_diagnostics(&[1.0, 0.0], 2, &mut diag).is_err());
    assert!(cholesky_lower_with_diagnostics(&[1.0], 0, &mut diag).is_err());
    assert!(cholesky_lower_with_diagnostics(&[], usize::MAX, &mut diag).is_err());
    let mut rng = StreamRng::from_seed_tag(1, 1);
    let mut z = [0.0; 1];
    let mut out = [0.0; 2];
    assert!(
        draw_correlated_vector(
            &[1.0, 2.0],
            &[1.0, 0.0, 0.0, 1.0],
            2,
            1.0,
            &mut rng,
            &mut z,
            &mut out
        )
        .is_err()
    );

    // Invalid num_objectives (0 or 3) must fail loudly instead of clamping silently.
    let single_cand = vec![AcqCandidateSpec {
        group: 0,
        cost: 1.0,
        eligible: true,
        converged: false,
    }];
    let mut bad_obj0 = FixedDrawAdapter {
        n_obj: 0,
        draws: vec![JointActionDraw::default()],
    };
    assert!(
        select_unified_batch(&single_cand, &mut bad_obj0, &UnifiedAcqConfig::default()).is_err()
    );
    let mut bad_obj3 = FixedDrawAdapter {
        n_obj: 3,
        draws: vec![JointActionDraw::default()],
    };
    assert!(
        select_unified_batch(&single_cand, &mut bad_obj3, &UnifiedAcqConfig::default()).is_err()
    );

    // group_initial_counts = vec![usize::MAX] must saturate cleanly without overflow/wrap.
    let mut max_cnt_ad = FixedDrawAdapter {
        n_obj: 1,
        draws: vec![JointActionDraw {
            obj0: 5.0,
            obj1: 0.0,
            feasible: true,
            feasibility_prob: 1.0,
        }],
    };
    let max_res = select_unified_batch(
        &single_cand,
        &mut max_cnt_ad,
        &UnifiedAcqConfig {
            budget: AcqBudget::Count(1),
            group_initial_counts: vec![usize::MAX],
            ..UnifiedAcqConfig::default()
        },
    )
    .unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(max_res.selected_indices, vec![0]);

    // Excessive max_retries must be rejected to keep per-step RNG tags disjoint.
    assert!(
        select_unified_batch(
            &single_cand,
            &mut max_cnt_ad,
            &UnifiedAcqConfig {
                selector: AcqSelector::TruncatedTopTwo {
                    beta: 0.5,
                    max_retries: MAX_TTTS_RETRIES + 1,
                },
                ..UnifiedAcqConfig::default()
            },
        )
        .is_err()
    );

    // Zero-cost candidate remains selectable after hitting max_cost.
    let zc_cands = vec![
        AcqCandidateSpec {
            group: 0,
            cost: 5.0,
            eligible: true,
            converged: false,
        },
        AcqCandidateSpec {
            group: 0,
            cost: 0.0,
            eligible: true,
            converged: false,
        },
    ];
    let mut zc_ad = FixedDrawAdapter {
        n_obj: 1,
        draws: vec![
            JointActionDraw {
                obj0: 10.0,
                obj1: 0.0,
                feasible: true,
                feasibility_prob: 1.0,
            },
            JointActionDraw {
                obj0: 1.0,
                obj1: 0.0,
                feasible: true,
                feasibility_prob: 1.0,
            },
        ],
    };
    let zc_res = select_unified_batch(
        &zc_cands,
        &mut zc_ad,
        &UnifiedAcqConfig {
            budget: AcqBudget::CostLimit {
                max_cost: 5.0,
                max_picks: 4,
                allow_overshoot_first: false,
            },
            ..UnifiedAcqConfig::default()
        },
    )
    .unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(zc_res.selected_indices, vec![0, 1]);

    let mut ad = FixedDrawAdapter {
        n_obj: 2,
        draws: vec![
            JointActionDraw {
                obj0: 1.0,
                obj1: f64::NAN,
                feasible: false,
                feasibility_prob: 0.99,
            },
            JointActionDraw {
                obj0: 1.0,
                obj1: 1.0,
                feasible: false,
                feasibility_prob: f64::NAN,
            },
            JointActionDraw {
                obj0: 1.0,
                obj1: 1.0,
                feasible: false,
                feasibility_prob: 0.4,
            },
        ],
    };
    let good_cands = vec![
        AcqCandidateSpec {
            group: 0,
            cost: 1.0,
            eligible: true,
            converged: false,
        };
        3
    ];
    // M2: NaN obj1 and NaN feasibility_prob must be rejected cleanly during feasibility fallback.
    let res = select_unified_batch(
        &good_cands,
        &mut ad,
        &UnifiedAcqConfig {
            budget: AcqBudget::Count(1),
            ..UnifiedAcqConfig::default()
        },
    )
    .unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(res.selected_indices, vec![2]);
    assert_eq!(res.diagnostics.feasibility_fallbacks, 1);

    // M1: CostLimit combined with non-zero group_floors must fail loudly.
    assert!(
        select_unified_batch(
            &good_cands,
            &mut ad,
            &UnifiedAcqConfig {
                budget: AcqBudget::CostLimit {
                    max_cost: 5.0,
                    max_picks: 3,
                    allow_overshoot_first: false,
                },
                group_floors: vec![1],
                ..UnifiedAcqConfig::default()
            },
        )
        .is_err()
    );

    // H7: Candidate length mismatch, negative/NaN cost, and overflow group id must fail cleanly.
    assert!(select_unified_batch(&good_cands[..2], &mut ad, &UnifiedAcqConfig::default()).is_err());
    let mut bad_cost = good_cands.clone();
    bad_cost[0].cost = -1.0;
    assert!(select_unified_batch(&bad_cost, &mut ad, &UnifiedAcqConfig::default()).is_err());
    let mut bad_group = good_cands;
    bad_group[0].group = usize::MAX;
    assert!(select_unified_batch(&bad_group, &mut ad, &UnifiedAcqConfig::default()).is_err());
}

#[test]
fn config_enum_fields_serialize_camel_case_and_round_trip() {
    let cfg = UnifiedAcqConfig {
        distribution: AcqDistribution::StudentT { df_nu: 5.0 },
        kappa: 0.75,
        selector: AcqSelector::TruncatedTopTwo {
            beta: 0.5,
            max_retries: 8,
        },
        scalarization: ScalarizationMode::GoldenRatioChebyshev { rho: 0.05 },
        budget: AcqBudget::CostLimit {
            max_cost: 360.0,
            max_picks: 40,
            allow_overshoot_first: false,
        },
        enable_kriging_believer: true,
        group_floors: vec![1, 1],
        group_initial_counts: vec![0, 2],
        seed: 99,
    };
    let json = serde_json::to_string(&cfg).unwrap_or_else(|e| unreachable!("{e}"));
    for key in [
        "\"dfNu\"",
        "\"maxRetries\"",
        "\"maxCost\"",
        "\"maxPicks\"",
        "\"allowOvershootFirst\"",
    ] {
        assert!(json.contains(key), "missing camelCase key {key} in {json}");
    }
    for snake in [
        "df_nu",
        "max_retries",
        "max_cost",
        "max_picks",
        "allow_overshoot_first",
    ] {
        assert!(
            !json.contains(snake),
            "unexpected snake_case {snake} in {json}"
        );
    }
    let decoded: UnifiedAcqConfig =
        serde_json::from_str(&json).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(decoded, cfg);
}
