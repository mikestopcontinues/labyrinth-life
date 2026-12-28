use super::types::{BggGradVec, PosteriorCell, RulesetTargetOpt, TargetCurvePoint};
use crate::bayes_worker::CellOutput;
use crate::explorer_publish::cell_match_counts;
use lablife_core::fnv1a_32;
use lablife_lab::surrogate::{
    CANON_TARGET_BY_P, CrnControlVariateStats, FeaturePlanSpec, GridConfig,
    HierarchicalRidgeResult, METRIC_BASE_PRIOR_SD, METRIC_BOUNDS, NUM_METRICS, NormalSampler,
    PRIMARY_PLAYERS, TargetCurveBasis, adjust_cell_with_crn_cv, bivariate_margin_cokriging,
    cell_to_metrics, condition_target_curve_1d, empirical_bayes_block_se,
    eval_feature_sparse_from_base, precompute_rule_base, predict_ridge_sparse,
    predict_ridge_target_curve_exact, quantile, rule_only_key, sampling_se_for_metric,
    score_cell_ai, semantic_cell_key, solve_monotonic_targets,
};
use std::collections::{BTreeMap, HashMap};

pub(super) struct Stage25Scratch<'a> {
    prior_m: Vec<f64>,
    prior_v: Vec<f64>,
    post_m: Vec<f64>,
    post_v: Vec<f64>,
    pr_m: Vec<f64>,
    pr_v: Vec<f64>,
    hits_t: Vec<Option<&'a CellOutput>>,
    obs_m_t: Vec<Option<([f64; NUM_METRICS], [f64; 4])>>,
    obs_mi: Vec<(i16, f64, f64)>,
}

impl Stage25Scratch<'_> {
    pub(super) fn new(n_t: usize) -> Self {
        Self {
            prior_m: vec![0.0f64; NUM_METRICS * n_t],
            prior_v: vec![0.0f64; NUM_METRICS * n_t],
            post_m: vec![0.0f64; NUM_METRICS * n_t],
            post_v: vec![0.0f64; NUM_METRICS * n_t],
            pr_m: Vec::with_capacity(n_t),
            pr_v: Vec::with_capacity(n_t),
            hits_t: vec![None; n_t],
            obs_m_t: vec![None; n_t],
            obs_mi: Vec::with_capacity(n_t),
        }
    }
}

pub(super) struct Stage25Context<'a> {
    pub(super) fp: &'a FeaturePlanSpec,
    pub(super) hier_results: &'a [HierarchicalRidgeResult],
    pub(super) crn_cv: &'a CrnControlVariateStats,
    pub(super) ec_margin_aux: &'a HierarchicalRidgeResult,
    pub(super) ec_margin_rho: f64,
    pub(super) cp_margin_aux: &'a HierarchicalRidgeResult,
    pub(super) cp_margin_rho: f64,
    pub(super) target_basis: &'a TargetCurveBasis,
    pub(super) bgg_grad_by_p: &'a HashMap<usize, BggGradVec>,
    pub(super) measured: &'a BTreeMap<String, CellOutput>,
    pub(super) measured_targets_by_rule: &'a HashMap<String, Vec<(usize, i16)>>,
    pub(super) t_min: i16,
    pub(super) t_max: i16,
}

pub(super) fn evaluate_config_target_opt<'a>(
    ctx: &Stage25Context<'a>,
    sc: &mut Stage25Scratch<'a>,
    c: &GridConfig,
    materialize_curves: bool,
) -> (RulesetTargetOpt, Option<[Vec<TargetCurvePoint>; 5]>) {
    const STAGE25_BASE_BGG: f64 = 7.2;
    const CURVE_DRAWS: usize = 24;

    let rk = rule_only_key(&c.axes);
    let rk_hash = fnv1a_32(&rk);
    let rule_base = precompute_rule_base(ctx.fp, &c.axes);
    let n_t = ctx.target_basis.n_t;
    let rule_measured_pts = ctx.measured_targets_by_rule.get(&rk);

    let mut optimal = [0i16; 7];
    let mut at_bounds = [false; 5];
    let mut curves_vec: Vec<Vec<TargetCurvePoint>> = if materialize_curves {
        Vec::with_capacity(5)
    } else {
        Vec::new()
    };
    let mut dp_curves: [Vec<(i16, f64)>; 5] = Default::default();
    let mut gp_pseudo_obs: [[Option<(f64, f64)>; NUM_METRICS]; 5] = [[None; NUM_METRICS]; 5];
    let mut distinct_targets_measured = 0usize;
    let mut curve_sym_n = [0usize; 5];
    let mut curve_ec_n = [0usize; 5];
    let mut curve_max_p_ok = [0.0f64; 5];

    for (pi, &p) in PRIMARY_PLAYERS.iter().enumerate() {
        let g_p = &ctx.bgg_grad_by_p[&p];
        let ref_t = (CANON_TARGET_BY_P[p].round() as i16).clamp(ctx.t_min, ctx.t_max);
        let ref_ti = (ref_t - ctx.t_min) as usize;

        sc.hits_t.fill(None);
        sc.obs_m_t.fill(None);
        let mut meas_cnt_p = 0usize;
        if let Some(pts_for_rule) = rule_measured_pts {
            for &(mp, mt) in pts_for_rule {
                if mp != p || mt < ctx.t_min || mt > ctx.t_max {
                    continue;
                }
                let ti = (mt - ctx.t_min) as usize;
                if sc.hits_t[ti].is_some() {
                    continue;
                }
                if let Some(h) = ctx.measured.get(&semantic_cell_key(&c.axes, p, mt)) {
                    let n = h.row.games_per_match;
                    let (sym_n, ec_n, _) = cell_match_counts(h);
                    if n > 0 || sym_n > 0 {
                        meas_cnt_p += 1;
                    }
                    curve_sym_n[pi] += sym_n;
                    curve_ec_n[pi] += ec_n;
                    let mut m = cell_to_metrics(
                        &h.row,
                        h.uncertainty.sym_games,
                        h.uncertainty.sd_or_draw_count,
                    );
                    let (t_adj, t_sc) =
                        adjust_cell_with_crn_cv(m[4], &h.uncertainty, ctx.crn_cv, 0);
                    let (sd_adj, sd_sc) =
                        adjust_cell_with_crn_cv(m[7], &h.uncertainty, ctx.crn_cv, 1);
                    let (de_adj, de_sc) =
                        adjust_cell_with_crn_cv(m[20], &h.uncertainty, ctx.crn_cv, 2);
                    let (vo_adj, vo_sc) =
                        adjust_cell_with_crn_cv(m[21], &h.uncertainty, ctx.crn_cv, 3);
                    m[4] = t_adj;
                    m[7] = sd_adj;
                    m[20] = de_adj;
                    m[21] = vo_adj;
                    sc.hits_t[ti] = Some(h);
                    sc.obs_m_t[ti] = Some((m, [t_sc, sd_sc, de_sc, vo_sc]));
                }
            }
        }

        let mut ref_m = [0.0f64; NUM_METRICS];
        for mi in 0..NUM_METRICS {
            let (lo, hi) = METRIC_BOUNDS[mi];
            let fit = &ctx.hier_results[mi].per_p_fits[pi];
            let row_off = mi * n_t;
            if fit.n_obs >= 12 {
                predict_ridge_target_curve_exact(
                    fit,
                    &rule_base,
                    ctx.fp,
                    pi,
                    ctx.target_basis,
                    lo,
                    hi,
                    &mut sc.pr_m,
                    &mut sc.pr_v,
                );
            } else {
                sc.pr_m.clear();
                sc.pr_v.clear();
                let gm = ctx.hier_results[mi].grand_by_p[pi].clamp(lo, hi);
                let gv = (METRIC_BASE_PRIOR_SD[mi] * METRIC_BASE_PRIOR_SD[mi]).max(1e-8);
                sc.pr_m.resize(n_t, gm);
                sc.pr_v.resize(n_t, gv);
            }
            ref_m[mi] = sc.pr_m[ref_ti];

            if meas_cnt_p == 0 {
                sc.prior_m[row_off..row_off + n_t].copy_from_slice(&sc.pr_m);
                sc.prior_v[row_off..row_off + n_t].copy_from_slice(&sc.pr_v);
                sc.post_m[row_off..row_off + n_t].copy_from_slice(&sc.pr_m);
                sc.post_v[row_off..row_off + n_t].copy_from_slice(&sc.pr_v);
                continue;
            }

            sc.obs_mi.clear();
            for ti in 0..n_t {
                if let (Some(h), Some((om, se_scales))) = (sc.hits_t[ti], sc.obs_m_t[ti]) {
                    let t = ctx.t_min + (ti as i16);
                    let mut se = sampling_se_for_metric(mi, &h.uncertainty, p);
                    if se.is_finite() {
                        if let Some(ch) = match mi {
                            4 => Some(0),
                            7 => Some(1),
                            20 => Some(2),
                            21 => Some(3),
                            _ => None,
                        } {
                            se = (se * se_scales[ch]).max(1e-4);
                        }
                        let mut obs_val = om[mi];
                        let mut obs_v = (se * se).max(1e-8);
                        if (mi == 0 && ctx.ec_margin_rho > 0.15)
                            || (mi == 1 && ctx.cp_margin_rho > 0.15)
                        {
                            let (aux_res, rho_prior, m_opt, m_se_opt, blocks, emp_corr) = if mi == 0
                            {
                                (
                                    ctx.ec_margin_aux,
                                    ctx.ec_margin_rho,
                                    h.uncertainty.ec_margin_mean,
                                    h.uncertainty.ec_margin_se,
                                    h.uncertainty.ec_block_count,
                                    h.uncertainty.ec_gap_margin_corr,
                                )
                            } else {
                                (
                                    ctx.cp_margin_aux,
                                    ctx.cp_margin_rho,
                                    h.uncertainty.cp_margin_mean,
                                    h.uncertainty.cp_margin_se,
                                    h.uncertainty.cp_block_count,
                                    h.uncertainty.cp_gap_margin_corr,
                                )
                            };
                            if let Some(mv) = m_opt
                                && mv.is_finite()
                                && blocks >= 1
                            {
                                let row_ti =
                                    eval_feature_sparse_from_base(ctx.fp, &rule_base, p, t);
                                let (mu_m, var_m) =
                                    predict_ridge_sparse(&aux_res.per_p_fits[pi], &row_ti);
                                let se_m = empirical_bayes_block_se(m_se_opt, blocks, 0.28, 0.01);
                                let rho_obs = if let Some(r_emp) = emp_corr
                                    && r_emp.is_finite()
                                {
                                    let shrink = (blocks as f64) / ((blocks as f64) + 6.0);
                                    (shrink * r_emp.clamp(0.0, 0.95) + (1.0 - shrink) * 0.82)
                                        .clamp(0.0, 0.95)
                                } else {
                                    0.82
                                };
                                let pm_clamped = sc.pr_m[ti];
                                let pv_clamped = sc.pr_v[ti];
                                let (pg, pvg) = bivariate_margin_cokriging(
                                    pm_clamped,
                                    pv_clamped,
                                    mu_m,
                                    var_m,
                                    rho_prior,
                                    obs_val,
                                    obs_v,
                                    mv,
                                    se_m * se_m,
                                    rho_obs,
                                );
                                let prec_prior = 1.0 / pv_clamped;
                                let prec_post = 1.0 / pvg.max(1e-8);
                                let raw_prec_eff = prec_post - prec_prior;
                                if raw_prec_eff > (1.0 / obs_v) + 1e-12 {
                                    obs_val =
                                        (prec_post * pg - prec_prior * pm_clamped) / raw_prec_eff;
                                    obs_v = 1.0 / raw_prec_eff;
                                }
                            }
                        }
                        sc.obs_mi.push((t, obs_val, obs_v));
                    }
                }
            }
            let (pm_c, pv_c) =
                condition_target_curve_1d(ctx.t_min, &sc.pr_m, &sc.pr_v, fit.tau2, &sc.obs_mi);
            sc.prior_m[row_off..row_off + n_t].copy_from_slice(&sc.pr_m);
            sc.prior_v[row_off..row_off + n_t].copy_from_slice(&sc.pr_v);
            sc.post_m[row_off..row_off + n_t].copy_from_slice(&pm_c);
            sc.post_v[row_off..row_off + n_t].copy_from_slice(&pv_c);
        }

        // Pre-sample `CURVE_DRAWS = 24` CRN standard-normal vectors ONCE per `(rk, pi)`
        // (never `ci` or `t`) so adjacent integer targets share smooth correlated noise!
        let crn_seed = 0x517c_c1b7u32
            ^ rk_hash.wrapping_mul(2_654_435_761)
            ^ ((pi as u32).wrapping_mul(0x85eb_ca6b));
        let mut rn = NormalSampler::new(crn_seed);
        let mut z_draws = [[0.0f64; NUM_METRICS]; CURVE_DRAWS];
        for draw in &mut z_draws {
            for z in draw.iter_mut() {
                *z = rn.sample();
            }
        }

        let mut pts = if materialize_curves {
            Vec::with_capacity(n_t)
        } else {
            Vec::new()
        };
        let mut best_t = ref_t;
        let mut best_u = f64::NEG_INFINITY;
        let base_bgg = STAGE25_BASE_BGG;

        for ti in 0..n_t {
            let t = ctx.t_min + (ti as i16);
            let mut post_m = [0.0f64; NUM_METRICS];
            let mut post_sd = [0.0f64; NUM_METRICS];
            for mi in 0..NUM_METRICS {
                let (lo, hi) = METRIC_BOUNDS[mi];
                let idx = mi * n_t + ti;
                post_m[mi] = sc.post_m[idx].clamp(lo, hi);
                post_sd[mi] = sc.post_v[idx].max(1e-8).sqrt();
            }

            let mut pms = [0.0f64; CURVE_DRAWS];
            let mut pm_sum = 0.0f64;
            let mut ok_cnt = 0usize;
            for (di, z_vec) in z_draws.iter().enumerate() {
                let mut tmp = post_m;
                for mi in 0..NUM_METRICS {
                    let (lo, hi) = METRIC_BOUNDS[mi];
                    tmp[mi] = (post_m[mi] + post_sd[mi] * z_vec[mi]).clamp(lo, hi);
                }
                let sc_ai = score_cell_ai(&tmp, p);
                pms[di] = sc_ai.pm;
                pm_sum += sc_ai.pm;
                if sc_ai.ok {
                    ok_cnt += 1;
                }
            }
            let pm_mean = pm_sum / (CURVE_DRAWS as f64);
            let p_ok = (ok_cnt as f64) / (CURVE_DRAWS as f64);
            if p_ok > curve_max_p_ok[pi] {
                curve_max_p_ok[pi] = p_ok;
            }

            let d_lift = 0.5 * (post_m[0] - ref_m[0]) + 0.5 * (post_m[1] - ref_m[1]);
            let bgg_delta = g_p.turns * (post_m[4] - ref_m[4])
                + g_p.sd_plus_draw * (post_m[7] - ref_m[7])
                + g_p.unclamp_loss * (post_m[12] - ref_m[12])
                + g_p.void_live * (post_m[18] - ref_m[18])
                + g_p.ded * (post_m[19] - ref_m[19])
                + g_p.max_fizzle * (post_m[16] - ref_m[16])
                + g_p.dead_ends * (post_m[20] - ref_m[20])
                + g_p.voids * (post_m[21] - ref_m[21])
                + g_p.skill_lift * d_lift
                + g_p.scoring_rate * (post_m[13] - ref_m[13]);
            // `g_p` carries its `1/4` slice weight across `PRIMARY_PLAYERS` (`2P..=5P`), so
            // `4 * d(Joint)/d(T_p) = 0.55 * d(pm_p) + 0.45 * 20 * (4 * bgg_delta_p)`.
            let bgg_local = (base_bgg + (PRIMARY_PLAYERS.len() as f64) * bgg_delta).clamp(3.0, 9.5);
            let bgg_norm = ((bgg_local - 3.0) * 20.0).clamp(0.0, 100.0);
            let joint_p = 0.55 * pm_mean + 0.45 * bgg_norm;

            let gate_pen = if p_ok < 0.5 {
                25.0 * (0.5 - p_ok)
            } else {
                0.0
            };
            let utility = joint_p - gate_pen;
            dp_curves[pi].push((t, utility));
            let better = utility > best_u + 1e-9
                || ((utility - best_u).abs() <= 1e-9
                    && (t - ref_t).abs() < (best_t - ref_t).abs());
            if better {
                best_u = utility;
                best_t = t;
            }

            if materialize_curves {
                let hit = sc.hits_t[ti];
                let n = hit.map_or(0, |h| h.row.games_per_match);
                let (sym_n, ec_n, _) = hit.map_or((0, 0, 0), cell_match_counts);
                let point_ai = score_cell_ai(&post_m, p);
                pms.sort_by(f64::total_cmp);
                let pm_var = pms.iter().map(|&x| (x - pm_mean).powi(2)).sum::<f64>()
                    / ((CURVE_DRAWS - 1) as f64);
                let se_pm = pm_var.sqrt();
                pts.push(TargetCurvePoint {
                    target: t,
                    n,
                    sym_n,
                    ec_n,
                    pm: pm_mean,
                    se: se_pm,
                    ci90: [quantile(&pms, 0.05), quantile(&pms, 0.95)],
                    turns: post_m[4],
                    p95: post_m[5],
                    sd_pct: post_m[7] * 100.0,
                    skill: point_ai.sk,
                    pacing: point_ai.pc,
                    arc: point_ai.ar,
                    fairness: point_ai.fr,
                    loss_pct: post_m[12] * 100.0,
                    p_ok,
                    bgg_delta,
                    joint_p,
                });
            }
        }

        // Extract exact 1D GP pseudo-observation at `best_t` UNCONDITIONALLY whenever
        // `meas_cnt_p > 0`! This preserves ALL off-peak WAL measurements (including full-skill
        // games at `t != best_t` even when `best_t` itself only has a 3-game Sym scout) and
        // already folds in CRN CV + bivariate margin Co-Kriging without double-counting!
        let opt_ti = (best_t - ctx.t_min) as usize;
        if meas_cnt_p > 0 {
            for (mi, slot) in gp_pseudo_obs[pi].iter_mut().enumerate() {
                let idx = mi * n_t + opt_ti;
                let prec_prior = 1.0 / sc.prior_v[idx].max(1e-8);
                let prec_post = 1.0 / sc.post_v[idx].max(1e-8);
                let prec_eff = prec_post - prec_prior;
                if prec_eff > 1e-9 {
                    let obs_eff =
                        (prec_post * sc.post_m[idx] - prec_prior * sc.prior_m[idx]) / prec_eff;
                    if obs_eff.is_finite() {
                        *slot = Some((obs_eff, 1.0 / prec_eff));
                    }
                }
            }
        }

        distinct_targets_measured = distinct_targets_measured.max(meas_cnt_p);
        optimal[p] = best_t;
        at_bounds[pi] = best_t == ctx.t_min || best_t == ctx.t_max;
        if materialize_curves {
            curves_vec.push(pts);
        }
    }
    optimal[6] = optimal[5];
    at_bounds[4] = false;
    if materialize_curves {
        curves_vec.push(Vec::new());
    }

    let monotonic = solve_monotonic_targets(&dp_curves);
    let curves_opt = if materialize_curves {
        let arr: [Vec<TargetCurvePoint>; 5] = match curves_vec.try_into() {
            Ok(a) => a,
            Err(_) => unreachable!("5 player counts"),
        };
        Some(arr)
    } else {
        None
    };

    (
        RulesetTargetOpt {
            optimal,
            monotonic,
            at_bounds,
            gp_pseudo_obs,
            distinct_targets_measured,
            curve_sym_n,
            curve_ec_n,
            curve_max_p_ok,
        },
        curves_opt,
    )
}

/// Propagates Stage 3's cross-player-count Co-Kriging shift and Stage 4's exact BGG coalition
/// baseline smoothly across the entire 1D target curve using the exact GP correlation kernel
/// `w(dt) = 0.75 + 0.25 * exp(-0.5 * (dt / 4.5)^2)` from `condition_target_curve_1d`.
///
/// Guarantees:
/// - Exact agreement with `PosteriorCell` and `exact_base_bgg` at `t == opt_t` (`w(0) = 1.0`).
/// - Smooth C-infinity propagation into neighboring targets (no 1-point crater or spike at `opt_t`).
pub(super) fn reconcile_target_curve_with_opt(
    curve: &mut [TargetCurvePoint],
    opt_t: i16,
    pc: &PosteriorCell,
    exact_base_bgg: f64,
) {
    let Some(old_opt) = curve.iter().find(|pt| pt.target == opt_t).cloned() else {
        return;
    };
    let d_pm = pc.pm_mean - old_opt.pm;
    let d_var = pc.se_pm * pc.se_pm - old_opt.se * old_opt.se;
    let d_turns = pc.post_mean[4] - old_opt.turns;
    let d_p95 = pc.post_mean[5] - old_opt.p95;
    let d_sd = pc.post_mean[7] * 100.0 - old_opt.sd_pct;
    let d_sk = pc.point_ai.sk - old_opt.skill;
    let d_pc = pc.point_ai.pc - old_opt.pacing;
    let d_ar = pc.point_ai.ar - old_opt.arc;
    let d_fr = pc.point_ai.fr - old_opt.fairness;
    let d_loss = pc.post_mean[12] * 100.0 - old_opt.loss_pct;
    let d_pok = pc.p_ok - old_opt.p_ok;
    let opt_bgg_delta = old_opt.bgg_delta;
    let bgg_norm_opt = ((exact_base_bgg - 3.0) * 20.0).clamp(0.0, 100.0);
    let inv_2ls2 = 0.5 / (4.5 * 4.5);

    let old_opt_se = old_opt.se.max(1e-6);
    for pt in curve.iter_mut() {
        if pt.target == opt_t {
            pt.pm = pc.pm_mean;
            pt.se = pc.se_pm;
            pt.ci90 = pc.ci90_pm;
            pt.turns = pc.post_mean[4];
            pt.p95 = pc.post_mean[5];
            pt.sd_pct = pc.post_mean[7] * 100.0;
            pt.skill = pc.point_ai.sk;
            pt.pacing = pc.point_ai.pc;
            pt.arc = pc.point_ai.ar;
            pt.fairness = pc.point_ai.fr;
            pt.loss_pct = pc.post_mean[12] * 100.0;
            pt.p_ok = pc.p_ok;
            pt.joint_p = 0.55 * pc.pm_mean + 0.45 * bgg_norm_opt;
        } else {
            let dt = f64::from(pt.target - opt_t);
            let old_pm = pt.pm;
            let old_se = pt.se.max(1e-6);
            // Attenuate off-peak reconciliation by `(old_se / old_opt_se).min(1.0)` so directly
            // measured high-N off-peak targets aren't distorted or collapsed by an unmeasured `opt_t`!
            let w_raw = 0.75 + 0.25 * (-dt * dt * inv_2ls2).exp();
            let w = w_raw * (old_se / old_opt_se).min(1.0);
            pt.pm = (pt.pm + w * d_pm).clamp(0.0, 100.0);
            let new_se = (old_se * old_se + w * w * d_var).max(0.25 * 0.25).sqrt();
            let se_ratio = new_se / old_se;
            pt.se = new_se;
            pt.ci90 = [
                (pt.pm + (pt.ci90[0] - old_pm) * se_ratio).clamp(0.0, 100.0),
                (pt.pm + (pt.ci90[1] - old_pm) * se_ratio).clamp(0.0, 100.0),
            ];
            pt.turns = (pt.turns + w * d_turns).max(1.0);
            pt.p95 = (pt.p95 + w * d_p95).max(pt.turns);
            pt.sd_pct = (pt.sd_pct + w * d_sd).clamp(0.0, 100.0);
            pt.skill = (pt.skill + w * d_sk).clamp(0.0, 100.0);
            pt.pacing = (pt.pacing + w * d_pc).clamp(0.0, 100.0);
            pt.arc = (pt.arc + w * d_ar).clamp(0.0, 100.0);
            pt.fairness = (pt.fairness + w * d_fr).clamp(0.0, 100.0);
            pt.loss_pct = (pt.loss_pct + w * d_loss).clamp(0.0, 100.0);
            pt.p_ok = (pt.p_ok + w * d_pok).clamp(0.0, 1.0);
            let bgg_local = (exact_base_bgg
                + (PRIMARY_PLAYERS.len() as f64) * (pt.bgg_delta - opt_bgg_delta))
                .clamp(3.0, 9.5);
            let bgg_norm = ((bgg_local - 3.0) * 20.0).clamp(0.0, 100.0);
            pt.joint_p = 0.55 * pt.pm + 0.45 * bgg_norm;
        }
    }
}
