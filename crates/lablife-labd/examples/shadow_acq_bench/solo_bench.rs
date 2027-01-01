//! Solo exploratory shadow benchmark runner:
//! - Suite 1: Conditional Observed-Outcome Replay on Historical Complete Pairs (`solo-bayes-wave65.sqlite`).
//! - Suite 2: Multi-Environment Semi-Synthetic Solo Benchmark across 3 regimes with fixed disjoint holdouts.

use crate::metrics::{
    batch_feature_redundancy, common_horizon_auc, hv_2d, recommended_feasible_hv,
};
use crate::solo_controls::{select_dopt_stage_a, select_dopt_stage_b, select_random_cells};
use crate::solo_data::{
    SemiSyntheticRegime, SoloEnv, SoloPolicy, build_compact_4mode_space,
    load_complete_pairs_from_sqlite, synthesize_solo_env,
};
use crate::solo_report::{SoloRunMetrics, print_solo_table};
use anyhow::{Context, Result, ensure};
use lablife_lab::surrogate::{
    AcqDiagnostics, EvalFidelity, Mulberry32, MultiModeActiveMask, MultiModeBatchConfig,
    MultiModeCellId, MultiModeFactorSpace, MultiModeObservation, MultiModeSurrogateConfig,
    SOLO_FROZEN_OBJECTIVE_SCALES, SparseRow, fit_multi_mode_surrogate_with_options,
    select_multi_mode_batch_masked, select_multi_mode_batch_masked_with_kb,
    select_solo_promote_unified, select_solo_screen_unified,
};
use lablife_labd::solo::tuner_fit::try_canonical_wave6_multi_mode_space;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

const SOLO_REF_SCORE: f64 = 72.0;
const SOLO_REF_APPEAL: f64 = 7.15;
const SCREEN_COST: f64 = 1.0;
const PROMOTE_COST: f64 = 3.0;
const REC_K: usize = 6;
const LIVE_UCB_BETA: f64 = 1.0;
const LIVE_MIN_PAIRS_PER_MODE: usize = 3;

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
    if let Some((dist, kappa, _)) = policy.unified_params() {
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
        return Ok(cells);
    }
    match policy {
        SoloPolicy::CurrentGreedy
        | SoloPolicy::CurrentPlusKbPure
        | SoloPolicy::CurrentGreedyCal
        | SoloPolicy::CurrentPlusKbCal => {
            let bcfg = MultiModeBatchConfig {
                screen_budget,
                promote_budget: 0,
                min_per_mode_screen: 1,
                min_pairs_per_mode: LIVE_MIN_PAIRS_PER_MODE,
                frontier_alpha: 0.65,
                ucb_beta: LIVE_UCB_BETA,
                seed: batch_seed,
            };
            let enable_kb = matches!(
                policy,
                SoloPolicy::CurrentPlusKbPure | SoloPolicy::CurrentPlusKbCal
            );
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
        SoloPolicy::GaussTsKb010Ep
        | SoloPolicy::GaussTsKb020Ep
        | SoloPolicy::GaussTsKb035Ep
        | SoloPolicy::GaussTsKb050Ep
        | SoloPolicy::GaussTsKb075Ep
        | SoloPolicy::GaussTsKb100Ep
        | SoloPolicy::StudentT5Kb010Ep
        | SoloPolicy::StudentT5Kb020Ep
        | SoloPolicy::StudentT5Kb035Ep
        | SoloPolicy::StudentT5Kb050Ep
        | SoloPolicy::StudentT5Kb075Ep
        | SoloPolicy::StudentT5Kb100Ep
        | SoloPolicy::GaussTsKb020Cal
        | SoloPolicy::GaussTsKb035Cal
        | SoloPolicy::GaussTsKb050Cal
        | SoloPolicy::GaussTsKb075Cal
        | SoloPolicy::GaussTsKb100Cal
        | SoloPolicy::StudentT5Kb035Cal
        | SoloPolicy::StudentT5Kb050Cal
        | SoloPolicy::StudentT5Kb075Cal
        | SoloPolicy::StudentT5Kb100Cal => {
            anyhow::bail!("unhandled unified Solo screen policy {policy:?}")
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
    if let Some((dist, kappa, res)) = policy.unified_params() {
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
        return Ok(cells);
    }
    match policy {
        SoloPolicy::CurrentGreedy
        | SoloPolicy::CurrentPlusKbPure
        | SoloPolicy::CurrentGreedyCal
        | SoloPolicy::CurrentPlusKbCal => {
            let bcfg = MultiModeBatchConfig {
                screen_budget: 0,
                promote_budget,
                min_per_mode_screen: 1,
                min_pairs_per_mode: LIVE_MIN_PAIRS_PER_MODE,
                frontier_alpha: 0.65,
                ucb_beta: LIVE_UCB_BETA,
                seed: promo_seed,
            };
            let enable_kb = matches!(
                policy,
                SoloPolicy::CurrentPlusKbPure | SoloPolicy::CurrentPlusKbCal
            );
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
        SoloPolicy::GaussTsKb010Ep
        | SoloPolicy::GaussTsKb020Ep
        | SoloPolicy::GaussTsKb035Ep
        | SoloPolicy::GaussTsKb050Ep
        | SoloPolicy::GaussTsKb075Ep
        | SoloPolicy::GaussTsKb100Ep
        | SoloPolicy::StudentT5Kb010Ep
        | SoloPolicy::StudentT5Kb020Ep
        | SoloPolicy::StudentT5Kb035Ep
        | SoloPolicy::StudentT5Kb050Ep
        | SoloPolicy::StudentT5Kb075Ep
        | SoloPolicy::StudentT5Kb100Ep
        | SoloPolicy::GaussTsKb020Cal
        | SoloPolicy::GaussTsKb035Cal
        | SoloPolicy::GaussTsKb050Cal
        | SoloPolicy::GaussTsKb075Cal
        | SoloPolicy::GaussTsKb100Cal
        | SoloPolicy::StudentT5Kb035Cal
        | SoloPolicy::StudentT5Kb050Cal
        | SoloPolicy::StudentT5Kb075Cal
        | SoloPolicy::StudentT5Kb100Cal => {
            anyhow::bail!("unhandled unified Solo promote policy {policy:?}")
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
    let res_opts = policy.fit_mode().residual_options();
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
    let mut tau_sum = 0.0;
    let mut diag_acc = AcqDiagnostics::default();
    let mut ridge_jit = 0usize;
    let mut ridge_fb = 0usize;

    for b in 0..batches {
        let surr_a = fit_multi_mode_surrogate_with_options(space, &obs, &cfg, res_opts)?;
        let rs_a = surr_a.ridge_cholesky_stats();
        ridge_jit += rs_a.jitter_escalations;
        ridge_fb += rs_a.fallbacks;
        tau_sum += surr_a.score_base_fit().tau2.max(0.0).sqrt();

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

        let surr_b = fit_multi_mode_surrogate_with_options(space, &obs, &cfg, res_opts)?;
        let rs_b = surr_b.ridge_cholesky_stats();
        ridge_jit += rs_b.jitter_escalations;
        ridge_fb += rs_b.fallbacks;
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

        let surr_post = fit_multi_mode_surrogate_with_options(space, &obs, &cfg, res_opts)?;
        let rs_p = surr_post.ridge_cholesky_stats();
        ridge_jit += rs_p.jitter_escalations;
        ridge_fb += rs_p.fallbacks;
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
    ensure!(
        !env.holdout_cells.is_empty(),
        "empty fixed holdout cell set in Solo benchmark"
    );
    let surr_end = fit_multi_mode_surrogate_with_options(space, &obs, &cfg, res_opts)?;
    let rs_e = surr_end.ridge_cholesky_stats();
    ridge_jit += rs_e.jitter_escalations;
    ridge_fb += rs_e.fallbacks;
    let mut sq = 0.0;
    for &c in &env.holdout_cells {
        let p = surr_end.predict_cell(space, c)?;
        sq += (p.score_mean - env.outcomes[&c].true_high_score).powi(2);
    }
    let is_uniform = matches!(policy, SoloPolicy::UniformRandom);
    let is_unified = policy.unified_params().is_some();

    Ok(SoloRunMetrics {
        auc_rec_hv: common_horizon_auc(&rec_curve, start_cost, horizon_end),
        final_rec_hv: rec_curve.last().map_or(0.0, |x| x.1),
        final_disc_hv: hv_2d(&disc_pts, SOLO_REF_SCORE, SOLO_REF_APPEAL),
        holdout_rmse: (sq / (env.holdout_cells.len() as f64)).sqrt(),
        redundancy: if red_cnt > 0 {
            red_sum / (red_cnt as f64)
        } else {
            0.0
        },
        realized_cost: cost - start_cost,
        mean_score_tau: tau_sum / (batches.max(1) as f64),
        batch_latencies_ms,
        ridge_jit_fb: (!is_uniform).then_some((
            ridge_jit + diag_acc.jitter_escalations,
            ridge_fb + diag_acc.cholesky_fallbacks,
        )),
        sample_nonfinite: is_unified.then_some(diag_acc.nonfinite_draws),
    })
}

pub async fn run_solo_suite_1_complete_pairs(db_path: &Path, reps: usize) -> Result<()> {
    ensure!(reps > 0, "--solo-reps must be >= 1");
    let space = try_canonical_wave6_multi_mode_space()?;
    let (pairs, fp) = load_complete_pairs_from_sqlite(db_path, space).await?;
    let mut all_cells: Vec<MultiModeCellId> = pairs.keys().copied().collect();
    all_cells.sort();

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
        "\n[Solo Suite 1] Loaded {} canonical complete pairs from {} (fp={fp:#018x}, full-set observed HV={:.3}; 80/20 fixed holdout split, live β=1.0, min_pairs=3).",
        all_cells.len(),
        db_path.display(),
        oracle_hv
    );

    let mut results: BTreeMap<usize, Vec<SoloRunMetrics>> = BTreeMap::new();
    for (pi, &pol) in SoloPolicy::ALL.iter().enumerate() {
        let runs: Vec<SoloRunMetrics> = (0..reps)
            .into_par_iter()
            .map(|r| run_solo_episode(space, &envs[r], pol, 12, 12, 4, 9000 + r as u64))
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
