//! Solo exploratory shadow benchmark runner & reporting:
//! - Suite 1: Conditional Observed-Outcome Replay on Historical Complete Pairs (`solo-bayes-wave65.sqlite`).
//! - Suite 2: Multi-Environment Semi-Synthetic Solo Benchmark across 3 regimes with fixed disjoint holdouts.

use crate::metrics::{
    PairedSummary, batch_feature_redundancy, common_horizon_auc, hv_2d, pooled_latency_p50_p95,
    recommended_feasible_hv,
};
use crate::solo_controls::{select_dopt_stage_a, select_dopt_stage_b, select_random_cells};
use crate::solo_data::{
    SemiSyntheticRegime, SoloEnv, SoloPolicy, build_compact_4mode_space, build_wave6_space,
    load_complete_pairs_from_sqlite, synthesize_solo_env,
};
use anyhow::{Context, Result, ensure};
use lablife_lab::surrogate::{
    AcqDiagnostics, EvalFidelity, Mulberry32, MultiModeActiveMask, MultiModeBatchConfig,
    MultiModeCellId, MultiModeFactorSpace, MultiModeObservation, MultiModeSurrogateConfig,
    SOLO_FROZEN_OBJECTIVE_SCALES, SparseRow, fit_multi_mode_surrogate,
    select_multi_mode_batch_masked, select_multi_mode_batch_masked_with_kb,
    select_solo_promote_unified, select_solo_screen_unified,
};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

const SOLO_REF_SCORE: f64 = 72.0;
const SOLO_REF_APPEAL: f64 = 7.15;
const SCREEN_COST: f64 = 1.0;
const PROMOTE_COST: f64 = 3.0;
const REC_K: usize = 6;
/// Production Solo defaults (`crates/lablife-solo-train/src/bayes/mod.rs`).
const LIVE_UCB_BETA: f64 = 1.0;
const LIVE_MIN_PAIRS_PER_MODE: usize = 3;

#[derive(Debug, Clone)]
struct SoloRunMetrics {
    auc_rec_hv: f64,
    final_rec_hv: f64,
    final_disc_hv: f64,
    holdout_rmse: f64,
    redundancy: f64,
    realized_cost: f64,
    batch_latencies_ms: Vec<f64>,
    jitter_escalations: usize,
    cholesky_fallbacks: usize,
    nonfinite_draws: usize,
}

#[allow(clippy::too_many_arguments)]
fn pick_solo_screen(
    space: &MultiModeFactorSpace,
    surr_a: &lablife_lab::surrogate::MultiModeSurrogate,
    active_mask: &MultiModeActiveMask,
    elig_a: &[MultiModeCellId],
    policy: SoloPolicy,
    screen_budget: usize,
    batch_seed: u64,
    diag_acc: &mut AcqDiagnostics,
) -> Result<Vec<MultiModeCellId>> {
    match policy {
        SoloPolicy::CurrentGreedy | SoloPolicy::CurrentPlusKbPure => {
            let bcfg = MultiModeBatchConfig {
                screen_budget,
                promote_budget: 0,
                min_per_mode_screen: 1,
                min_pairs_per_mode: LIVE_MIN_PAIRS_PER_MODE,
                frontier_alpha: 0.65,
                ucb_beta: LIVE_UCB_BETA,
                seed: batch_seed,
            };
            let enable_kb = matches!(policy, SoloPolicy::CurrentPlusKbPure);
            let sel = if enable_kb {
                select_multi_mode_batch_masked_with_kb(
                    space,
                    surr_a,
                    &bcfg,
                    Some(active_mask),
                    true,
                )?
            } else {
                select_multi_mode_batch_masked(space, surr_a, &bcfg, Some(active_mask))?
            };
            Ok(sel.screen_cells)
        }
        SoloPolicy::UniformRandom => Ok(select_random_cells(
            elig_a,
            screen_budget,
            1,
            &vec![0; space.mode_count()],
            batch_seed,
        )),
        SoloPolicy::PureDOpt => select_dopt_stage_a(space, surr_a, elig_a, screen_budget, 1),
        SoloPolicy::GaussTsKb050Ep
        | SoloPolicy::GaussTsKb075Ep
        | SoloPolicy::GaussTsKb100Ep
        | SoloPolicy::GaussTsKb100Res
        | SoloPolicy::StudentT5Kb050Ep
        | SoloPolicy::StudentT5Kb075Ep
        | SoloPolicy::StudentT5Kb100Ep
        | SoloPolicy::StudentT5Kb100Res => {
            let (dist, kappa, _) = policy
                .unified_params()
                .context("unified params for Solo screen")?;
            let (cells, d) = select_solo_screen_unified(
                space,
                surr_a,
                Some(active_mask),
                screen_budget,
                1,
                dist,
                kappa,
                true,
                batch_seed,
            )?;
            diag_acc.jitter_escalations += d.jitter_escalations;
            diag_acc.cholesky_fallbacks += d.cholesky_fallbacks;
            diag_acc.nonfinite_draws += d.nonfinite_draws;
            Ok(cells)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pick_solo_promote(
    space: &MultiModeFactorSpace,
    surr_b: &lablife_lab::surrogate::MultiModeSurrogate,
    active_mask: &MultiModeActiveMask,
    elig_b: &[MultiModeCellId],
    pair_counts: &[usize],
    policy: SoloPolicy,
    promote_budget: usize,
    promo_seed: u64,
    diag_acc: &mut AcqDiagnostics,
) -> Result<Vec<MultiModeCellId>> {
    match policy {
        SoloPolicy::CurrentGreedy | SoloPolicy::CurrentPlusKbPure => {
            let bcfg = MultiModeBatchConfig {
                screen_budget: 0,
                promote_budget,
                min_per_mode_screen: 1,
                min_pairs_per_mode: LIVE_MIN_PAIRS_PER_MODE,
                frontier_alpha: 0.65,
                ucb_beta: LIVE_UCB_BETA,
                seed: promo_seed,
            };
            let enable_kb = matches!(policy, SoloPolicy::CurrentPlusKbPure);
            let sel = if enable_kb {
                select_multi_mode_batch_masked_with_kb(
                    space,
                    surr_b,
                    &bcfg,
                    Some(active_mask),
                    true,
                )?
            } else {
                select_multi_mode_batch_masked(space, surr_b, &bcfg, Some(active_mask))?
            };
            Ok(sel.promote_cells)
        }
        SoloPolicy::UniformRandom => Ok(select_random_cells(
            elig_b,
            promote_budget,
            LIVE_MIN_PAIRS_PER_MODE,
            pair_counts,
            promo_seed,
        )),
        SoloPolicy::PureDOpt => Ok(select_dopt_stage_b(
            space,
            surr_b,
            elig_b,
            promote_budget,
            LIVE_MIN_PAIRS_PER_MODE,
            pair_counts,
        )),
        SoloPolicy::GaussTsKb050Ep
        | SoloPolicy::GaussTsKb075Ep
        | SoloPolicy::GaussTsKb100Ep
        | SoloPolicy::GaussTsKb100Res
        | SoloPolicy::StudentT5Kb050Ep
        | SoloPolicy::StudentT5Kb075Ep
        | SoloPolicy::StudentT5Kb100Ep
        | SoloPolicy::StudentT5Kb100Res => {
            let (dist, kappa, res) = policy
                .unified_params()
                .context("unified params for Solo promote")?;
            let (cells, d) = select_solo_promote_unified(
                space,
                surr_b,
                Some(active_mask),
                promote_budget,
                LIVE_MIN_PAIRS_PER_MODE,
                dist,
                kappa,
                true,
                res,
                promo_seed,
            )?;
            diag_acc.jitter_escalations += d.jitter_escalations;
            diag_acc.cholesky_fallbacks += d.cholesky_fallbacks;
            diag_acc.nonfinite_draws += d.nonfinite_draws;
            Ok(cells)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_solo_episode(
    space: &MultiModeFactorSpace,
    env: &SoloEnv,
    policy: SoloPolicy,
    batches: usize,
    screen_budget: usize,
    promote_budget: usize,
    seed: u64,
) -> Result<SoloRunMetrics> {
    let cfg = MultiModeSurrogateConfig::default();
    let active_set: HashSet<MultiModeCellId> = env.active_cells.iter().copied().collect();
    let cell_to_idx: HashMap<MultiModeCellId, usize> = env
        .active_cells
        .iter()
        .enumerate()
        .map(|(i, &c)| (c, i))
        .collect();
    let oracle_truth: Vec<(f64, f64, bool)> = env
        .active_cells
        .iter()
        .map(|c| {
            let o = env.outcomes[c];
            (o.true_high_score, o.true_high_appeal, true)
        })
        .collect();
    let encoded_rows: Vec<SparseRow> = env
        .active_cells
        .iter()
        .map(|&c| space.encode_cell(c))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let active_mask = MultiModeActiveMask::from_cell_set(space, &active_set);

    let mut obs: Vec<MultiModeObservation> = Vec::new();
    let mut screened_set: HashSet<MultiModeCellId> = HashSet::new();
    let mut high_set: HashSet<MultiModeCellId> = HashSet::new();
    let mut cost = 0.0;
    for &a in &env.anchors {
        let o = env
            .outcomes
            .get(&a)
            .copied()
            .context("missing anchor outcome")?;
        obs.push(MultiModeObservation {
            cell: a,
            fidelity: EvalFidelity::Screen,
            score: o.screen_score,
            score_se: o.screen_se,
            appeal: o.screen_appeal,
            appeal_se: o.screen_appeal_se,
        });
        obs.push(MultiModeObservation {
            cell: a,
            fidelity: EvalFidelity::High,
            score: o.high_score,
            score_se: o.high_se,
            appeal: o.high_appeal,
            appeal_se: o.high_appeal_se,
        });
        screened_set.insert(a);
        high_set.insert(a);
        cost += SCREEN_COST + PROMOTE_COST;
    }

    let start_cost = cost;
    let horizon_end = start_cost
        + (batches as f64)
            * (screen_budget as f64 * SCREEN_COST + promote_budget as f64 * PROMOTE_COST);
    let mut rec_curve = Vec::new();
    let mut batch_latencies_ms = Vec::with_capacity(batches);
    let mut red_sum = 0.0;
    let mut red_cnt = 0usize;
    let mut diag_acc = AcqDiagnostics::default();

    for b in 0..batches {
        let surr_a = fit_multi_mode_surrogate(space, &obs, &cfg)?;
        if b == 0 {
            let ests: Vec<(usize, f64, f64, bool)> = high_set
                .iter()
                .map(|&c| {
                    let p = surr_a.predict_cell(space, c)?;
                    Ok((cell_to_idx[&c], p.score_mean, p.appeal_mean, true))
                })
                .collect::<Result<Vec<_>>>()?;
            rec_curve.push((
                cost,
                recommended_feasible_hv(
                    &ests,
                    &oracle_truth,
                    REC_K,
                    SOLO_REF_SCORE,
                    SOLO_REF_APPEAL,
                    SOLO_FROZEN_OBJECTIVE_SCALES,
                ),
            ));
        }

        let t0 = Instant::now();
        let elig_a: Vec<MultiModeCellId> = env
            .active_cells
            .iter()
            .copied()
            .filter(|c| !screened_set.contains(c) && !high_set.contains(c))
            .collect();
        let batch_seed = seed.wrapping_mul(131).wrapping_add(b as u64 * 17);
        let screen_picks = pick_solo_screen(
            space,
            &surr_a,
            &active_mask,
            &elig_a,
            policy,
            screen_budget,
            batch_seed,
            &mut diag_acc,
        )?;
        if screen_picks.len() >= 2 {
            let pick_rows: Vec<&SparseRow> = screen_picks
                .iter()
                .filter_map(|c| cell_to_idx.get(c).map(|&i| &encoded_rows[i]))
                .collect();
            red_sum += batch_feature_redundancy(&pick_rows);
            red_cnt += 1;
        }
        for c in screen_picks {
            let o = env.outcomes[&c];
            obs.push(MultiModeObservation {
                cell: c,
                fidelity: EvalFidelity::Screen,
                score: o.screen_score,
                score_se: o.screen_se,
                appeal: o.screen_appeal,
                appeal_se: o.screen_appeal_se,
            });
            screened_set.insert(c);
            cost += SCREEN_COST;
        }

        let surr_b = fit_multi_mode_surrogate(space, &obs, &cfg)?;
        let elig_b: Vec<MultiModeCellId> = env
            .active_cells
            .iter()
            .copied()
            .filter(|c| screened_set.contains(c) && !high_set.contains(c))
            .collect();
        let pair_counts: Vec<usize> = (0..space.mode_count())
            .map(|m| surr_b.pair_count(m))
            .collect();
        let promote_picks = pick_solo_promote(
            space,
            &surr_b,
            &active_mask,
            &elig_b,
            &pair_counts,
            policy,
            promote_budget,
            batch_seed.wrapping_add(1),
            &mut diag_acc,
        )?;
        batch_latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

        for c in promote_picks {
            let o = env.outcomes[&c];
            obs.push(MultiModeObservation {
                cell: c,
                fidelity: EvalFidelity::High,
                score: o.high_score,
                score_se: o.high_se,
                appeal: o.high_appeal,
                appeal_se: o.high_appeal_se,
            });
            high_set.insert(c);
            cost += PROMOTE_COST;
        }

        let surr_post = fit_multi_mode_surrogate(space, &obs, &cfg)?;
        let ests: Vec<(usize, f64, f64, bool)> = high_set
            .iter()
            .map(|&c| {
                let p = surr_post.predict_cell(space, c)?;
                Ok((cell_to_idx[&c], p.score_mean, p.appeal_mean, true))
            })
            .collect::<Result<Vec<_>>>()?;
        rec_curve.push((
            cost,
            recommended_feasible_hv(
                &ests,
                &oracle_truth,
                REC_K,
                SOLO_REF_SCORE,
                SOLO_REF_APPEAL,
                SOLO_FROZEN_OBJECTIVE_SCALES,
            ),
        ));
    }

    let disc_pts: Vec<(f64, f64)> = high_set
        .iter()
        .map(|c| {
            (
                env.outcomes[c].true_high_score,
                env.outcomes[c].true_high_appeal,
            )
        })
        .collect();
    // M7: fixed disjoint holdout cells (never observed by any policy).
    ensure!(
        !env.holdout_cells.is_empty(),
        "empty fixed holdout cell set in Solo benchmark"
    );
    let surr_end = fit_multi_mode_surrogate(space, &obs, &cfg)?;
    let mut sq = 0.0;
    for &c in &env.holdout_cells {
        let p = surr_end.predict_cell(space, c)?;
        sq += (p.score_mean - env.outcomes[&c].true_high_score).powi(2);
    }
    let holdout_rmse = (sq / (env.holdout_cells.len() as f64)).sqrt();

    Ok(SoloRunMetrics {
        auc_rec_hv: common_horizon_auc(&rec_curve, start_cost, horizon_end),
        final_rec_hv: rec_curve.last().map_or(0.0, |x| x.1),
        final_disc_hv: hv_2d(&disc_pts, SOLO_REF_SCORE, SOLO_REF_APPEAL),
        holdout_rmse,
        redundancy: if red_cnt > 0 {
            red_sum / (red_cnt as f64)
        } else {
            0.0
        },
        realized_cost: cost - start_cost,
        batch_latencies_ms,
        jitter_escalations: diag_acc.jitter_escalations,
        cholesky_fallbacks: diag_acc.cholesky_fallbacks,
        nonfinite_draws: diag_acc.nonfinite_draws,
    })
}

fn print_solo_table(title: &str, per_policy: &BTreeMap<usize, Vec<SoloRunMetrics>>) {
    println!("\n## {title}\n");
    println!(
        "| Policy | AUC Rec HV | Δ vs Current (95% t-CI) | Final Rec HV | Final Disc HV | Fixed Holdout RMSE | Redund. | Spend | Pooled p50/p95 ms | Jit/FB/NF |"
    );
    println!("| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
    let base = &per_policy[&0];
    for (pi, &pol) in SoloPolicy::ALL.iter().enumerate() {
        let runs = &per_policy[&pi];
        let auc =
            PairedSummary::from_samples(&runs.iter().map(|r| r.auc_rec_hv).collect::<Vec<_>>());
        let rec =
            PairedSummary::from_samples(&runs.iter().map(|r| r.final_rec_hv).collect::<Vec<_>>());
        let disc =
            PairedSummary::from_samples(&runs.iter().map(|r| r.final_disc_hv).collect::<Vec<_>>());
        let rmse =
            PairedSummary::from_samples(&runs.iter().map(|r| r.holdout_rmse).collect::<Vec<_>>());
        let red =
            PairedSummary::from_samples(&runs.iter().map(|r| r.redundancy).collect::<Vec<_>>());
        let spend = runs.iter().map(|r| r.realized_cost).sum::<f64>() / (runs.len().max(1) as f64);
        let pooled_ms: Vec<f64> = runs
            .iter()
            .flat_map(|r| r.batch_latencies_ms.iter().copied())
            .collect();
        let (p50, p95) = pooled_latency_p50_p95(&pooled_ms);
        let jit: usize = runs.iter().map(|r| r.jitter_escalations).sum();
        let fb: usize = runs.iter().map(|r| r.cholesky_fallbacks).sum();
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
            "| {} | {:.3} | {} | {:.3} | {:.3} | {:.2} | {:.3} | {:.0} | {:.1}/{:.1} | {}/{}/{} |",
            pol.name(),
            auc.mean,
            diff_str,
            rec.mean,
            disc.mean,
            rmse.mean,
            red.mean,
            spend,
            p50,
            p95,
            jit,
            fb,
            nf
        );
    }
    // Direct matched-kappa Student-t5 vs Gaussian paired contrasts.
    let pairs = [
        ("κ=0.50 ep", 8usize, 4usize),
        ("κ=0.75 ep", 9usize, 5usize),
        ("κ=1.00 ep", 10usize, 6usize),
        ("κ=1.00 +res", 11usize, 7usize),
    ];
    let mut parts = Vec::new();
    for (lbl, ti, gi) in pairs {
        let ds: Vec<f64> = per_policy[&ti]
            .iter()
            .zip(&per_policy[&gi])
            .map(|(t, g)| t.auc_rec_hv - g.auc_rec_hv)
            .collect();
        let s = PairedSummary::from_samples(&ds);
        parts.push(format!("{lbl}: {:+.3} ± {:.3}", s.mean, s.ci95));
    }
    println!(
        "\n_Direct paired Student-t5 − Gaussian AUC (95% t-CI):_ {}",
        parts.join(" | ")
    );
}

pub async fn run_solo_suite_1_complete_pairs(db_path: &Path, reps: usize) -> Result<()> {
    ensure!(reps > 0, "--solo-reps must be >= 1");
    let space = build_wave6_space()?;
    let (pairs, fp) = load_complete_pairs_from_sqlite(db_path, &space).await?;
    let mut all_cells: Vec<MultiModeCellId> = pairs.keys().copied().collect();
    all_cells.sort();

    // Reserve fixed stratified 20% disjoint holdout per replicate, keeping 80% as active pool.
    let by_mode: Vec<Vec<MultiModeCellId>> = (0..space.mode_count())
        .map(|m| {
            all_cells
                .iter()
                .copied()
                .filter(|c| c.mode_idx == m)
                .collect()
        })
        .collect();
    let envs: Vec<SoloEnv> = (0..reps)
        .map(|r| {
            let mut rng = Mulberry32::new(7001 + (r as u32) * 97);
            let mut active_cells = Vec::new();
            let mut holdout_cells = Vec::new();
            let mut anchors = Vec::new();
            for mc in &by_mode {
                if mc.is_empty() {
                    continue;
                }
                let mut shuffled = mc.clone();
                let last = shuffled.len() - 1;
                for i in 0..shuffled.len() {
                    let j = i + (rng.next_f64() * ((shuffled.len() - i) as f64)).floor() as usize;
                    shuffled.swap(i, j.min(last));
                }
                let n_hold = (shuffled.len() / 5).min(shuffled.len().saturating_sub(1));
                holdout_cells.extend_from_slice(&shuffled[..n_hold]);
                let act = &shuffled[n_hold..];
                active_cells.extend_from_slice(act);
                for &a in act.iter().take(2) {
                    anchors.push(a);
                }
            }
            SoloEnv {
                active_cells,
                holdout_cells,
                outcomes: pairs.clone(),
                anchors,
            }
        })
        .collect();
    ensure!(
        !envs[0].active_cells.is_empty() && !envs[0].holdout_cells.is_empty(),
        "Solo Suite 1 requires non-empty active and holdout pools"
    );
    let oracle_hv = hv_2d(
        &all_cells
            .iter()
            .map(|c| (pairs[c].true_high_score, pairs[c].true_high_appeal))
            .collect::<Vec<_>>(),
        SOLO_REF_SCORE,
        SOLO_REF_APPEAL,
    );
    println!(
        "\n[Solo Suite 1] Loaded {} canonical complete pairs from {} (fp={fp:#018x}, full-set observed HV={:.3}; conditional observed-outcome replay, 80/20 fixed holdout split, live β=1.0, min_pairs=3).",
        all_cells.len(),
        db_path.display(),
        oracle_hv
    );

    let mut results: BTreeMap<usize, Vec<SoloRunMetrics>> = BTreeMap::new();
    for (pi, &pol) in SoloPolicy::ALL.iter().enumerate() {
        let runs: Vec<SoloRunMetrics> = (0..reps)
            .into_par_iter()
            .map(|r| run_solo_episode(&space, &envs[r], pol, 12, 12, 4, 9000 + r as u64))
            .collect::<Result<Vec<_>>>()?;
        results.insert(pi, runs);
    }
    print_solo_table(
        &format!(
            "Solo Suite 1: Conditional Observed-Outcome Replay on Historical Complete Pairs (N={}, {} paired splits, 12x(12S+4H))",
            all_cells.len(),
            reps
        ),
        &results,
    );
    Ok(())
}

pub fn run_solo_suite_2_multi_env(envs_per_regime: usize) -> Result<()> {
    ensure!(envs_per_regime > 0, "--solo-envs must be >= 1");
    let space = build_compact_4mode_space()?;
    for regime in [
        SemiSyntheticRegime::LinearGaussian,
        SemiSyntheticRegime::RareInteraction,
        SemiSyntheticRegime::OutlierShockOmitted,
    ] {
        let envs: Vec<SoloEnv> = (0..envs_per_regime)
            .map(|e| {
                let env_id = 30_000 + (regime as u64) * 1000 + e as u64;
                synthesize_solo_env(&space, env_id, regime)
            })
            .collect::<Result<Vec<_>>>()?;

        let mut results: BTreeMap<usize, Vec<SoloRunMetrics>> = BTreeMap::new();
        for (pi, &pol) in SoloPolicy::ALL.iter().enumerate() {
            let runs: Vec<SoloRunMetrics> = (0..envs_per_regime)
                .into_par_iter()
                .map(|e| run_solo_episode(&space, &envs[e], pol, 10, 10, 4, 50_000 + e as u64))
                .collect::<Result<Vec<_>>>()?;
            results.insert(pi, runs);
        }
        print_solo_table(
            &format!(
                "Solo Suite 2 ({} envs, {} active / {} fixed holdout): {}",
                envs_per_regime,
                envs[0].active_cells.len(),
                envs[0].holdout_cells.len(),
                regime.label()
            ),
            &results,
        );
    }
    Ok(())
}
