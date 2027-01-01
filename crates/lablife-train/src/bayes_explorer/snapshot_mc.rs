use super::types::{
    PosteriorCell, RulesetTargetOpt, SnapshotCtx, stage3_mc_seed, to_telemetry_slice,
};
use crate::bayes_worker::CellOutput;
use crate::explorer_publish::cell_match_counts;
use lablife_audience::PlayerCountTelemetrySlice;
use lablife_lab::surrogate::{
    FeaturePlanSpec, GridConfig, HierarchicalRidgeResult, METRIC_BASE_PRIOR_SD, METRIC_BOUNDS,
    METRIC_NAMES, NUM_METRICS, NormalSampler, PLAYERS, PRIMARY_PLAYERS, SparseRow, cholesky_5x5,
    cokriging_update_5p, eval_feature_sparse_from_base, pack_beta_f32, pack_cov_upper_f32,
    precompute_rule_base, predict_ridge_sparse, quantile, score_cell_ai,
};
use lablife_store::mp::SqliteSurrogateRow;
use rayon::prelude::*;

pub(super) struct Stage3Output {
    pub(super) surrogate_rows: Vec<SqliteSurrogateRow>,
    pub(super) d_opt_cov: Vec<f64>,
    pub(super) d_opt_dim: usize,
    pub(super) s_draws: usize,
    pub(super) post_and_slices: Vec<([PosteriorCell; 5], Vec<PlayerCountTelemetrySlice>)>,
}

/// Stage 3: Packs per-player-count SQLite surrogate rows, constructs the D-optimal equalization
/// covariance matrix, and runs parallel 5x5 multi-output Co-Kriging + correlated Cholesky MC draws.
pub(super) fn run_stage3_mc(
    ctx: &SnapshotCtx<'_>,
    fp: &FeaturePlanSpec,
    pool: &[GridConfig],
    hier_results: &[HierarchicalRidgeResult],
    target_opts: &[RulesetTargetOpt],
) -> Stage3Output {
    let mut surrogate_rows: Vec<SqliteSurrogateRow> = Vec::with_capacity(112);
    for (pi, &p) in PRIMARY_PLAYERS.iter().enumerate() {
        for mi in 0..NUM_METRICS {
            let fit = &hier_results[mi].per_p_fits[pi];
            let gm = hier_results[mi].grand_by_p[pi];
            surrogate_rows.push(SqliteSurrogateRow {
                players: p as i32,
                metric: METRIC_NAMES[mi].to_owned(),
                dim: fit.dim as i32,
                n_obs: fit.n_obs as i32,
                tau2: fit.tau2,
                grand_mean: gm,
                beta_f32: pack_beta_f32(&fit.beta),
                cov_upper_f32: Some(pack_cov_upper_f32(&fit.cov_beta, fit.dim)),
            });
        }
    }

    // Build D-optimal equalization covariance matrix (normalized average of `exp_minus_clb` & `turns` 4P cov)
    let d_opt_dim = fp.dim;
    let mut d_opt_cov = vec![0.0f64; d_opt_dim * d_opt_dim];
    let cov_ec = &hier_results[0].per_p_fits[2].cov_beta;
    let cov_tr = &hier_results[4].per_p_fits[2].cov_beta;
    let scale_ec = 1.0 / (METRIC_BASE_PRIOR_SD[0] * METRIC_BASE_PRIOR_SD[0]);
    let scale_tr = 1.0 / (METRIC_BASE_PRIOR_SD[4] * METRIC_BASE_PRIOR_SD[4]);
    for k in 0..(d_opt_dim * d_opt_dim) {
        d_opt_cov[k] = 0.6 * cov_ec[k] * scale_ec + 0.4 * cov_tr[k] * scale_tr;
    }

    // Keep `s_draws >= 64` (background publisher!) to prevent 32-draw extreme-value `lcb_star` inflation.
    let s_draws = ctx
        .cfg
        .mc_draws
        .min(if pool.len() <= 4500 { 120 } else { 64 });
    // Hoist invariant per-player-count BGG gradients once before `pool.par_iter()` instead of
    // doing ~45M redundant HashMap lookups + clones inside the `(pool x s_draws x 5)` loop.
    let bgg_grads = std::array::from_fn::<_, 5, _>(|pi| {
        ctx.bgg_grad_by_p
            .get(&PLAYERS[pi])
            .cloned()
            .unwrap_or_default()
    });

    let post_and_slices: Vec<([PosteriorCell; 5], Vec<PlayerCountTelemetrySlice>)> = pool
        .par_iter()
        .enumerate()
        .map(|(ci, c)| {
            // Deterministic CRN seed keyed strictly by `c.key` (never `iteration` or mutable
            // pool index `ci`) to eliminate fake MC leaderboard jitter and preserve SQLite
            // dirty-row hash stability across publishes!
            let seed = stage3_mc_seed(&c.key);
            let mut randn = NormalSampler::new(seed);

            // Precompute per-player-count exact sparse feature rows at each `p`'s optimal target `T*(R)`
            let rule_base = precompute_rule_base(fp, &c.axes);
            let cell_rows: [SparseRow; 5] = std::array::from_fn(|pi| {
                let p = PLAYERS[pi];
                eval_feature_sparse_from_base(fp, &rule_base, p, c.targets_by_p[p])
            });

            // Collect direct measurements at `T*(R)` for metadata (`n`, `sym_n`, `ec_n`, `cp_n`)
            let hits: [Option<&CellOutput>; 5] = [
                ctx.lookup_measured(c, 2),
                ctx.lookup_measured(c, 3),
                ctx.lookup_measured(c, 4),
                ctx.lookup_measured(c, 5),
                ctx.lookup_measured(c, 6),
            ];

            let mut prior_vecs = [[0.0f64; NUM_METRICS]; 5];
            let mut post_means = [[0.0f64; NUM_METRICS]; 5];
            let mut chol_factors = [[[0.0f64; 5]; 5]; NUM_METRICS];

            // For each metric `mi`, run joint 5x5 Co-Kriging conditioning across p = 2..=6 using
            // Stage 2.5's exact 1D GP pseudo-observations (preserving ALL off-peak + opt_t targets!).
            for mi in 0..NUM_METRICS {
                let (lo, hi) = METRIC_BOUNDS[mi];
                let hr = &hier_results[mi];
                let mut mu_5 = [0.0f64; 5];
                let mut epi_5 = [0.0f64; 5];
                for pi in 0..5 {
                    let fit = &hr.per_p_fits[pi];
                    let (pr_mean, pr_var) = if fit.n_obs >= 12 {
                        predict_ridge_sparse(fit, &cell_rows[pi])
                    } else {
                        (
                            hr.grand_by_p[pi],
                            METRIC_BASE_PRIOR_SD[mi] * METRIC_BASE_PRIOR_SD[mi],
                        )
                    };
                    mu_5[pi] = pr_mean.clamp(lo, hi);
                    prior_vecs[pi][mi] = mu_5[pi];
                    epi_5[pi] = (pr_var - fit.tau2).max(0.0);
                }
                // Prior 5x5 covariance = Sigma_tau + shared epistemic ridge variance
                let mut sigma_5 = hr.sigma_tau;
                for a in 0..5 {
                    sigma_5[a][a] += epi_5[a];
                    for b in (a + 1)..5 {
                        let r_epi = if a == 0 { 0.35 } else { 0.75 };
                        let e_ab = r_epi * (epi_5[a] * epi_5[b]).sqrt();
                        sigma_5[a][b] += e_ab;
                        sigma_5[b][a] += e_ab;
                    }
                }

                let mut obs_5: [Option<f64>; 5] = [None; 5];
                let mut obs_var_5 = [f64::INFINITY; 5];
                for pi in 0..5 {
                    if let Some((gp_obs_val, gp_obs_v)) = target_opts[ci].gp_pseudo_obs[pi][mi] {
                        obs_5[pi] = Some(gp_obs_val);
                        obs_var_5[pi] = gp_obs_v;
                    }
                }

                let (pm_5, pc_5) = cokriging_update_5p(&mu_5, &sigma_5, &obs_5, &obs_var_5);
                for pi in 0..5 {
                    post_means[pi][mi] = pm_5[pi].clamp(lo, hi);
                }
                chol_factors[mi] = cholesky_5x5(&pc_5);
            }

            // Draw `s_draws` CORRELATED 5-player metric vectors via exact 5x5 Cholesky factors!
            let mut pm_draws_5 = vec![vec![0.0f32; s_draws]; 5];
            let mut bgg_delta_5 = vec![vec![0.0f32; s_draws]; 5];
            let mut ok_draws_5 = vec![vec![0u8; s_draws]; 5];
            let mut ok_sums = [0usize; 5];

            for s in 0..s_draws {
                let mut tmp_by_p = post_means;
                for mi in 0..NUM_METRICS {
                    let (lo, hi) = METRIC_BOUNDS[mi];
                    let z = [
                        randn.sample(),
                        randn.sample(),
                        randn.sample(),
                        randn.sample(),
                        randn.sample(),
                    ];
                    let l = &chol_factors[mi];
                    for pi in 0..5 {
                        let mut delta = 0.0;
                        for k in 0..=pi {
                            delta += l[pi][k] * z[k];
                        }
                        tmp_by_p[pi][mi] = (post_means[pi][mi] + delta).clamp(lo, hi);
                    }
                }
                for pi in 0..5 {
                    let p = PLAYERS[pi];
                    let g_p = &bgg_grads[pi];
                    let sc = score_cell_ai(&tmp_by_p[pi], p);
                    pm_draws_5[pi][s] = sc.pm as f32;
                    ok_draws_5[pi][s] = u8::from(sc.ok);
                    if sc.ok {
                        ok_sums[pi] += 1;
                    }
                    let d_lift = 0.5 * (tmp_by_p[pi][0] - post_means[pi][0])
                        + 0.5 * (tmp_by_p[pi][1] - post_means[pi][1]);
                    let bd = g_p.turns * (tmp_by_p[pi][4] - post_means[pi][4])
                        + g_p.sd_plus_draw * (tmp_by_p[pi][7] - post_means[pi][7])
                        + g_p.unclamp_loss * (tmp_by_p[pi][12] - post_means[pi][12])
                        + g_p.void_live * (tmp_by_p[pi][18] - post_means[pi][18])
                        + g_p.ded * (tmp_by_p[pi][19] - post_means[pi][19])
                        + g_p.max_fizzle * (tmp_by_p[pi][16] - post_means[pi][16])
                        + g_p.dead_ends * (tmp_by_p[pi][20] - post_means[pi][20])
                        + g_p.voids * (tmp_by_p[pi][21] - post_means[pi][21])
                        + g_p.skill_lift * d_lift
                        + g_p.scoring_rate * (tmp_by_p[pi][13] - post_means[pi][13]);
                    bgg_delta_5[pi][s] = bd as f32;
                }
            }

            let mut cells_vec: Vec<PosteriorCell> = Vec::with_capacity(5);
            let mut slices: Vec<PlayerCountTelemetrySlice> = Vec::with_capacity(5);
            for pi in 0..5 {
                let p = PLAYERS[pi];
                let n = hits[pi].map_or(0, |h| h.row.games_per_match);
                let (_, ec_n, _) = hits[pi].map_or((0, 0, 0), cell_match_counts);
                let prior_pm = score_cell_ai(&prior_vecs[pi], p).pm;
                let point_ai = score_cell_ai(&post_means[pi], p);
                let mut sorted_pm: Vec<f64> =
                    pm_draws_5[pi].iter().map(|&x| f64::from(x)).collect();
                sorted_pm.sort_by(f64::total_cmp);
                let pm_mean = sorted_pm.iter().sum::<f64>() / (s_draws as f64);
                let pm_var = sorted_pm
                    .iter()
                    .map(|&x| (x - pm_mean) * (x - pm_mean))
                    .sum::<f64>()
                    / ((s_draws.saturating_sub(1).max(1)) as f64);
                if pi < PRIMARY_PLAYERS.len() {
                    slices.push(to_telemetry_slice(p, &post_means[pi]));
                }
                cells_vec.push(PosteriorCell {
                    n,
                    ec_n,
                    curve_sym_n: target_opts[ci].curve_sym_n[pi],
                    curve_ec_n: target_opts[ci].curve_ec_n[pi],
                    curve_max_p_ok: target_opts[ci].curve_max_p_ok[pi],
                    post_mean: post_means[pi],
                    prior_pm,
                    point_ai,
                    pm_draws: std::mem::take(&mut pm_draws_5[pi]),
                    bgg_delta_draws: std::mem::take(&mut bgg_delta_5[pi]),
                    ok_draws: std::mem::take(&mut ok_draws_5[pi]),
                    pm_mean,
                    se_pm: pm_var.sqrt(),
                    ci90_pm: [quantile(&sorted_pm, 0.05), quantile(&sorted_pm, 0.95)],
                    p_ok: (ok_sums[pi] as f64) / (s_draws as f64),
                });
            }

            let arr: [PosteriorCell; 5] = match cells_vec.try_into() {
                Ok(a) => a,
                Err(_) => unreachable!("5 player counts"),
            };
            (arr, slices)
        })
        .collect();

    Stage3Output {
        surrogate_rows,
        d_opt_cov,
        d_opt_dim,
        s_draws,
        post_and_slices,
    }
}
