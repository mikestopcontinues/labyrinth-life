//! Pure, zero-I/O, game-agnostic Leave-One-Group-Out (LOCO) multi-judge calibration and
//! cross-fit PPI++ residual diagnostic engine (reusable by Tabletoss and future games).
//!
//! Guarantees strict zero train/test leakage:
//! - Evaluation targets and inner-CV validation loss use **fold-invariant raw weighted human
//!   consensus** (never a global rater alignment spanning held-out groups).
//! - Per-judge `(mean, sd)`, per-rater training-target alignment (`MeanOffset` / `ZScore`),
//!   inner group-K-fold `lambda` selection, simplex weights, and monotone rating-scale calibration
//!   are all fit strictly inside each outer training fold.
//! - Category PPI++ uses exact **cross-fit expectation parity** (`f_OOF` on labeled rows vs the
//!   mean of the `G` outer-fold models `f_bar = (1/G) Σ f_-g` on unlabeled rows).

use super::cqr::round4;
use super::error::{AudienceError, AudienceResult};
use super::judge_calibration_math::{
    fit_monotone_linear_cal, fit_simplex_ridge, group_bootstrap_delta_stats, kendall_tau_b,
    paired_concordance_counts, pairwise_concordance, rmse, spearman_rho,
};
use super::judge_calibration_types::validate_calibration_inputs;
pub use super::judge_calibration_types::{
    CategoryPpiResidual, HumanRaterLabel, JudgeCalibrationConfig, JudgeCalibrationReport,
    JudgeItemScore, JudgeNormStat, JudgeStandaloneMetrics, LambdaSensitivityRow, OofItemPrediction,
    PairedComparatorSummary, RaterAlignMode,
};
use super::solo::compute_ppi_estimate;
use std::collections::{BTreeMap, BTreeSet, HashMap};

struct FoldModel {
    stats: Vec<JudgeNormStat>,
    weights: Vec<f64>,
    intercept: f64,
    slope: f64,
}

impl FoldModel {
    fn predict(&self, raw_scores: &[f64], cfg: &JudgeCalibrationConfig) -> (f64, f64) {
        let z = standardize_item(raw_scores, &self.stats);
        let s: f64 = z.iter().zip(&self.weights).map(|(a, b)| a * b).sum();
        let y = (self.intercept + self.slope * s).clamp(cfg.rating_scale_min, cfg.rating_scale_max);
        (s, y)
    }
}

fn mean_and_sd(vals: &[f64]) -> (f64, f64) {
    let n = vals.len();
    if n == 0 {
        return (0.0, 1.0);
    }
    let nf = n as f64;
    let m = vals.iter().sum::<f64>() / nf;
    let sd = if n > 1 {
        let var = vals.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (nf - 1.0);
        if var.sqrt() > 1e-9 {
            var.sqrt()
        } else {
            f64::INFINITY // maps constant judges cleanly to z = 0.0
        }
    } else {
        f64::INFINITY
    };
    (m, sd)
}

fn compute_norm_stats(judge_names: &[String], items: &[&JudgeItemScore]) -> Vec<JudgeNormStat> {
    judge_names
        .iter()
        .enumerate()
        .map(|(j, name)| {
            let vals: Vec<f64> = items.iter().map(|it| it.scores[j]).collect();
            let (m, sd) = mean_and_sd(&vals);
            JudgeNormStat {
                judge_name: name.clone(),
                mean: m,
                sd: if sd.is_finite() { sd } else { 0.0 },
                n_items: vals.len(),
            }
        })
        .collect()
}

fn standardize_item(scores: &[f64], stats: &[JudgeNormStat]) -> Vec<f64> {
    scores
        .iter()
        .zip(stats.iter())
        .map(|(&s, st)| {
            if st.sd > 1e-9 && st.sd.is_finite() {
                (s - st.mean) / st.sd
            } else {
                0.0
            }
        })
        .collect()
}

fn raw_weighted_consensus(labels: &[&HumanRaterLabel], cfg: &JudgeCalibrationConfig) -> f64 {
    let mut w_sum = 0.0;
    let mut wy_sum = 0.0;
    for l in labels {
        let w = cfg.rater_weights.get(&l.rater_id).copied().unwrap_or(1.0);
        w_sum += w;
        wy_sum += w * l.rating;
    }
    if w_sum > 0.0 {
        wy_sum / w_sum
    } else {
        labels.iter().map(|l| l.rating).sum::<f64>() / (labels.len().max(1) as f64)
    }
}

struct RaterAlignment {
    global_mean: f64,
    global_sd: f64,
    by_rater: HashMap<String, (f64, f64)>,
}

impl RaterAlignment {
    fn fit(labels: &[&HumanRaterLabel]) -> Self {
        let g_vals: Vec<f64> = labels.iter().map(|l| l.rating).collect();
        let (global_mean, raw_gsd) = mean_and_sd(&g_vals);
        let global_sd = if raw_gsd.is_finite() { raw_gsd } else { 1.0 };
        let mut by_rater_vals: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
        for l in labels {
            by_rater_vals
                .entry(l.rater_id.as_str())
                .or_default()
                .push(l.rating);
        }
        let by_rater = by_rater_vals
            .into_iter()
            .map(|(r, vs)| (r.to_owned(), mean_and_sd(&vs)))
            .collect();
        Self {
            global_mean,
            global_sd,
            by_rater,
        }
    }

    fn transform(&self, rater_id: &str, raw: f64, cfg: &JudgeCalibrationConfig) -> f64 {
        let (rm, rsd) = self
            .by_rater
            .get(rater_id)
            .copied()
            .unwrap_or((self.global_mean, self.global_sd));
        match cfg.align_mode {
            RaterAlignMode::MeanOffset => raw - (rm - self.global_mean),
            RaterAlignMode::ZScore => {
                if rsd.is_finite() && rsd > 1e-9 {
                    self.global_mean + ((raw - rm) / rsd) * self.global_sd
                } else {
                    self.global_mean
                }
            }
            RaterAlignMode::None => raw,
        }
        .clamp(cfg.rating_scale_min, cfg.rating_scale_max)
    }
}

fn align_subset_targets(
    subset: &[&JudgeItemScore],
    raw_labels_by_item: &HashMap<&str, Vec<&HumanRaterLabel>>,
    cfg: &JudgeCalibrationConfig,
) -> Vec<f64> {
    let raw: Vec<&HumanRaterLabel> = subset
        .iter()
        .flat_map(|it| {
            raw_labels_by_item
                .get(it.item_id.as_str())
                .into_iter()
                .flatten()
                .copied()
        })
        .collect();
    let align = RaterAlignment::fit(&raw);
    subset
        .iter()
        .map(|it| {
            let Some(ls) = raw_labels_by_item.get(it.item_id.as_str()) else {
                return align.global_mean;
            };
            let mut w_sum = 0.0;
            let mut wy_sum = 0.0;
            for l in ls {
                let w = cfg.rater_weights.get(&l.rater_id).copied().unwrap_or(1.0);
                w_sum += w;
                wy_sum += w * align.transform(&l.rater_id, l.rating, cfg);
            }
            if w_sum > 0.0 {
                wy_sum / w_sum
            } else {
                align.global_mean
            }
        })
        .collect()
}

fn eval_fixed_lambda_cv(
    judge_names: &[String],
    labeled: &[&JudgeItemScore],
    raw_labels_by_item: &HashMap<&str, Vec<&HumanRaterLabel>>,
    folds: &[Vec<usize>],
    lambda: f64,
    cfg: &JudgeCalibrationConfig,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let n = labeled.len();
    let k = judge_names.len();
    let mut oof_z = vec![0.0; n];
    let mut oof_y = vec![0.0; n];
    let mut weight_sum = vec![0.0; k];
    let mut is_val = vec![false; n];

    for val_idx in folds {
        is_val.fill(false);
        for &i in val_idx {
            is_val[i] = true;
        }
        let train_items: Vec<&JudgeItemScore> = labeled
            .iter()
            .enumerate()
            .filter(|(i, _)| !is_val[*i])
            .map(|(_, &it)| it)
            .collect();
        let train_ys = align_subset_targets(&train_items, raw_labels_by_item, cfg);
        let stats = compute_norm_stats(judge_names, &train_items);
        let z_train: Vec<Vec<f64>> = train_items
            .iter()
            .map(|it| standardize_item(&it.scores, &stats))
            .collect();
        let w = fit_simplex_ridge(&z_train, &train_ys, k, lambda);
        for (slot, &wj) in weight_sum.iter_mut().zip(&w) {
            *slot += wj;
        }
        let s_train: Vec<f64> = z_train
            .iter()
            .map(|z| z.iter().zip(&w).map(|(a, b)| a * b).sum())
            .collect();
        let (intercept, slope) = fit_monotone_linear_cal(&s_train, &train_ys);
        let fm = FoldModel {
            stats,
            weights: w,
            intercept,
            slope,
        };
        for &vi in val_idx {
            let (s, y) = fm.predict(&labeled[vi].scores, cfg);
            oof_z[vi] = s;
            oof_y[vi] = y;
        }
    }
    let nf = folds.len().max(1) as f64;
    let mean_w = weight_sum.into_iter().map(|v| v / nf).collect();
    (oof_z, oof_y, mean_w)
}

fn select_inner_lambda(
    judge_names: &[String],
    train_items: &[&JudgeItemScore],
    train_raw_ys: &[f64],
    raw_labels_by_item: &HashMap<&str, Vec<&HumanRaterLabel>>,
    cfg: &JudgeCalibrationConfig,
) -> f64 {
    if cfg.lambda_grid.len() == 1 {
        return cfg.lambda_grid[0];
    }
    let mut g_map: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (idx, it) in train_items.iter().enumerate() {
        g_map.entry(it.group_id.as_str()).or_default().push(idx);
    }
    let groups: Vec<Vec<usize>> = g_map.into_values().collect();
    if groups.len() < 3 {
        return cfg.lambda_grid[cfg.lambda_grid.len() / 2];
    }
    let n_inner = groups.len().min(5);
    let mut inner_folds: Vec<Vec<usize>> = vec![Vec::new(); n_inner];
    for (gi, members) in groups.into_iter().enumerate() {
        inner_folds[gi % n_inner].extend(members);
    }

    let mut best_lam = cfg.lambda_grid[0];
    let mut best_key = (-1.0_f64, -2.0_f64, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &lam in &cfg.lambda_grid {
        let (pred_z, pred_y, _) = eval_fixed_lambda_cv(
            judge_names,
            train_items,
            raw_labels_by_item,
            &inner_folds,
            lam,
            cfg,
        );
        let (_, _, conc) = pairwise_concordance(train_raw_ys, &pred_z, cfg.min_pair_human_diff);
        let rho = spearman_rho(train_raw_ys, &pred_z).unwrap_or(-1.0);
        let err = rmse(train_raw_ys, &pred_y);
        let key = (conc.unwrap_or(0.0), rho, -err, lam);
        if key > best_key {
            best_key = key;
            best_lam = lam;
        }
    }
    best_lam
}

fn build_paired_comparator(
    group_folds: &[Vec<usize>],
    labeled: &[&JudgeItemScore],
    raw_ys: &[f64],
    oof_z: &[f64],
    cfg: &JudgeCalibrationConfig,
) -> Option<PairedComparatorSummary> {
    let mut idxs = Vec::new();
    let mut h = Vec::new();
    let mut r = Vec::new();
    let mut b = Vec::new();
    let mut orig_to_pos = HashMap::new();
    for (i, it) in labeled.iter().enumerate() {
        if let Some(base) = it.baseline_score {
            orig_to_pos.insert(i, idxs.len());
            idxs.push(i);
            h.push(raw_ys[i]);
            r.push(oof_z[i]);
            b.push(base);
        }
    }
    if idxs.len() < 3 {
        return None;
    }
    let all_pos: Vec<usize> = (0..idxs.len()).collect();
    let (refit_wins, base_wins, n_paired_pairs) =
        paired_concordance_counts(&all_pos, &h, &r, &b, cfg.min_pair_human_diff);
    let refit_conc =
        (n_paired_pairs > 0).then_some((refit_wins as f64) * 100.0 / (n_paired_pairs as f64));
    let base_conc =
        (n_paired_pairs > 0).then_some((base_wins as f64) * 100.0 / (n_paired_pairs as f64));

    let paired_groups: Vec<Vec<usize>> = group_folds
        .iter()
        .map(|members| {
            members
                .iter()
                .filter_map(|oi| orig_to_pos.get(oi).copied())
                .collect::<Vec<_>>()
        })
        .filter(|m| !m.is_empty())
        .collect();
    let (se, ci95, p_two) = group_bootstrap_delta_stats(
        &paired_groups,
        &h,
        &r,
        &b,
        cfg.min_pair_human_diff,
        cfg.bootstrap_draws,
        cfg.bootstrap_seed,
    );
    let delta = refit_conc.unwrap_or(0.0) - base_conc.unwrap_or(0.0);
    Some(PairedComparatorSummary {
        baseline_loco_concordance_pct: base_conc.map(round4),
        refit_loco_concordance_pct: refit_conc.map(round4),
        delta_concordance_pct: round4(delta),
        bootstrap_se_pct: se.map(round4),
        bootstrap_ci95_pct: ci95.map(|[lo, hi]| [round4(lo), round4(hi)]),
        bootstrap_p_two_sided: p_two.map(round4),
        n_paired_items: idxs.len(),
        n_paired_pairs,
        refit_pair_wins: refit_wins,
        baseline_pair_wins: base_wins,
    })
}

/// Runs strictly leak-free nested Leave-One-Group-Out (LOCO) calibration fitting simplex judge
/// weights, per-judge `(mean, sd)`, standalone metrics, cross-fit category PPI++ residuals, and
/// optional group-clustered paired comparator statistics.
pub fn try_fit_loco_judge_calibration(
    judge_names: &[String],
    items: &[JudgeItemScore],
    labels: &[HumanRaterLabel],
    cfg: &JudgeCalibrationConfig,
) -> AudienceResult<JudgeCalibrationReport> {
    validate_calibration_inputs(judge_names, items, labels, cfg)?;

    let item_by_id: HashMap<&str, &JudgeItemScore> =
        items.iter().map(|it| (it.item_id.as_str(), it)).collect();
    let mut raw_labels_by_item: HashMap<&str, Vec<&HumanRaterLabel>> = HashMap::new();
    let mut labeled_ids: BTreeSet<&str> = BTreeSet::new();
    let mut warnings = Vec::new();
    let mut unmatched_labels = 0usize;
    for l in labels {
        if item_by_id.contains_key(l.item_id.as_str()) {
            labeled_ids.insert(l.item_id.as_str());
            raw_labels_by_item
                .entry(l.item_id.as_str())
                .or_default()
                .push(l);
        } else {
            unmatched_labels += 1;
        }
    }
    if unmatched_labels > 0 {
        warnings.push(format!(
            "Ignored {unmatched_labels} human labels whose item_id was absent from scored items"
        ));
    }

    // Fold-invariant raw weighted human consensus evaluation targets (zero cross-group leakage!)
    let mut labeled: Vec<&JudgeItemScore> = Vec::with_capacity(labeled_ids.len());
    let mut raw_ys: Vec<f64> = Vec::with_capacity(labeled_ids.len());
    for id in &labeled_ids {
        if let Some(&it) = item_by_id.get(id) {
            let ls = &raw_labels_by_item[id];
            labeled.push(it);
            raw_ys.push(raw_weighted_consensus(ls, cfg));
        }
    }

    let mut group_map: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (idx, it) in labeled.iter().enumerate() {
        group_map.entry(it.group_id.as_str()).or_default().push(idx);
    }
    let folds: Vec<Vec<usize>> = group_map.into_values().collect();
    if folds.len() < 3 {
        return Err(AudienceError::InvalidInput(format!(
            "LOCO CV requires at least 3 distinct labeled groups, got {}",
            folds.len()
        )));
    }

    let n = labeled.len();
    let k = judge_names.len();
    let all_item_refs: Vec<&JudgeItemScore> = items.iter().collect();
    let pooled_norm_stats = compute_norm_stats(judge_names, &all_item_refs);

    let mut oof_z = vec![0.0; n];
    let mut oof_y = vec![0.0; n];
    let mut fold_lambdas = vec![0.0; n];
    let mut chosen_lambdas = Vec::with_capacity(folds.len());
    let mut fold_models = Vec::with_capacity(folds.len());
    let mut is_val = vec![false; n];
    let mut judge_oof_z = vec![vec![0.0; n]; k];
    let mut judge_oof_y = vec![vec![0.0; n]; k];

    for val_idx in &folds {
        is_val.fill(false);
        for &i in val_idx {
            is_val[i] = true;
        }
        let mut train_items = Vec::with_capacity(n - val_idx.len());
        let mut train_raw_ys = Vec::with_capacity(n - val_idx.len());
        for (i, &it) in labeled.iter().enumerate() {
            if !is_val[i] {
                train_items.push(it);
                train_raw_ys.push(raw_ys[i]);
            }
        }
        let lam = select_inner_lambda(
            judge_names,
            &train_items,
            &train_raw_ys,
            &raw_labels_by_item,
            cfg,
        );
        chosen_lambdas.push(lam);

        let train_aligned_ys = align_subset_targets(&train_items, &raw_labels_by_item, cfg);
        let stats = compute_norm_stats(judge_names, &train_items);
        let z_train: Vec<Vec<f64>> = train_items
            .iter()
            .map(|it| standardize_item(&it.scores, &stats))
            .collect();
        let w = fit_simplex_ridge(&z_train, &train_aligned_ys, k, lam);
        let s_train: Vec<f64> = z_train
            .iter()
            .map(|z| z.iter().zip(&w).map(|(a, b)| a * b).sum())
            .collect();
        let (intercept, slope) = fit_monotone_linear_cal(&s_train, &train_aligned_ys);
        let mut judge_cals = Vec::with_capacity(k);
        for j in 0..k {
            let jxs: Vec<f64> = z_train.iter().map(|z| z[j]).collect();
            judge_cals.push(fit_monotone_linear_cal(&jxs, &train_aligned_ys));
        }
        let fm = FoldModel {
            stats,
            weights: w,
            intercept,
            slope,
        };
        for &vi in val_idx {
            let z = standardize_item(&labeled[vi].scores, &fm.stats);
            let (s, y) = fm.predict(&labeled[vi].scores, cfg);
            oof_z[vi] = s;
            oof_y[vi] = y;
            fold_lambdas[vi] = lam;
            for j in 0..k {
                let (ji, js) = judge_cals[j];
                judge_oof_z[j][vi] = z[j];
                judge_oof_y[j][vi] =
                    (ji + js * z[j]).clamp(cfg.rating_scale_min, cfg.rating_scale_max);
            }
        }
        fold_models.push(fm);
    }

    // Sensitivity rows use mean_fold_weights from the exact folds that scored each row
    let mut lambda_sensitivity = Vec::with_capacity(cfg.lambda_grid.len());
    for &lam in &cfg.lambda_grid {
        let (pz, py, mean_w) =
            eval_fixed_lambda_cv(judge_names, &labeled, &raw_labels_by_item, &folds, lam, cfg);
        let (_, _, conc) = pairwise_concordance(&raw_ys, &pz, cfg.min_pair_human_diff);
        lambda_sensitivity.push(LambdaSensitivityRow {
            lambda: lam,
            loco_pairwise_concordance_pct: conc.map(round4),
            loco_spearman_rho: spearman_rho(&raw_ys, &pz).map(round4),
            loco_rmse: round4(rmse(&raw_ys, &py)),
            mean_fold_weights: mean_w.into_iter().map(round4).collect(),
        });
    }

    chosen_lambdas.sort_by(f64::total_cmp);
    let selected_lambda = chosen_lambdas[chosen_lambdas.len() / 2];
    let z_labeled_pooled: Vec<Vec<f64>> = labeled
        .iter()
        .map(|it| standardize_item(&it.scores, &pooled_norm_stats))
        .collect();
    let full_aligned_ys = align_subset_targets(&labeled, &raw_labels_by_item, cfg);
    let full_fit_weights =
        fit_simplex_ridge(&z_labeled_pooled, &full_aligned_ys, k, selected_lambda);
    let s_full: Vec<f64> = z_labeled_pooled
        .iter()
        .map(|z| z.iter().zip(&full_fit_weights).map(|(a, b)| a * b).sum())
        .collect();
    let (full_fit_intercept, full_fit_slope) = fit_monotone_linear_cal(&s_full, &full_aligned_ys);

    let (_, loco_n_pairs, loco_conc) =
        pairwise_concordance(&raw_ys, &oof_z, cfg.min_pair_human_diff);

    // Per-rater concordance against raw human ratings (zero global alignment leakage)
    let mut rater_raw_map: BTreeMap<&str, (Vec<f64>, Vec<f64>)> = BTreeMap::new();
    for (i, it) in labeled.iter().enumerate() {
        for l in &raw_labels_by_item[it.item_id.as_str()] {
            let entry = rater_raw_map.entry(l.rater_id.as_str()).or_default();
            entry.0.push(l.rating);
            entry.1.push(oof_z[i]);
        }
    }
    let mut loco_per_rater_concordance_pct = BTreeMap::new();
    for (rater, (rh, rp)) in rater_raw_map {
        if let (_, _, Some(pct)) = pairwise_concordance(&rh, &rp, cfg.min_pair_human_diff) {
            loco_per_rater_concordance_pct.insert(rater.to_owned(), round4(pct));
        }
    }

    // Per-judge standalone OOF metrics (ranked directly on train-standardized z)
    let mut per_judge_metrics = Vec::with_capacity(k);
    for (j, name) in judge_names.iter().enumerate() {
        let (_, np, conc) = pairwise_concordance(&raw_ys, &judge_oof_z[j], cfg.min_pair_human_diff);
        per_judge_metrics.push(JudgeStandaloneMetrics {
            judge_name: name.clone(),
            pairwise_concordance_pct: conc.map(round4),
            spearman_rho: spearman_rho(&raw_ys, &judge_oof_z[j]).map(round4),
            kendall_tau_b: kendall_tau_b(&raw_ys, &judge_oof_z[j]).map(round4),
            rmse_on_rating_scale: round4(rmse(&raw_ys, &judge_oof_y[j])),
            n_pairs: np,
        });
    }

    // Cross-fit category PPI++: f_OOF on labeled rows, exact mean of outer-fold models on unlabeled
    let mut cat_lab: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
    for (i, it) in labeled.iter().enumerate() {
        if let Some(cat) = &it.category {
            cat_lab
                .entry(cat.clone())
                .or_default()
                .push((raw_ys[i], oof_y[i]));
        }
    }
    let mut cat_unlab: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let fg = fold_models.len() as f64;
    for it in items {
        if let Some(cat) = &it.category
            && !labeled_ids.contains(it.item_id.as_str())
        {
            let mean_pred = fold_models
                .iter()
                .map(|fm| fm.predict(&it.scores, cfg).1)
                .sum::<f64>()
                / fg;
            cat_unlab.entry(cat.clone()).or_default().push(mean_pred);
        }
    }
    let mut category_ppi_residuals = Vec::with_capacity(cat_lab.len());
    for (cat, pairs) in cat_lab {
        let unlab = cat_unlab.get(&cat).map_or(&[][..], Vec::as_slice);
        let mean_h = pairs.iter().map(|(y, _)| y).sum::<f64>() / (pairs.len() as f64);
        let mean_m = pairs.iter().map(|(_, f)| f).sum::<f64>() / (pairs.len() as f64);
        let ppi_estimate = if pairs.len() >= 2 {
            Some(compute_ppi_estimate(&pairs, unlab)?)
        } else {
            None
        };
        category_ppi_residuals.push(CategoryPpiResidual {
            category: cat,
            n_labeled: pairs.len(),
            n_unlabeled: unlab.len(),
            mean_human: round4(mean_h),
            mean_model: round4(mean_m),
            residual_human_minus_model: round4(mean_h - mean_m),
            ppi_estimate,
        });
    }

    let paired_comparator = build_paired_comparator(&folds, &labeled, &raw_ys, &oof_z, cfg);
    let oof_predictions = labeled
        .iter()
        .enumerate()
        .map(|(i, it)| OofItemPrediction {
            item_id: it.item_id.clone(),
            group_id: it.group_id.clone(),
            category: it.category.clone(),
            human_consensus: round4(raw_ys[i]),
            oof_blended_z: round4(oof_z[i]),
            oof_rating_pred: round4(oof_y[i]),
            fold_lambda: fold_lambdas[i],
            baseline_score: it.baseline_score,
        })
        .collect();

    Ok(JudgeCalibrationReport {
        n_total_items: items.len(),
        n_labeled_items: n,
        n_groups: folds.len(),
        judge_names: judge_names.to_vec(),
        pooled_norm_stats,
        full_fit_weights: full_fit_weights.into_iter().map(round4).collect(),
        full_fit_intercept: round4(full_fit_intercept),
        full_fit_slope: round4(full_fit_slope),
        selected_lambda,
        lambda_sensitivity,
        loco_overall_concordance_pct: loco_conc.map(round4),
        loco_spearman_rho: spearman_rho(&raw_ys, &oof_z).map(round4),
        loco_kendall_tau_b: kendall_tau_b(&raw_ys, &oof_z).map(round4),
        loco_rmse: round4(rmse(&raw_ys, &oof_y)),
        loco_n_pairs,
        loco_per_rater_concordance_pct,
        per_judge_metrics,
        category_ppi_residuals,
        paired_comparator,
        oof_predictions,
        warnings,
    })
}
