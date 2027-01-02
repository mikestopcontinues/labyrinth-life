//! Nested LOCO fitting helpers for `benchmark-report` (includes fixed-weight dev-pool baselines).

use super::types::{
    BENCHMARK_LAMBDA_GRID, BenchmarkModelSummary, CategoryResidualRow, FittedModel, StratumMetrics,
};
use crate::benchmark_eval_math::{
    ALVARO_WEIGHT, DEFAULT_MIN_PAIR_HUMAN_DIFF, MIKE_WEIGHT, fit_monotone_linear_cal,
    fit_simplex_ridge_with_prior, mean_and_sd, pairwise_concordance, rmse, round4, spearman_rho,
    within_stratum_concordance,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) struct CohortData<'a> {
    pub group_ids: &'a [String],
    pub folds: &'a [Vec<usize>],
    pub raw_y: &'a [f64],
    pub mike: &'a [f64],
    pub alvaro: &'a [f64],
    pub canon: &'a [bool],
    pub registers: &'a [String],
}

fn align_train_targets(train_idx: &[usize], mike: &[f64], alvaro: &[f64]) -> Vec<f64> {
    let nf = train_idx.len().max(1) as f64;
    let mm = train_idx.iter().map(|&i| mike[i]).sum::<f64>() / nf;
    let am = train_idx.iter().map(|&i| alvaro[i]).sum::<f64>() / nf;
    let gm = f64::midpoint(mm, am);
    train_idx
        .iter()
        .map(|&i| {
            let ma = (mike[i] - (mm - gm)).clamp(1.0, 5.0);
            let aa = (alvaro[i] - (am - gm)).clamp(1.0, 5.0);
            MIKE_WEIGHT * ma + ALVARO_WEIGHT * aa
        })
        .collect()
}

fn std_vec(row: &[f64], stats: &[(f64, f64)]) -> Vec<f64> {
    row.iter()
        .zip(stats)
        .map(|(&v, &(m, sd))| if sd.is_finite() { (v - m) / sd } else { 0.0 })
        .collect()
}

fn eval_fixed_lambda(
    x: &[Vec<f64>],
    mike: &[f64],
    alvaro: &[f64],
    folds: &[Vec<usize>],
    prior_u: &[f64],
    lambda: f64,
) -> Vec<f64> {
    let n = x.len();
    let k = x[0].len();
    let mut oof_y = vec![0.0; n];
    let mut is_val = vec![false; n];
    for val_idx in folds {
        is_val.fill(false);
        for &i in val_idx {
            is_val[i] = true;
        }
        let tr_idx: Vec<usize> = (0..n).filter(|i| !is_val[*i]).collect();
        let y_tr = align_train_targets(&tr_idx, mike, alvaro);
        let stats: Vec<(f64, f64)> = (0..k)
            .map(|j| {
                let col: Vec<f64> = tr_idx.iter().map(|&i| x[i][j]).collect();
                mean_and_sd(&col)
            })
            .collect();
        let z_tr: Vec<Vec<f64>> = tr_idx.iter().map(|&i| std_vec(&x[i], &stats)).collect();
        let w = if k == 1 {
            vec![1.0]
        } else {
            fit_simplex_ridge_with_prior(&z_tr, &y_tr, prior_u, lambda)
        };
        let s_tr: Vec<f64> = z_tr
            .iter()
            .map(|z| z.iter().zip(&w).map(|(a, b)| a * b).sum())
            .collect();
        let (intercept, slope) = fit_monotone_linear_cal(&s_tr, &y_tr);
        for &vi in val_idx {
            let zv = std_vec(&x[vi], &stats);
            let sv: f64 = zv.iter().zip(&w).map(|(a, b)| a * b).sum();
            oof_y[vi] = (intercept + slope * sv).clamp(1.0, 5.0);
        }
    }
    oof_y
}

fn select_inner_lambda_mse(
    x: &[Vec<f64>],
    group_ids: &[String],
    raw_y: &[f64],
    mike: &[f64],
    alvaro: &[f64],
    tr_idx: &[usize],
    prior_u: &[f64],
) -> f64 {
    if prior_u.len() <= 1 {
        return 0.0;
    }
    let mut gmap: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (pos, &orig_i) in tr_idx.iter().enumerate() {
        gmap.entry(group_ids[orig_i].as_str())
            .or_default()
            .push(pos);
    }
    let groups: Vec<Vec<usize>> = gmap.into_values().collect();
    if groups.len() < 3 {
        return 1.0;
    }
    let n_inner = groups.len().min(5);
    let mut inner_folds: Vec<Vec<usize>> = vec![Vec::new(); n_inner];
    for (gi, members) in groups.into_iter().enumerate() {
        inner_folds[gi % n_inner].extend(members);
    }
    let sub_x: Vec<Vec<f64>> = tr_idx.iter().map(|&i| x[i].clone()).collect();
    let sub_m: Vec<f64> = tr_idx.iter().map(|&i| mike[i]).collect();
    let sub_a: Vec<f64> = tr_idx.iter().map(|&i| alvaro[i]).collect();
    let sub_raw: Vec<f64> = tr_idx.iter().map(|&i| raw_y[i]).collect();
    let mut best_lam = BENCHMARK_LAMBDA_GRID[0];
    let mut best_err = f64::INFINITY;
    for lam in BENCHMARK_LAMBDA_GRID {
        let py = eval_fixed_lambda(&sub_x, &sub_m, &sub_a, &inner_folds, prior_u, lam);
        let err = rmse(&sub_raw, &py);
        if err < best_err - 1e-12 {
            best_err = err;
            best_lam = lam;
        }
    }
    best_lam
}

pub(super) struct ModelMeta<'a> {
    pub name: &'a str,
    pub features: Vec<String>,
    pub prior_u: Vec<f64>,
    pub inner_cv_criterion: &'a str,
    pub lambda_grid: Vec<f64>,
    pub mean_fold_weights: Option<Vec<f64>>,
    pub full_fit_weights: Option<Vec<f64>>,
    pub median_fold_lambda: f64,
}

pub(super) fn summarize_oof(
    meta: ModelMeta<'_>,
    oof_z: Vec<f64>,
    oof_y: Vec<f64>,
    c: CohortData<'_>,
) -> FittedModel {
    let (_, n_pairs, conc) = pairwise_concordance(c.raw_y, &oof_z, DEFAULT_MIN_PAIR_HUMAN_DIFF);
    let (_, _, mike_conc) = pairwise_concordance(c.mike, &oof_z, DEFAULT_MIN_PAIR_HUMAN_DIFF);
    let (_, _, alvaro_conc) = pairwise_concordance(c.alvaro, &oof_z, DEFAULT_MIN_PAIR_HUMAN_DIFF);
    let (_, _, strat_conc) = within_stratum_concordance(c.raw_y, &oof_z, c.canon);

    let stratum = |flag: bool| -> StratumMetrics {
        let hs: Vec<f64> = c
            .raw_y
            .iter()
            .zip(c.canon)
            .filter(|&(_, &s)| s == flag)
            .map(|(&v, _)| v)
            .collect();
        let zs: Vec<f64> = oof_z
            .iter()
            .zip(c.canon)
            .filter(|&(_, &s)| s == flag)
            .map(|(&v, _)| v)
            .collect();
        let ys: Vec<f64> = oof_y
            .iter()
            .zip(c.canon)
            .filter(|&(_, &s)| s == flag)
            .map(|(&v, _)| v)
            .collect();
        StratumMetrics {
            n: hs.len(),
            conc_pct: pairwise_concordance(&hs, &zs, DEFAULT_MIN_PAIR_HUMAN_DIFF)
                .2
                .map(round4),
            spearman: round4(spearman_rho(&hs, &zs).unwrap_or(0.0)),
            rmse: round4(rmse(&hs, &ys)),
        }
    };

    let mut reg_map: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, r) in c.registers.iter().enumerate() {
        reg_map.entry(r.clone()).or_default().push(i);
    }
    let register_residuals = reg_map
        .into_iter()
        .map(|(cat, idxs)| {
            let nf = idxs.len() as f64;
            let mh = idxs.iter().map(|&i| c.raw_y[i]).sum::<f64>() / nf;
            let mm = idxs.iter().map(|&i| oof_y[i]).sum::<f64>() / nf;
            (
                cat,
                CategoryResidualRow {
                    n: idxs.len(),
                    mean_human: round4(mh),
                    mean_model: round4(mm),
                    resid: round4(mh - mm),
                },
            )
        })
        .collect();

    FittedModel {
        summary: BenchmarkModelSummary {
            name: meta.name.to_owned(),
            features: meta.features,
            prior_u: meta.prior_u.into_iter().map(round4).collect(),
            inner_cv_criterion: meta.inner_cv_criterion.to_owned(),
            lambda_grid: meta.lambda_grid,
            mean_fold_weights: meta
                .mean_fold_weights
                .map(|ws| ws.into_iter().map(round4).collect()),
            full_fit_weights: meta
                .full_fit_weights
                .map(|ws| ws.into_iter().map(round4).collect()),
            median_fold_lambda: meta.median_fold_lambda,
            loco_conc_pct: conc.map(round4),
            loco_n_pairs: n_pairs,
            loco_spearman: round4(spearman_rho(c.raw_y, &oof_z).unwrap_or(0.0)),
            loco_rmse: round4(rmse(c.raw_y, &oof_y)),
            mike_conc_pct: mike_conc.map(round4),
            alvaro_conc_pct: alvaro_conc.map(round4),
            within_stratum_conc_pct: strat_conc.map(round4),
            canon_true: stratum(true),
            canon_false: stratum(false),
            register_residuals,
        },
        oof_z,
        oof_y,
    }
}

pub(super) fn fit_nested_model(
    name: &str,
    cols: &[&[f64]],
    feature_names: &[&str],
    prior_u: Option<Vec<f64>>,
    fixed_weights: Option<&[f64]>,
    c: CohortData<'_>,
) -> FittedModel {
    let n = c.raw_y.len();
    let k = cols.len();
    let x: Vec<Vec<f64>> = (0..n)
        .map(|i| cols.iter().map(|col| col[i]).collect())
        .collect();
    let prior = prior_u.unwrap_or_else(|| vec![1.0 / (k as f64); k]);
    let mut oof_z = vec![0.0; n];
    let mut oof_y = vec![0.0; n];
    let mut chosen_lams = Vec::with_capacity(c.folds.len());
    let mut fold_ws = Vec::with_capacity(c.folds.len());
    let mut is_val = vec![false; n];

    for val_idx in c.folds {
        is_val.fill(false);
        for &i in val_idx {
            is_val[i] = true;
        }
        let tr_idx: Vec<usize> = (0..n).filter(|i| !is_val[*i]).collect();
        let lam = if fixed_weights.is_some() || k == 1 {
            0.0
        } else {
            select_inner_lambda_mse(&x, c.group_ids, c.raw_y, c.mike, c.alvaro, &tr_idx, &prior)
        };
        chosen_lams.push(lam);
        let y_tr = align_train_targets(&tr_idx, c.mike, c.alvaro);
        let stats: Vec<(f64, f64)> = (0..k)
            .map(|j| {
                let col: Vec<f64> = tr_idx.iter().map(|&i| x[i][j]).collect();
                mean_and_sd(&col)
            })
            .collect();
        let z_tr: Vec<Vec<f64>> = tr_idx.iter().map(|&i| std_vec(&x[i], &stats)).collect();
        let w = if let Some(fw) = fixed_weights {
            fw.to_vec()
        } else if k == 1 {
            vec![1.0]
        } else {
            fit_simplex_ridge_with_prior(&z_tr, &y_tr, &prior, lam)
        };
        let s_tr: Vec<f64> = z_tr
            .iter()
            .map(|z| z.iter().zip(&w).map(|(a, b)| a * b).sum())
            .collect();
        let (intercept, slope) = fit_monotone_linear_cal(&s_tr, &y_tr);
        for &vi in val_idx {
            let zv = std_vec(&x[vi], &stats);
            let sv: f64 = zv.iter().zip(&w).map(|(a, b)| a * b).sum();
            oof_z[vi] = sv;
            oof_y[vi] = (intercept + slope * sv).clamp(1.0, 5.0);
        }
        fold_ws.push(w);
    }

    let nf = fold_ws.len().max(1) as f64;
    let mean_w: Vec<f64> = (0..k)
        .map(|j| fold_ws.iter().map(|fw| fw[j]).sum::<f64>() / nf)
        .collect();
    chosen_lams.sort_by(f64::total_cmp);
    let med_lam = chosen_lams[chosen_lams.len() / 2];

    let is_tuned = fixed_weights.is_none() && k > 1;
    let (inner_cv_criterion, lambda_grid) = if is_tuned {
        ("calibrated MSE/RMSE", BENCHMARK_LAMBDA_GRID.to_vec())
    } else if fixed_weights.is_some() {
        ("none (fixed weights)", Vec::new())
    } else {
        ("none (single feature)", Vec::new())
    };
    summarize_oof(
        ModelMeta {
            name,
            features: feature_names.iter().map(|s| (*s).to_owned()).collect(),
            prior_u: prior,
            inner_cv_criterion,
            lambda_grid,
            mean_fold_weights: Some(mean_w),
            full_fit_weights: None,
            median_fold_lambda: med_lam,
        },
        oof_z,
        oof_y,
        c,
    )
}
