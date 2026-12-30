//! Pure, zero-I/O, game-agnostic Leave-One-Group-Out (LOCO) multi-judge calibration and
//! PPI++ residual diagnostic engine (reusable by Tabletoss and future games).
//!
//! Guarantees zero train/test leakage across both per-judge standardization `(mean, sd)` and
//! inner-CV penalty selection (`lambda_grid`), keeping all items sharing the same `group_id`
//! (e.g. `card_id`) strictly in the same fold.

use super::cqr::round4;
use super::error::{AudienceError, AudienceResult};
use super::judge_calibration_math::{
    fit_monotone_linear_cal, fit_simplex_ridge, group_bootstrap_delta_ci, kendall_tau_b,
    mcnemar_exact_two_sided, pairwise_concordance, rmse, spearman_rho,
};
use super::judge_calibration_types::validate_calibration_inputs;
pub use super::judge_calibration_types::{
    CategoryPpiResidual, HumanRaterLabel, JudgeCalibrationConfig, JudgeCalibrationReport,
    JudgeItemScore, JudgeNormStat, JudgeStandaloneMetrics, LambdaSensitivityRow, OofItemPrediction,
    PairedComparatorSummary, RaterAlignMode,
};
use super::solo::compute_ppi_estimate;
use std::collections::{BTreeMap, HashMap};

fn mean_and_sd(vals: &[f64]) -> (f64, f64) {
    let n = vals.len();
    if n == 0 {
        return (0.0, 1.0);
    }
    let nf = n as f64;
    let m = vals.iter().sum::<f64>() / nf;
    let sd = if n > 1 {
        let var = vals.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (nf - 1.0);
        var.sqrt().max(1e-9)
    } else {
        1.0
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
                sd,
                n_items: vals.len(),
            }
        })
        .collect()
}

fn standardize_item(scores: &[f64], stats: &[JudgeNormStat]) -> Vec<f64> {
    scores
        .iter()
        .zip(stats.iter())
        .map(|(&s, st)| (s - st.mean) / st.sd)
        .collect()
}

struct RaterAlignment {
    global_mean: f64,
    global_sd: f64,
    by_rater: HashMap<String, (f64, f64)>,
}

impl RaterAlignment {
    fn fit(labels: &[&HumanRaterLabel]) -> Self {
        let g_vals: Vec<f64> = labels.iter().map(|l| l.rating).collect();
        let (global_mean, global_sd) = mean_and_sd(&g_vals);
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
            RaterAlignMode::ZScore => self.global_mean + ((raw - rm) / rsd) * self.global_sd,
            RaterAlignMode::None => raw,
        }
        .clamp(cfg.rating_scale_min, cfg.rating_scale_max)
    }
}

fn consensus_from_aligned(rater_map: &BTreeMap<String, f64>, cfg: &JudgeCalibrationConfig) -> f64 {
    let mut w_sum = 0.0;
    let mut wy_sum = 0.0;
    for (rater, &y) in rater_map {
        let w = cfg.rater_weights.get(rater).copied().unwrap_or(1.0);
        w_sum += w;
        wy_sum += w * y;
    }
    if w_sum > 0.0 {
        wy_sum / w_sum
    } else {
        rater_map.values().sum::<f64>() / (rater_map.len().max(1) as f64)
    }
}

fn align_human_ratings(
    labels: &[HumanRaterLabel],
    labeled_item_ids: &std::collections::BTreeSet<&str>,
    cfg: &JudgeCalibrationConfig,
) -> (
    BTreeMap<String, f64>,
    BTreeMap<String, BTreeMap<String, f64>>,
) {
    let valid: Vec<&HumanRaterLabel> = labels
        .iter()
        .filter(|l| labeled_item_ids.contains(l.item_id.as_str()))
        .collect();
    let fit = RaterAlignment::fit(&valid);
    let mut aligned_by_item: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for l in valid {
        let aligned = fit.transform(&l.rater_id, l.rating, cfg);
        aligned_by_item
            .entry(l.item_id.clone())
            .or_default()
            .insert(l.rater_id.clone(), aligned);
    }
    let consensus = aligned_by_item
        .iter()
        .map(|(id, m)| (id.clone(), consensus_from_aligned(m, cfg)))
        .collect();
    (consensus, aligned_by_item)
}

fn align_subset_consensus(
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
    let fold_align = RaterAlignment::fit(&raw);
    subset
        .iter()
        .map(|it| {
            let mut m = BTreeMap::new();
            if let Some(ls) = raw_labels_by_item.get(it.item_id.as_str()) {
                for l in ls {
                    m.insert(
                        l.rater_id.clone(),
                        fold_align.transform(&l.rater_id, l.rating, cfg),
                    );
                }
            }
            consensus_from_aligned(&m, cfg)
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
) -> (Vec<f64>, Vec<f64>) {
    let n = labeled.len();
    let k = judge_names.len();
    let mut oof_z = vec![0.0; n];
    let mut oof_y = vec![0.0; n];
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
        let train_ys = align_subset_consensus(&train_items, raw_labels_by_item, cfg);
        let stats = compute_norm_stats(judge_names, &train_items);
        let z_train: Vec<Vec<f64>> = train_items
            .iter()
            .map(|it| standardize_item(&it.scores, &stats))
            .collect();
        let w = fit_simplex_ridge(&z_train, &train_ys, k, lambda);
        let s_train: Vec<f64> = z_train
            .iter()
            .map(|z| z.iter().zip(&w).map(|(a, b)| a * b).sum())
            .collect();
        let (intercept, slope) = fit_monotone_linear_cal(&s_train, &train_ys);

        for &vi in val_idx {
            let z = standardize_item(&labeled[vi].scores, &stats);
            let s: f64 = z.iter().zip(&w).map(|(a, b)| a * b).sum();
            oof_z[vi] = s;
            oof_y[vi] = (intercept + slope * s).clamp(cfg.rating_scale_min, cfg.rating_scale_max);
        }
    }
    (oof_z, oof_y)
}

fn select_inner_lambda(
    judge_names: &[String],
    train_items: &[&JudgeItemScore],
    train_ys: &[f64],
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
    // Group up to 5 deterministic inner folds
    let n_inner = groups.len().min(5);
    let mut inner_folds: Vec<Vec<usize>> = vec![Vec::new(); n_inner];
    for (gi, members) in groups.into_iter().enumerate() {
        inner_folds[gi % n_inner].extend(members);
    }

    let mut best_lam = cfg.lambda_grid[0];
    let mut best_key = (-1.0_f64, -2.0_f64, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &lam in &cfg.lambda_grid {
        let (_, pred_y) = eval_fixed_lambda_cv(
            judge_names,
            train_items,
            raw_labels_by_item,
            &inner_folds,
            lam,
            cfg,
        );
        let (_, _, conc) = pairwise_concordance(train_ys, &pred_y, cfg.min_pair_human_diff);
        let rho = spearman_rho(train_ys, &pred_y).unwrap_or(-1.0);
        let err = rmse(train_ys, &pred_y);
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
    ys: &[f64],
    oof_y: &[f64],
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
            h.push(ys[i]);
            r.push(oof_y[i]);
            b.push(base);
        }
    }
    if idxs.len() < 3 {
        return None;
    }
    let (_, _, refit_conc) = pairwise_concordance(&h, &r, cfg.min_pair_human_diff);
    let (_, _, base_conc) = pairwise_concordance(&h, &b, cfg.min_pair_human_diff);
    let mut b_refit_wins = 0usize;
    let mut c_base_wins = 0usize;
    let mut n_paired_pairs = 0usize;
    for i in 0..h.len() {
        for j in (i + 1)..h.len() {
            let dh = h[i] - h[j];
            let dr = r[i] - r[j];
            let db = b[i] - b[j];
            if dh.abs() < cfg.min_pair_human_diff || dr.abs() <= 1e-12 || db.abs() <= 1e-12 {
                continue;
            }
            n_paired_pairs += 1;
            let r_ok = dh * dr > 0.0;
            let b_ok = dh * db > 0.0;
            if r_ok && !b_ok {
                b_refit_wins += 1;
            } else if b_ok && !r_ok {
                c_base_wins += 1;
            }
        }
    }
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
    let (se, ci95) = group_bootstrap_delta_ci(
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
        bootstrap_se_pct: round4(se),
        bootstrap_ci95_pct: [round4(ci95[0]), round4(ci95[1])],
        n_paired_items: idxs.len(),
        n_paired_pairs,
        mcnemar_b_refit_wins: b_refit_wins,
        mcnemar_c_baseline_wins: c_base_wins,
        mcnemar_exact_p: round4(mcnemar_exact_two_sided(b_refit_wins, c_base_wins)),
    })
}

/// Runs strictly leak-free nested Leave-One-Group-Out (LOCO) calibration fitting simplex judge
/// weights, per-judge `(mean, sd)`, standalone metrics, category PPI++ residuals, and optional
/// paired comparator statistics.
pub fn try_fit_loco_judge_calibration(
    judge_names: &[String],
    items: &[JudgeItemScore],
    labels: &[HumanRaterLabel],
    cfg: &JudgeCalibrationConfig,
) -> AudienceResult<JudgeCalibrationReport> {
    validate_calibration_inputs(judge_names, items, labels, cfg)?;

    let item_by_id: HashMap<&str, &JudgeItemScore> =
        items.iter().map(|it| (it.item_id.as_str(), it)).collect();
    let mut labeled_ids: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    let mut warnings = Vec::new();
    let mut unmatched_labels = 0usize;
    for l in labels {
        if item_by_id.contains_key(l.item_id.as_str()) {
            labeled_ids.insert(l.item_id.as_str());
        } else {
            unmatched_labels += 1;
        }
    }
    if unmatched_labels > 0 {
        warnings.push(format!(
            "Ignored {unmatched_labels} human labels whose item_id was absent from scored items"
        ));
    }

    let (consensus, aligned_by_item) = align_human_ratings(labels, &labeled_ids, cfg);
    let mut raw_labels_by_item: HashMap<&str, Vec<&HumanRaterLabel>> = HashMap::new();
    for l in labels {
        if item_by_id.contains_key(l.item_id.as_str()) {
            raw_labels_by_item
                .entry(l.item_id.as_str())
                .or_default()
                .push(l);
        }
    }
    let mut labeled: Vec<&JudgeItemScore> = Vec::with_capacity(consensus.len());
    let mut ys: Vec<f64> = Vec::with_capacity(consensus.len());
    for (id, &y) in &consensus {
        if let Some(&it) = item_by_id.get(id.as_str()) {
            labeled.push(it);
            ys.push(y);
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

    // Outer nested LOCO CV (zero standardization leakage & zero lambda-selection leakage!)
    let mut oof_z = vec![0.0; n];
    let mut oof_y = vec![0.0; n];
    let mut chosen_lambdas = Vec::with_capacity(folds.len());
    let mut is_val = vec![false; n];
    let mut judge_oof_z = vec![vec![0.0; n]; k];
    let mut judge_oof_y = vec![vec![0.0; n]; k];

    for val_idx in &folds {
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
        let train_ys = align_subset_consensus(&train_items, &raw_labels_by_item, cfg);

        let lam = select_inner_lambda(
            judge_names,
            &train_items,
            &train_ys,
            &raw_labels_by_item,
            cfg,
        );
        chosen_lambdas.push(lam);

        let stats = compute_norm_stats(judge_names, &train_items);
        let z_train: Vec<Vec<f64>> = train_items
            .iter()
            .map(|it| standardize_item(&it.scores, &stats))
            .collect();
        let w = fit_simplex_ridge(&z_train, &train_ys, k, lam);
        let s_train: Vec<f64> = z_train
            .iter()
            .map(|z| z.iter().zip(&w).map(|(a, b)| a * b).sum())
            .collect();
        let (intercept, slope) = fit_monotone_linear_cal(&s_train, &train_ys);

        let mut judge_cals = Vec::with_capacity(k);
        for j in 0..k {
            let jxs: Vec<f64> = z_train.iter().map(|z| z[j]).collect();
            judge_cals.push(fit_monotone_linear_cal(&jxs, &train_ys));
        }

        for &vi in val_idx {
            let z = standardize_item(&labeled[vi].scores, &stats);
            let s: f64 = z.iter().zip(&w).map(|(a, b)| a * b).sum();
            oof_z[vi] = s;
            oof_y[vi] = (intercept + slope * s).clamp(cfg.rating_scale_min, cfg.rating_scale_max);
            for j in 0..k {
                let (ji, js) = judge_cals[j];
                judge_oof_z[j][vi] = z[j];
                judge_oof_y[j][vi] =
                    (ji + js * z[j]).clamp(cfg.rating_scale_min, cfg.rating_scale_max);
            }
        }
    }

    // Full sensitivity table across fixed lambda values
    let z_labeled_pooled: Vec<Vec<f64>> = labeled
        .iter()
        .map(|it| standardize_item(&it.scores, &pooled_norm_stats))
        .collect();
    let mut lambda_sensitivity = Vec::with_capacity(cfg.lambda_grid.len());
    for &lam in &cfg.lambda_grid {
        let (_, py) =
            eval_fixed_lambda_cv(judge_names, &labeled, &raw_labels_by_item, &folds, lam, cfg);
        let (_, _, conc) = pairwise_concordance(&ys, &py, cfg.min_pair_human_diff);
        let weights = fit_simplex_ridge(&z_labeled_pooled, &ys, k, lam)
            .into_iter()
            .map(round4)
            .collect();
        lambda_sensitivity.push(LambdaSensitivityRow {
            lambda: lam,
            loco_pairwise_concordance_pct: conc.map(round4),
            loco_spearman_rho: spearman_rho(&ys, &py).map(round4),
            loco_rmse: round4(rmse(&ys, &py)),
            weights,
        });
    }

    // Representative production lambda: median of inner-CV selections across outer folds
    chosen_lambdas.sort_by(f64::total_cmp);
    let selected_lambda = chosen_lambdas[chosen_lambdas.len() / 2];
    let full_fit_weights = fit_simplex_ridge(&z_labeled_pooled, &ys, k, selected_lambda);
    let s_full: Vec<f64> = z_labeled_pooled
        .iter()
        .map(|z| z.iter().zip(&full_fit_weights).map(|(a, b)| a * b).sum())
        .collect();
    let (full_fit_intercept, full_fit_slope) = fit_monotone_linear_cal(&s_full, &ys);

    let (_, loco_n_pairs, loco_conc) = pairwise_concordance(&ys, &oof_y, cfg.min_pair_human_diff);

    // Per-rater OOF concordance
    let mut raters_seen: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    for m in aligned_by_item.values() {
        for r in m.keys() {
            raters_seen.insert(r.as_str());
        }
    }
    let mut loco_per_rater_concordance_pct = BTreeMap::new();
    for rater in raters_seen {
        let mut rh = Vec::new();
        let mut rp = Vec::new();
        for (i, it) in labeled.iter().enumerate() {
            if let Some(&y) = aligned_by_item.get(&it.item_id).and_then(|m| m.get(rater)) {
                rh.push(y);
                rp.push(oof_y[i]);
            }
        }
        if let (_, _, Some(pct)) = pairwise_concordance(&rh, &rp, cfg.min_pair_human_diff) {
            loco_per_rater_concordance_pct.insert(rater.to_owned(), round4(pct));
        }
    }

    // Per-judge standalone OOF metrics: rank directly on train-standardized `z` so inverted
    // judges surface truthfully as 0% concordance / negative rho instead of flat slope=0 ties.
    let mut per_judge_metrics = Vec::with_capacity(k);
    for (j, name) in judge_names.iter().enumerate() {
        let (_, np, conc) = pairwise_concordance(&ys, &judge_oof_z[j], cfg.min_pair_human_diff);
        per_judge_metrics.push(JudgeStandaloneMetrics {
            judge_name: name.clone(),
            pairwise_concordance_pct: conc.map(round4),
            spearman_rho: spearman_rho(&ys, &judge_oof_z[j]).map(round4),
            kendall_tau_b: kendall_tau_b(&ys, &judge_oof_z[j]).map(round4),
            rmse_on_rating_scale: round4(rmse(&ys, &judge_oof_y[j])),
            n_pairs: np,
        });
    }

    // Category PPI++ residual diagnostics
    let mut cat_lab: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
    for (i, it) in labeled.iter().enumerate() {
        if let Some(cat) = &it.category {
            cat_lab
                .entry(cat.clone())
                .or_default()
                .push((ys[i], oof_y[i]));
        }
    }
    let mut cat_unlab: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for it in items {
        if let Some(cat) = &it.category
            && !labeled_ids.contains(it.item_id.as_str())
        {
            let z = standardize_item(&it.scores, &pooled_norm_stats);
            let s: f64 = z.iter().zip(&full_fit_weights).map(|(a, b)| a * b).sum();
            let p = (full_fit_intercept + full_fit_slope * s)
                .clamp(cfg.rating_scale_min, cfg.rating_scale_max);
            cat_unlab.entry(cat.clone()).or_default().push(p);
        }
    }
    let mut category_ppi_residuals = Vec::with_capacity(cat_lab.len());
    for (cat, pairs) in cat_lab {
        let unlab = cat_unlab.get(&cat).map_or(&[][..], Vec::as_slice);
        let mean_h = pairs.iter().map(|(y, _)| y).sum::<f64>() / (pairs.len() as f64);
        let mean_m = pairs.iter().map(|(_, f)| f).sum::<f64>() / (pairs.len() as f64);
        let ppi = if pairs.len() >= 2 {
            compute_ppi_estimate(&pairs, unlab).ok()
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
            ppi_estimate: ppi,
        });
    }

    let paired_comparator = build_paired_comparator(&folds, &labeled, &ys, &oof_y, cfg);
    let oof_predictions = labeled
        .iter()
        .enumerate()
        .map(|(i, it)| OofItemPrediction {
            item_id: it.item_id.clone(),
            group_id: it.group_id.clone(),
            category: it.category.clone(),
            human_consensus: round4(ys[i]),
            oof_blended_z: round4(oof_z[i]),
            oof_rating_pred: round4(oof_y[i]),
            selected_lambda,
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
        loco_spearman_rho: spearman_rho(&ys, &oof_y).map(round4),
        loco_kendall_tau_b: kendall_tau_b(&ys, &oof_y).map(round4),
        loco_rmse: round4(rmse(&ys, &oof_y)),
        loco_n_pairs,
        loco_per_rater_concordance_pct,
        per_judge_metrics,
        category_ppi_residuals,
        paired_comparator,
        oof_predictions,
        warnings,
    })
}
