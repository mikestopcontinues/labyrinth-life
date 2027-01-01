//! Suite 3: Semi-synthetic Multi cost-budgeted exploratory shadow benchmark with production-
//! faithful `bayes_explorer` comparator, KB-off ablations, D-opt coverage-floor hybrids,
//! deduplicated 200-arm holdout, and honest numerical stability counters.

use crate::metrics::{common_horizon_auc, hv_2d, recommended_feasible_hv};
use crate::multi_data::{
    ArmState, BASE_NOISE_AI, BASE_NOISE_BGG, BASE_NOISE_GATE, MP_REF_AI, MP_REF_BGG, MP_SCALES,
    MultiArmSpec, MultiEnv, MultiPolicy, MultiShadowAdapter, build_multi_env, feature_signature,
    load_probability_sampled_mp_features,
};
use crate::multi_proxy::{
    fill_dopt_budget, pick_prod_faithful_multi, pick_simplified_proxy,
    verify_repeat_measurement_kb_parity,
};
use crate::multi_report::{MultiRunMetrics, print_multi_report};
use anyhow::{Result, ensure};
use lablife_lab::surrogate::{
    AcqBudget, AcqCandidateSpec, AcqDiagnostics, CholeskyStats, Mulberry32, PosteriorAdapter,
    RidgeFit, RidgeOptions, ScalarizationMode, SparseRow, fit_weighted_ridge_sparse_with_options,
    pack_csr_matrix, select_unified_batch,
};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::time::Instant;

const REC_K: usize = 6;
const MP_BATCHES: usize = 12;
const MP_BATCH_COST: f64 = 360.0;

fn fit_multi_surrogates(
    arms: &[MultiArmSpec],
    states: &[ArmState],
    dim: usize,
    main_end: usize,
    stats: &mut CholeskyStats,
) -> (RidgeFit, RidgeFit, RidgeFit, f64, f64) {
    let mut rows: Vec<&SparseRow> = Vec::new();
    let mut y_ai = Vec::new();
    let mut s_ai = Vec::new();
    let mut y_bgg = Vec::new();
    let mut s_bgg = Vec::new();
    let mut y_gate = Vec::new();
    let mut s_gate = Vec::new();
    for (arm, st) in arms.iter().zip(states) {
        if st.n_games == 0 {
            continue;
        }
        let inv_s = 1.0 / (st.n_games as f64).sqrt();
        rows.push(&arm.row);
        y_ai.push(st.mean_ai);
        s_ai.push(BASE_NOISE_AI * inv_s);
        y_bgg.push(st.mean_bgg);
        s_bgg.push(BASE_NOISE_BGG * inv_s);
        y_gate.push(st.mean_gate);
        s_gate.push(BASE_NOISE_GATE * inv_s);
    }
    let csr = pack_csr_matrix(&rows, dim);
    let f_ai = fit_weighted_ridge_sparse_with_options(
        &csr,
        &y_ai,
        &s_ai,
        RidgeOptions::from_prior_sd(6.0),
        main_end,
        stats,
    );
    let f_bgg = fit_weighted_ridge_sparse_with_options(
        &csr,
        &y_bgg,
        &s_bgg,
        RidgeOptions::from_prior_sd(0.16),
        main_end,
        stats,
    );
    let f_gate = fit_weighted_ridge_sparse_with_options(
        &csr,
        &y_gate,
        &s_gate,
        RidgeOptions::from_prior_sd(1.5),
        main_end,
        stats,
    );

    let (mut sab, mut sag, mut saa, mut sbb, mut sgg) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (i, r) in rows.iter().enumerate() {
        let pa: f64 = r
            .idx
            .iter()
            .zip(&r.val)
            .map(|(&c, &v)| v * f_ai.beta[usize::from(c)])
            .sum();
        let pb: f64 = r
            .idx
            .iter()
            .zip(&r.val)
            .map(|(&c, &v)| v * f_bgg.beta[usize::from(c)])
            .sum();
        let pg: f64 = r
            .idx
            .iter()
            .zip(&r.val)
            .map(|(&c, &v)| v * f_gate.beta[usize::from(c)])
            .sum();
        let (ra, rb, rg) = (y_ai[i] - pa, y_bgg[i] - pb, y_gate[i] - pg);
        sab += ra * rb;
        sag += ra * rg;
        saa += ra * ra;
        sbb += rb * rb;
        sgg += rg * rg;
    }
    let shrink = (rows.len() as f64) / ((rows.len() as f64) + 20.0);
    let rho_ab = if saa > 1e-8 && sbb > 1e-8 {
        shrink * (sab / (saa * sbb).sqrt()).clamp(-0.85, 0.85)
    } else {
        0.0
    };
    let rho_ag = if saa > 1e-8 && sgg > 1e-8 {
        shrink * (sag / (saa * sgg).sqrt()).clamp(-0.85, 0.85)
    } else {
        0.0
    };
    (f_ai, f_bgg, f_gate, rho_ab, rho_ag)
}

fn posterior_point_estimates(
    arms: &[MultiArmSpec],
    states: &[ArmState],
    f_ai: &RidgeFit,
    f_bgg: &RidgeFit,
    f_gate: &RidgeFit,
) -> Vec<(usize, f64, f64, bool)> {
    arms.iter()
        .zip(states)
        .enumerate()
        .filter(|&(_, (_, st))| st.n_games > 0)
        .map(|(i, (arm, st))| {
            let mut ra = 0.0;
            let mut rb = 0.0;
            let mut rg = 0.0;
            for (&c, &w) in arm.row.idx.iter().zip(&arm.row.val) {
                let ci = usize::from(c);
                ra += w * f_ai.beta[ci];
                rb += w * f_bgg.beta[ci];
                rg += w * f_gate.beta[ci];
            }
            let nf = st.n_games as f64;
            let ka = f_ai.tau2 / (f_ai.tau2 + (BASE_NOISE_AI * BASE_NOISE_AI) / nf);
            let kb = f_bgg.tau2 / (f_bgg.tau2 + (BASE_NOISE_BGG * BASE_NOISE_BGG) / nf);
            let kg = f_gate.tau2 / (f_gate.tau2 + (BASE_NOISE_GATE * BASE_NOISE_GATE) / nf);
            let ma = (1.0 - ka) * ra + ka * st.mean_ai;
            let mb = (1.0 - kb) * rb + kb * st.mean_bgg;
            let mg = (1.0 - kg) * rg + kg * st.mean_gate;
            (i, ma, mb, mg >= 0.0)
        })
        .collect()
}

fn run_multi_episode(
    env: &MultiEnv,
    dim: usize,
    main_end: usize,
    policy: MultiPolicy,
    batches: usize,
    batch_cost_budget: f64,
    seed: u64,
) -> Result<MultiRunMetrics> {
    let arms = &env.active_arms;
    ensure!(!env.holdout_arms.is_empty(), "empty Multi holdout arms");
    let oracle_truth: Vec<(f64, f64, bool)> = arms
        .iter()
        .map(|a| (a.true_ai, a.true_bgg, a.true_gate >= 0.0))
        .collect();
    let mut states = vec![ArmState::default(); arms.len()];
    let mut total_cost = 0.0;
    for i in 0..16.min(arms.len()) {
        total_cost += states[i].observe_next(&arms[i]);
        total_cost += states[i].observe_next(&arms[i]);
    }
    let start_cost = total_cost;
    let horizon_end = start_cost + (batches as f64) * batch_cost_budget;

    let mut rec_curve = Vec::new();
    let mut batch_latencies_ms = Vec::with_capacity(batches);
    let mut ttts_req = 0usize;
    let mut ttts_fb = 0usize;
    let mut diag_acc = AcqDiagnostics::default();
    let mut ridge_stats = CholeskyStats::default();
    let mut rng = Mulberry32::new((seed as u32).max(1));

    for b in 0..batches {
        let (f_ai, f_bgg, f_gate, rho_ab, rho_ag) =
            fit_multi_surrogates(arms, &states, dim, main_end, &mut ridge_stats);
        if b == 0 {
            let ests = posterior_point_estimates(arms, &states, &f_ai, &f_bgg, &f_gate);
            rec_curve.push((
                total_cost,
                recommended_feasible_hv(
                    &ests,
                    &oracle_truth,
                    REC_K,
                    MP_REF_AI,
                    MP_REF_BGG,
                    MP_SCALES,
                ),
            ));
        }

        let t0 = Instant::now();
        let picks: Vec<usize> = if let Some(spec) = policy.unified_spec() {
            let mut init_diag = AcqDiagnostics::default();
            let mut adapter = MultiShadowAdapter::try_new(
                arms,
                &states,
                &f_ai,
                &f_bgg,
                &f_gate,
                rho_ab,
                rho_ag,
                spec.include_res,
                &mut init_diag,
            )?;
            let cands: Vec<AcqCandidateSpec> = arms
                .iter()
                .zip(&states)
                .map(|(a, st)| {
                    let dn = st.next_delta_games();
                    AcqCandidateSpec {
                        group: a.board_group,
                        cost: dn.map_or(0.0, |n| (n as f64) * a.cost_mult),
                        eligible: dn.is_some(),
                        converged: false,
                    }
                })
                .collect();
            let ts_budget = batch_cost_budget * (1.0 - spec.dopt_floor_share);
            let cfg = AcqBudget::CostLimit {
                max_cost: ts_budget,
                max_picks: adapter.candidate_count(),
                allow_overshoot_first: false,
            };
            let res = select_unified_batch(
                &cands,
                &mut adapter,
                &lablife_lab::surrogate::UnifiedAcqConfig {
                    distribution: spec.dist,
                    kappa: spec.kappa,
                    selector: spec.selector,
                    scalarization: ScalarizationMode::GoldenRatioChebyshev { rho: 0.05 },
                    budget: cfg,
                    enable_kriging_believer: spec.enable_kb,
                    group_floors: Vec::new(),
                    group_initial_counts: Vec::new(),
                    seed: seed.wrapping_mul(131).wrapping_add(b as u64 * 17),
                },
            )?;
            ttts_req += res.diagnostics.ttts_challenger_requests;
            ttts_fb += res.diagnostics.ttts_runner_up_fallbacks;
            diag_acc.jitter_escalations +=
                init_diag.jitter_escalations + res.diagnostics.jitter_escalations;
            diag_acc.cholesky_fallbacks +=
                init_diag.cholesky_fallbacks + res.diagnostics.cholesky_fallbacks;
            diag_acc.nonfinite_draws += res.diagnostics.nonfinite_draws;

            let mut selected = res.selected_indices;
            if spec.dopt_floor_share > 0.0 {
                let mut seen = vec![false; arms.len()];
                for &idx in &selected {
                    seen[idx] = true;
                }
                let mut spent = res.total_cost;
                fill_dopt_budget(
                    arms,
                    &states,
                    f_ai.tau2,
                    dim,
                    &mut adapter.ai_cov,
                    &mut seen,
                    &mut selected,
                    &mut spent,
                    batch_cost_budget,
                );
            }
            selected
        } else {
            match policy {
                MultiPolicy::ProdFaithfulExact => pick_prod_faithful_multi(
                    arms,
                    &states,
                    &f_ai,
                    &f_bgg,
                    &f_gate,
                    rho_ab,
                    rho_ag,
                    batch_cost_budget,
                    seed.wrapping_mul(131).wrapping_add(b as u64 * 17),
                    &mut diag_acc,
                )?,
                MultiPolicy::SimplifiedProxyV3 => pick_simplified_proxy(
                    arms,
                    &states,
                    &f_ai,
                    &f_bgg,
                    &f_gate,
                    dim,
                    batch_cost_budget,
                    &mut rng,
                ),
                MultiPolicy::UniformRandom => {
                    let mut elig: Vec<usize> = (0..arms.len())
                        .filter(|&i| states[i].next_delta_games().is_some())
                        .collect();
                    for i in (1..elig.len()).rev() {
                        let j = (rng.next_f64() * ((i + 1) as f64)).floor() as usize;
                        elig.swap(i, j.min(i));
                    }
                    let mut out = Vec::new();
                    let mut spent = 0.0;
                    for i in elig {
                        let c =
                            (states[i].next_delta_games().unwrap_or(0) as f64) * arms[i].cost_mult;
                        if spent + c > batch_cost_budget + 1e-9 {
                            continue;
                        }
                        out.push(i);
                        spent += c;
                    }
                    out
                }
                MultiPolicy::PureDOpt => {
                    let mut cov = f_ai.cov_beta.clone();
                    let mut seen = vec![false; arms.len()];
                    let mut out = Vec::new();
                    let mut spent = 0.0;
                    fill_dopt_budget(
                        arms,
                        &states,
                        f_ai.tau2,
                        dim,
                        &mut cov,
                        &mut seen,
                        &mut out,
                        &mut spent,
                        batch_cost_budget,
                    );
                    out
                }
                MultiPolicy::GaussTsKb075Ep
                | MultiPolicy::GaussTsKb100Res
                | MultiPolicy::StudentT5TsKb075Ep
                | MultiPolicy::GaussTttsKb075Ep
                | MultiPolicy::GaussTttsKb100Res
                | MultiPolicy::StudentT5TttsKb075Ep
                | MultiPolicy::StudentT5TttsKb100Res
                | MultiPolicy::GaussTsNoKb075Ep
                | MultiPolicy::GaussTttsNoKb100Res
                | MultiPolicy::StudentT5TttsNoKb100Res
                | MultiPolicy::GaussTttsKb100ResDopt20
                | MultiPolicy::GaussTttsKb100ResDopt35
                | MultiPolicy::StudentT5TttsKb100ResDopt20
                | MultiPolicy::StudentT5TttsKb100ResDopt35 => {
                    anyhow::bail!("unhandled unified Multi policy {policy:?}")
                }
            }
        };
        batch_latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

        for idx in picks {
            total_cost += states[idx].observe_next(&arms[idx]);
        }

        let (f_ai2, f_bgg2, f_gate2, _, _) =
            fit_multi_surrogates(arms, &states, dim, main_end, &mut ridge_stats);
        let ests = posterior_point_estimates(arms, &states, &f_ai2, &f_bgg2, &f_gate2);
        rec_curve.push((
            total_cost,
            recommended_feasible_hv(
                &ests,
                &oracle_truth,
                REC_K,
                MP_REF_AI,
                MP_REF_BGG,
                MP_SCALES,
            ),
        ));
    }

    let (f_ai_end, _, _, _, _) =
        fit_multi_surrogates(arms, &states, dim, main_end, &mut ridge_stats);
    let mut sq = 0.0;
    for arm in &env.holdout_arms {
        let pred: f64 = arm
            .row
            .idx
            .iter()
            .zip(&arm.row.val)
            .map(|(&c, &w)| w * f_ai_end.beta[usize::from(c)])
            .sum();
        sq += (pred - arm.true_ai).powi(2);
    }
    let disc_pts: Vec<(f64, f64)> = arms
        .iter()
        .zip(&states)
        .filter(|&(a, st)| st.n_games > 0 && a.true_gate >= 0.0)
        .map(|(a, _)| (a.true_ai, a.true_bgg))
        .collect();
    let max_depth = states.iter().map(|s| s.n_games).max().unwrap_or(0) as f64;
    let unique_measured = states.iter().filter(|s| s.n_games > 0).count();
    let realized_spend = total_cost - start_cost;
    let total_budget = (batches as f64) * batch_cost_budget;
    let is_uniform = matches!(policy, MultiPolicy::UniformRandom);
    let is_sampling =
        policy.unified_spec().is_some() || matches!(policy, MultiPolicy::ProdFaithfulExact);

    Ok(MultiRunMetrics {
        auc_rec_hv: common_horizon_auc(&rec_curve, start_cost, horizon_end),
        final_rec_hv: rec_curve.last().map_or(0.0, |x| x.1),
        final_disc_hv: hv_2d(&disc_pts, MP_REF_AI, MP_REF_BGG),
        holdout_rmse: (sq / (env.holdout_arms.len() as f64)).sqrt(),
        realized_spend,
        unused_budget: (total_budget - realized_spend).max(0.0),
        unique_measured,
        mean_max_depth: max_depth,
        ttts_fallback_rate: if ttts_req > 0 {
            (ttts_fb as f64) / (ttts_req as f64)
        } else {
            0.0
        },
        batch_latencies_ms,
        ridge_jit_fb: (!is_uniform).then_some((
            ridge_stats.jitter_escalations + diag_acc.jitter_escalations,
            ridge_stats.fallbacks + diag_acc.cholesky_fallbacks,
        )),
        sample_nonfinite: is_sampling.then_some(diag_acc.nonfinite_draws),
    })
}

pub async fn run_multi_suite_3(db_path: &Path, envs_per_rho: usize) -> Result<()> {
    ensure!(envs_per_rho > 0, "--mp-envs must be >= 1");
    let pool = load_probability_sampled_mp_features(db_path).await?;
    let mut env_rhos = Vec::new();
    let mut all_envs: Vec<MultiEnv> = Vec::new();
    for (ri, &rho) in [0.0, 0.6, -0.6].iter().enumerate() {
        for e in 0..envs_per_rho {
            let env_id = 80_000 + (ri as u64) * 1000 + e as u64;
            let env = build_multi_env(&pool, env_id, rho);
            let active_sigs: HashSet<_> = env
                .active_arms
                .iter()
                .map(|a| feature_signature(&a.row))
                .collect();
            let overlap = env
                .holdout_arms
                .iter()
                .filter(|h| active_sigs.contains(&feature_signature(&h.row)))
                .count();
            ensure!(
                overlap == 0,
                "Multi holdout shares {overlap} reduced feature vector(s) with active arms!"
            );
            env_rhos.push(rho);
            all_envs.push(env);
        }
    }
    verify_repeat_measurement_kb_parity(&all_envs[0].active_arms, pool.dim)?;
    println!(
        "\n[Multi Suite 3] Deduplicated {} -> {} unique reduced rows; sampled {} (dim={}, main_end={}, fp={:#018x}) from {} (0 holdout feature overlap verified; H5 KB parity < 1e-7).",
        pool.raw_rows,
        pool.unique_rows,
        pool.rows.len(),
        pool.dim,
        pool.main_end,
        pool.fingerprint,
        db_path.display()
    );

    let mut results: BTreeMap<usize, Vec<MultiRunMetrics>> = BTreeMap::new();
    for (pi, &pol) in MultiPolicy::ALL.iter().enumerate() {
        let runs: Vec<MultiRunMetrics> = (0..all_envs.len())
            .into_par_iter()
            .map(|e| {
                run_multi_episode(
                    &all_envs[e],
                    pool.dim,
                    pool.main_end,
                    pol,
                    MP_BATCHES,
                    MP_BATCH_COST,
                    90_000 + e as u64,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        results.insert(pi, runs);
    }

    print_multi_report(&env_rhos, &results);
    Ok(())
}
