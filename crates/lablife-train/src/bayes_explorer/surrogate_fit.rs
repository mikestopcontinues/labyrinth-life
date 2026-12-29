use crate::bayes_worker::CellOutput;
use lablife_lab::surrogate::{
    CrnControlVariateStats, FeaturePlanSpec, HierarchicalRidgeResult, MetricId, NUM_METRICS,
    SparseRow, adjust_cell_with_crn_cv, build_pooled_design_matrix, cell_to_metrics,
    empirical_bayes_block_se, eval_feature_sparse_for_cell, fit_crn_control_variates,
    fit_hierarchical_ridge_from_design, predict_ridge_sparse, rule_only_key,
    sampling_se_for_metric,
};
use rayon::prelude::*;
use std::collections::BTreeMap;

pub(super) struct SurrogateStageOutput {
    pub(super) crn_cv: CrnControlVariateStats,
    pub(super) hier_results: Vec<HierarchicalRidgeResult>,
    pub(super) ec_margin_aux: HierarchicalRidgeResult,
    pub(super) ec_margin_rho: f64,
    pub(super) cp_margin_aux: HierarchicalRidgeResult,
    pub(super) cp_margin_rho: f64,
}

/// Pure Stage 2 surrogate fit: fits CRN control variates, all 22 two-regime hierarchical
/// ridge models across the full WAL, and auxiliary continuous score-margin co-kriging models.
pub(super) fn fit_surrogate_stage(
    measured: &BTreeMap<String, CellOutput>,
    fp: &FeaturePlanSpec,
) -> SurrogateStageOutput {
    let all_wal_cells: Vec<&CellOutput> = measured
        .values()
        .filter(|h| h.uncertainty.sym_games > 0 || h.row.games_per_match > 0)
        .collect();
    let crn_cv = fit_crn_control_variates(&all_wal_cells);

    let wal_feats: Vec<(String, SparseRow, [f64; NUM_METRICS], [f64; 4])> = all_wal_cells
        .par_iter()
        .map(|h| {
            let p = h.row.players.clamp(2, 6);
            let ax = &h.row.axes;
            let cfg_key = rule_only_key(ax);
            let sp = eval_feature_sparse_for_cell(fp, ax, p, h.row.target);
            let mut m = cell_to_metrics(
                &h.row,
                h.uncertainty.sym_games,
                h.uncertainty.sd_or_draw_count,
            );
            let (t_adj, t_sc) =
                adjust_cell_with_crn_cv(m[MetricId::Turns.index()], &h.uncertainty, &crn_cv, 0);
            let (sd_adj, sd_sc) = adjust_cell_with_crn_cv(
                m[MetricId::SdPlusDraw.index()],
                &h.uncertainty,
                &crn_cv,
                1,
            );
            let (de_adj, de_sc) =
                adjust_cell_with_crn_cv(m[MetricId::DeadEnds.index()], &h.uncertainty, &crn_cv, 2);
            let (vo_adj, vo_sc) =
                adjust_cell_with_crn_cv(m[MetricId::Voids.index()], &h.uncertainty, &crn_cv, 3);
            m[MetricId::Turns.index()] = t_adj;
            m[MetricId::SdPlusDraw.index()] = sd_adj;
            m[MetricId::DeadEnds.index()] = de_adj;
            m[MetricId::Voids.index()] = vo_adj;
            (cfg_key, sp, m, [t_sc, sd_sc, de_sc, vo_sc])
        })
        .collect();

    let design_rows: Vec<(String, SparseRow, usize)> = all_wal_cells
        .iter()
        .zip(wal_feats.iter())
        .map(|(h, (cfg_key, sp, _, _))| (cfg_key.clone(), sp.clone(), h.row.players.clamp(2, 6)))
        .collect();
    let pooled_design = build_pooled_design_matrix(&design_rows, fp);

    let hier_results: Vec<HierarchicalRidgeResult> = MetricId::ALL
        .into_par_iter()
        .map(|metric| {
            let mi = metric.index();
            let mut r_idx: Vec<usize> = Vec::with_capacity(all_wal_cells.len());
            let mut ys: Vec<f64> = Vec::with_capacity(all_wal_cells.len());
            let mut ses: Vec<f64> = Vec::with_capacity(all_wal_cells.len());
            for (i, h) in all_wal_cells.iter().enumerate() {
                let p = h.row.players.clamp(2, 6);
                let mut se = sampling_se_for_metric(mi, &h.uncertainty, p);
                if !se.is_finite() {
                    continue;
                }
                let cv_ch = match metric {
                    MetricId::Turns => Some(0),
                    MetricId::SdPlusDraw => Some(1),
                    MetricId::DeadEnds => Some(2),
                    MetricId::Voids => Some(3),
                    MetricId::ExpMinusClb
                    | MetricId::ClbMinusPol
                    | MetricId::Kl
                    | MetricId::QSpread
                    | MetricId::P95
                    | MetricId::Cv
                    | MetricId::LateLc
                    | MetricId::Close2nd
                    | MetricId::MidLift
                    | MetricId::RuMargin
                    | MetricId::UnclampLoss
                    | MetricId::ScoringRate
                    | MetricId::SeatSkewExcess
                    | MetricId::MinHp
                    | MetricId::MaxFizzle
                    | MetricId::BtSpread
                    | MetricId::VoidLive
                    | MetricId::Ded => None,
                };
                if let Some(ch) = cv_ch {
                    se = (se * wal_feats[i].3[ch]).max(1e-4);
                }
                r_idx.push(i);
                ys.push(wal_feats[i].2[mi]);
                ses.push(se);
            }
            fit_hierarchical_ridge_from_design(
                &pooled_design,
                &r_idx,
                &ys,
                &ses,
                fp,
                metric.prior_sd(),
                metric.default_val(),
            )
        })
        .collect();

    let fit_margin_aux = |is_ec: bool| -> (HierarchicalRidgeResult, f64) {
        let gap_mi = if is_ec {
            MetricId::ExpMinusClb.index()
        } else {
            MetricId::ClbMinusPol.index()
        };
        let mut r_idx: Vec<usize> = Vec::new();
        let mut ys: Vec<f64> = Vec::new();
        let mut ses: Vec<f64> = Vec::new();
        let mut sum_gm = 0.0;
        let mut sum_gg = 0.0;
        let mut sum_mm = 0.0;
        let mut pair_cnt = 0usize;
        for (i, h) in all_wal_cells.iter().enumerate() {
            let (m_opt, m_se_opt) = if is_ec {
                (h.uncertainty.ec_margin_mean, h.uncertainty.ec_margin_se)
            } else {
                (h.uncertainty.cp_margin_mean, h.uncertainty.cp_margin_se)
            };
            if let Some(mv) = m_opt
                && mv.is_finite()
            {
                let blocks = if is_ec {
                    h.uncertainty.ec_block_count
                } else {
                    h.uncertainty.cp_block_count
                };
                let se = empirical_bayes_block_se(m_se_opt, blocks.max(1), 0.28, 0.01);
                r_idx.push(i);
                ys.push(mv);
                ses.push(se);
            }
        }
        let aux =
            fit_hierarchical_ridge_from_design(&pooled_design, &r_idx, &ys, &ses, fp, 0.25, 0.0);
        if r_idx.len() >= 12 {
            let mut obs_gm_sum = 0.0;
            let mut obs_gg_sum = 0.0;
            let mut obs_mm_sum = 0.0;
            for (i, h) in all_wal_cells.iter().enumerate() {
                let p = h.row.players.clamp(2, 6);
                let pi = p - 2;
                let (m_opt, m_se_opt, blocks, emp_corr) = if is_ec {
                    (
                        h.uncertainty.ec_margin_mean,
                        h.uncertainty.ec_margin_se,
                        h.uncertainty.ec_block_count,
                        h.uncertainty.ec_gap_margin_corr,
                    )
                } else {
                    (
                        h.uncertainty.cp_margin_mean,
                        h.uncertainty.cp_margin_se,
                        h.uncertainty.cp_block_count,
                        h.uncertainty.cp_gap_margin_corr,
                    )
                };
                let g_se = sampling_se_for_metric(gap_mi, &h.uncertainty, p);
                if let Some(mv) = m_opt
                    && mv.is_finite()
                    && g_se.is_finite()
                {
                    let m_se = empirical_bayes_block_se(m_se_opt, blocks.max(1), 0.28, 0.01);
                    let rho_obs = if let Some(r_emp) = emp_corr
                        && r_emp.is_finite()
                    {
                        let b_f = blocks.max(1) as f64;
                        let shrink = b_f / (b_f + 6.0);
                        (shrink * r_emp.clamp(0.0, 0.95) + (1.0 - shrink) * 0.82).clamp(0.0, 0.95)
                    } else {
                        0.82
                    };
                    let (pred_g, _) =
                        predict_ridge_sparse(&hier_results[gap_mi].per_p_fits[pi], &wal_feats[i].1);
                    let (pred_m, _) = predict_ridge_sparse(&aux.per_p_fits[pi], &wal_feats[i].1);
                    let rg = wal_feats[i].2[gap_mi] - pred_g;
                    let rm = mv - pred_m;
                    sum_gm += rg * rm;
                    sum_gg += rg * rg;
                    sum_mm += rm * rm;
                    obs_gm_sum += rho_obs * g_se * m_se;
                    obs_gg_sum += g_se * g_se;
                    obs_mm_sum += m_se * m_se;
                    pair_cnt += 1;
                }
            }
            sum_gm = (sum_gm - obs_gm_sum).max(0.0);
            sum_gg = (sum_gg - obs_gg_sum).max(0.0);
            sum_mm = (sum_mm - obs_mm_sum).max(0.0);
        }
        let rho = if pair_cnt >= 12 && sum_gg > 1e-8 && sum_mm > 1e-8 {
            let raw_r = (sum_gm / (sum_gg * sum_mm).sqrt()).clamp(0.0, 0.92);
            let shrink = (pair_cnt as f64) / ((pair_cnt as f64) + 16.0);
            shrink * raw_r
        } else {
            0.0
        };
        (aux, rho)
    };
    let (ec_margin_aux, ec_margin_rho) = fit_margin_aux(true);
    let (cp_margin_aux, cp_margin_rho) = fit_margin_aux(false);
    SurrogateStageOutput {
        crn_cv,
        hier_results,
        ec_margin_aux,
        ec_margin_rho,
        cp_margin_aux,
        cp_margin_rho,
    }
}
