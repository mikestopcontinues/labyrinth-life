//! Suite 3: Semi-synthetic Multi cost-budgeted exploratory shadow benchmark with equal action
//! spaces (`3 -> 96` depth ladder, identical strict budget, uncapped picks), exact repeat-measurement
//! precision KB (`dw = w(n+d) - w(n)`), common-horizon AUC, and fixed 200-arm disjoint holdout RMSE.

use crate::metrics::{
    PairedSummary, common_horizon_auc, hv_2d, pooled_latency_p50_p95, recommended_feasible_hv,
};
use crate::multi_data::{
    ArmState, BASE_NOISE_AI, BASE_NOISE_BGG, BASE_NOISE_GATE, MP_REF_AI, MP_REF_BGG, MP_SCALES,
    MultiArmSpec, MultiEnv, MultiPolicy, MultiShadowAdapter, build_multi_env,
    incremental_precision, load_probability_sampled_mp_features,
};
use crate::multi_proxy::{pick_simplified_proxy, verify_repeat_measurement_kb_parity};
use anyhow::{Context, Result, ensure};
use lablife_lab::surrogate::{
    AcqBudget, AcqCandidateSpec, AcqDiagnostics, Mulberry32, PosteriorAdapter, RidgeFit,
    ScalarizationMode, SparseRow, UnifiedAcqConfig, fit_weighted_ridge_sparse, pack_csr_matrix,
    quad_form_sparse, select_unified_batch, sherman_morrison_update,
};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

const REC_K: usize = 6;
const MP_BATCHES: usize = 12;
const MP_BATCH_COST: f64 = 360.0;

#[derive(Debug, Clone)]
struct MultiRunMetrics {
    auc_rec_hv: f64,
    final_rec_hv: f64,
    final_disc_hv: f64,
    holdout_rmse: f64,
    realized_spend: f64,
    unused_budget: f64,
    unique_measured: usize,
    mean_max_depth: f64,
    ttts_fallback_rate: f64,
    batch_latencies_ms: Vec<f64>,
    jitter_escalations: usize,
    cholesky_fallbacks: usize,
    nonfinite_draws: usize,
}

fn fit_multi_surrogates(
    arms: &[MultiArmSpec],
    states: &[ArmState],
    dim: usize,
    main_end: usize,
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
    let f_ai = fit_weighted_ridge_sparse(&csr, &y_ai, &s_ai, 6.0, main_end);
    let f_bgg = fit_weighted_ridge_sparse(&csr, &y_bgg, &s_bgg, 0.16, main_end);
    let f_gate = fit_weighted_ridge_sparse(&csr, &y_gate, &s_gate, 1.5, main_end);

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
    let mut rng = Mulberry32::new((seed as u32).max(1));

    for b in 0..batches {
        let (f_ai, f_bgg, f_gate, rho_ab, rho_ag) =
            fit_multi_surrogates(arms, &states, dim, main_end);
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
        let picks: Vec<usize> = match policy {
            MultiPolicy::SimplifiedProxyExpRaceDOpt => pick_simplified_proxy(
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
                    let c = (states[i].next_delta_games().unwrap_or(0) as f64) * arms[i].cost_mult;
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
                let sig2 = BASE_NOISE_AI * BASE_NOISE_AI;
                while spent < batch_cost_budget {
                    let mut best: Option<(f64, usize, f64, usize)> = None;
                    for (i, arm) in arms.iter().enumerate() {
                        if seen[i] {
                            continue;
                        }
                        let Some(dn) = states[i].next_delta_games() else {
                            continue;
                        };
                        let cost = (dn as f64) * arm.cost_mult;
                        if spent + cost > batch_cost_budget + 1e-9 {
                            continue;
                        }
                        let dw = incremental_precision(
                            states[i].n_games,
                            states[i].n_games + dn,
                            f_ai.tau2,
                            sig2,
                        );
                        let qf = quad_form_sparse(&cov, &arm.row, dim);
                        let info_per_cost = (0.5 * (1.0 + dw * qf).ln()) / cost.max(1.0);
                        if best.is_none_or(|x| info_per_cost > x.0) {
                            best = Some((info_per_cost, i, cost, dn));
                        }
                    }
                    let Some((_, idx, cost, dn)) = best else {
                        break;
                    };
                    seen[idx] = true;
                    out.push(idx);
                    spent += cost;
                    let dw = incremental_precision(
                        states[idx].n_games,
                        states[idx].n_games + dn,
                        f_ai.tau2,
                        sig2,
                    );
                    if dw > 1e-12 {
                        sherman_morrison_update(&mut cov, &arms[idx].row, dim, 1.0 / dw);
                    }
                }
                out
            }
            MultiPolicy::GaussTsKb075Ep
            | MultiPolicy::GaussTsKb100Res
            | MultiPolicy::StudentT5TsKb075Ep
            | MultiPolicy::GaussTttsKb075Ep
            | MultiPolicy::GaussTttsKb100Res
            | MultiPolicy::StudentT5TttsKb075Ep
            | MultiPolicy::StudentT5TttsKb100Ep
            | MultiPolicy::StudentT5TttsKb100Res
            | MultiPolicy::StudentT5TttsKb115Res => {
                let (dist, kappa, selector, include_res) = policy
                    .unified_params()
                    .context("unified params for Multi")?;
                let mut init_diag = AcqDiagnostics::default();
                let mut adapter = MultiShadowAdapter::try_new(
                    arms,
                    &states,
                    &f_ai,
                    &f_bgg,
                    &f_gate,
                    rho_ab,
                    rho_ag,
                    include_res,
                    &mut init_diag,
                )?;
                // H3: identical 3->96 depth ladder (`converged: false`) & uncapped picks (`arms.len()`).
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
                let cfg = UnifiedAcqConfig {
                    distribution: dist,
                    kappa,
                    selector,
                    scalarization: ScalarizationMode::GoldenRatioChebyshev { rho: 0.05 },
                    budget: AcqBudget::CostLimit {
                        max_cost: batch_cost_budget,
                        max_picks: adapter.candidate_count(),
                        allow_overshoot_first: false,
                    },
                    enable_kriging_believer: true,
                    group_floors: Vec::new(),
                    group_initial_counts: Vec::new(),
                    seed: seed.wrapping_mul(131).wrapping_add(b as u64 * 17),
                };
                let res = select_unified_batch(&cands, &mut adapter, &cfg)?;
                ttts_req += res.diagnostics.ttts_challenger_requests;
                ttts_fb += res.diagnostics.ttts_runner_up_fallbacks;
                diag_acc.jitter_escalations +=
                    init_diag.jitter_escalations + res.diagnostics.jitter_escalations;
                diag_acc.cholesky_fallbacks +=
                    init_diag.cholesky_fallbacks + res.diagnostics.cholesky_fallbacks;
                diag_acc.nonfinite_draws += res.diagnostics.nonfinite_draws;
                res.selected_indices
            }
        };
        batch_latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

        for idx in picks {
            total_cost += states[idx].observe_next(&arms[idx]);
        }

        let (f_ai2, f_bgg2, f_gate2, _, _) = fit_multi_surrogates(arms, &states, dim, main_end);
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

    let (f_ai_end, _, _, _, _) = fit_multi_surrogates(arms, &states, dim, main_end);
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
        jitter_escalations: diag_acc.jitter_escalations,
        cholesky_fallbacks: diag_acc.cholesky_fallbacks,
        nonfinite_draws: diag_acc.nonfinite_draws,
    })
}

pub async fn run_multi_suite_3(db_path: &Path, envs_per_rho: usize) -> Result<()> {
    ensure!(envs_per_rho > 0, "--mp-envs must be >= 1");
    let pool = load_probability_sampled_mp_features(db_path).await?;
    let mut all_envs: Vec<(f64, MultiEnv)> = Vec::new();
    for (ri, &rho) in [0.0, 0.6, -0.6].iter().enumerate() {
        for e in 0..envs_per_rho {
            let env_id = 80_000 + (ri as u64) * 1000 + e as u64;
            all_envs.push((rho, build_multi_env(&pool, env_id, rho)));
        }
    }
    verify_repeat_measurement_kb_parity(&all_envs[0].1.active_arms, pool.dim)?;
    println!(
        "\n[Multi Suite 3] Probability-sampled {} real feature rows (dim={}, main_end={}, fp={:#018x}) from {} (exact repeat-measurement KB parity verified < 1e-7; identical 3->96 depth ladder & strict 360-cost budget).",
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
                    &all_envs[e].1,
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

    println!(
        "\n## Multi Suite 3: Semi-Synthetic Cost-Budgeted Replay ({} envs across ρ ∈ {{0, +0.6, −0.6}}, equal 3→96 ladder, 12 × 360 eff-games, 200 fixed holdout)\n",
        all_envs.len()
    );
    println!(
        "| Policy | AUC Rec HV | Δ vs Proxy (95% t-CI) | Final Rec HV | Final Disc HV | Holdout RMSE | Spend (Unused) | Unique | MaxD | TTTS FB% | Pooled p50/p95 ms | Jit/FB/NF |"
    );
    println!(
        "| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    );
    let base = &results[&0];
    for (pi, &pol) in MultiPolicy::ALL.iter().enumerate() {
        let runs = &results[&pi];
        let auc =
            PairedSummary::from_samples(&runs.iter().map(|r| r.auc_rec_hv).collect::<Vec<_>>());
        let rec =
            PairedSummary::from_samples(&runs.iter().map(|r| r.final_rec_hv).collect::<Vec<_>>());
        let disc =
            PairedSummary::from_samples(&runs.iter().map(|r| r.final_disc_hv).collect::<Vec<_>>());
        let rmse =
            PairedSummary::from_samples(&runs.iter().map(|r| r.holdout_rmse).collect::<Vec<_>>());
        let sp = runs.iter().map(|r| r.realized_spend).sum::<f64>() / (runs.len().max(1) as f64);
        let un = runs.iter().map(|r| r.unused_budget).sum::<f64>() / (runs.len().max(1) as f64);
        let uq =
            runs.iter().map(|r| r.unique_measured as f64).sum::<f64>() / (runs.len().max(1) as f64);
        let md = runs.iter().map(|r| r.mean_max_depth).sum::<f64>() / (runs.len().max(1) as f64);
        let fb_pct = 100.0
            * (runs.iter().map(|r| r.ttts_fallback_rate).sum::<f64>() / (runs.len().max(1) as f64));
        let pooled_ms: Vec<f64> = runs
            .iter()
            .flat_map(|r| r.batch_latencies_ms.iter().copied())
            .collect();
        let (p50, p95) = pooled_latency_p50_p95(&pooled_ms);
        let jit: usize = runs.iter().map(|r| r.jitter_escalations).sum();
        let cfb: usize = runs.iter().map(|r| r.cholesky_fallbacks).sum();
        let nf: usize = runs.iter().map(|r| r.nonfinite_draws).sum();
        let diffs: Vec<f64> = runs
            .iter()
            .zip(base)
            .map(|(a, b)| a.auc_rec_hv - b.auc_rec_hv)
            .collect();
        let d_sum = PairedSummary::from_samples(&diffs);
        let diff_str = if pi == 0 {
            "—".to_owned()
        } else {
            format!("{:+.3} ± {:.3}", d_sum.mean, d_sum.ci95)
        };
        println!(
            "| {} | {:.3} | {} | {:.3} | {:.3} | {:.2} | {:.0} ({:.0}) | {:.0} | {:.0} | {:.1}% | {:.1}/{:.1} | {}/{}/{} |",
            pol.name(),
            auc.mean,
            diff_str,
            rec.mean,
            disc.mean,
            rmse.mean,
            sp,
            un,
            uq,
            md,
            fb_pct,
            p50,
            p95,
            jit,
            cfb,
            nf
        );
    }

    println!("\n### Multi Suite 3 Stratified by Objective Correlation ρ (AUC Rec HV Δ vs Proxy)\n");
    println!("| Policy | ρ = 0.0 | ρ = +0.6 | ρ = −0.6 |");
    println!("| :--- | ---: | ---: | ---: |");
    for (pi, &pol) in MultiPolicy::ALL.iter().enumerate() {
        if pi == 0 {
            continue;
        }
        let runs = &results[&pi];
        let rho_cell = |target_rho: f64| -> String {
            let ds: Vec<f64> = runs
                .iter()
                .zip(base)
                .enumerate()
                .filter(|&(idx, _)| (all_envs[idx].0 - target_rho).abs() < 1e-6)
                .map(|(_, (a, b))| a.auc_rec_hv - b.auc_rec_hv)
                .collect();
            let s = PairedSummary::from_samples(&ds);
            format!("{:+.3} ± {:.3}", s.mean, s.ci95)
        };
        println!(
            "| {} | {} | {} | {} |",
            pol.name(),
            rho_cell(0.0),
            rho_cell(0.6),
            rho_cell(-0.6)
        );
    }

    // Direct matched-kappa Student-t5 vs Gaussian paired contrasts for Multi Suite 3.
    let pairs = [
        ("TS κ=0.75 ep", 5usize, 3usize),
        ("TTTS κ=0.75 ep", 8usize, 6usize),
        ("TTTS κ=1.00 +res", 10usize, 7usize),
    ];
    let mut parts = Vec::new();
    for (lbl, ti, gi) in pairs {
        let ds: Vec<f64> = results[&ti]
            .iter()
            .zip(&results[&gi])
            .map(|(t, g)| t.auc_rec_hv - g.auc_rec_hv)
            .collect();
        let s = PairedSummary::from_samples(&ds);
        parts.push(format!("{lbl}: {:+.3} ± {:.3}", s.mean, s.ci95));
    }
    println!(
        "\n_Direct paired Student-t5 − Gaussian AUC (95% t-CI):_ {}",
        parts.join(" | ")
    );
    Ok(())
}
