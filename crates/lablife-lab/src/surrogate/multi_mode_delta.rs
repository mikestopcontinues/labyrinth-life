//! Conjugate hierarchical residual discrepancy model (`delta_m = mu_0 + u_m`) and cell
//! observation aggregation helpers for [`super::multi_mode_bayes`].

use super::multi_mode_bayes::{MultiModeResidualOptions, MultiModeSurrogateConfig};
use super::multi_mode_space::{MultiModeCellId, MultiModeFactorSpace};
use super::ridge::{
    CholeskyStats, RidgeOptions, cholesky_invert_with_stats,
    fit_weighted_ridge_sparse_with_options, pack_csr_matrix, quad_form_sparse,
};
use super::types::{RidgeFit, SparseRow};
use crate::error::LabResult;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy)]
pub(super) struct AggregatedCell {
    w_sum: f64,
    wy_sum: f64,
}

impl AggregatedCell {
    pub(super) const fn zero() -> Self {
        Self {
            w_sum: 0.0,
            wy_sum: 0.0,
        }
    }

    pub(super) fn push(&mut self, y: f64, se: f64) {
        let safe_se = se.clamp(1e-3, 1e6);
        let w = 1.0 / (safe_se * safe_se);
        self.w_sum += w;
        self.wy_sum += w * y;
    }

    pub(super) fn mean_and_se(self) -> (f64, f64) {
        (self.wy_sum / self.w_sum, (1.0 / self.w_sum).sqrt())
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct CellObsAgg {
    pub(super) score: (f64, f64),
    pub(super) appeal: (f64, f64),
}

#[derive(Debug, Clone)]
pub(super) struct DeltaPosterior {
    /// Dimension `1 + mode_count`: `col 0` = shared grand mean `mu_0`,
    /// `col (1 + m)` = symmetric random effect `u_m` for every mode `m`.
    pub(super) fit: Option<RidgeFit>,
    pub(super) prior_sd: f64,
    pub(super) noise_floor: f64,
}

impl DeltaPosterior {
    pub(super) fn row_for_mode(mode_idx: usize) -> SparseRow {
        SparseRow {
            idx: vec![0u16, (1 + mode_idx) as u16],
            val: vec![1.0, 1.0],
        }
    }

    /// Returns epistemic mode-level discrepancy `(mean, sd)` without double-counting `prior_sd^2`
    /// (`cov_beta` already contains `Var(mu_0 | data) + prior_sd^2` for uncalibrated modes).
    pub(super) fn predict_mode(&self, mode_idx: usize) -> (f64, f64) {
        let Some(fit) = &self.fit else {
            return (0.0, self.prior_sd);
        };
        if mode_idx >= fit.dim.saturating_sub(1)
            || fit.beta.len() < fit.dim
            || fit.cov_beta.is_empty()
        {
            let mu0 = fit.beta.first().copied().unwrap_or(0.0);
            let var0 = fit.cov_beta.first().copied().unwrap_or(0.0).max(0.0);
            return (mu0, (var0 + self.prior_sd * self.prior_sd).max(1e-8).sqrt());
        }
        let row = Self::row_for_mode(mode_idx);
        let mut mean = 0.0;
        for (&i, &v) in row.idx.iter().zip(row.val.iter()) {
            mean += v * fit.beta[usize::from(i)];
        }
        let qf = quad_form_sparse(&fit.cov_beta, &row, fit.dim);
        (mean, qf.max(1e-8).sqrt())
    }
}

pub(super) fn fit_hierarchical_delta(
    pairs: &[(usize, f64, f64)],
    mode_count: usize,
    prior_sd: f64,
    noise_floor: f64,
    stats: &mut CholeskyStats,
) -> DeltaPosterior {
    if pairs.is_empty() || mode_count == 0 {
        return DeltaPosterior {
            fit: None,
            prior_sd,
            noise_floor,
        };
    }

    let d = 1 + mode_count;
    let floor2 = noise_floor * noise_floor;
    let tau2 = prior_sd * prior_sd;
    let mut xtx = vec![0.0f64; d * d];
    let mut xty = vec![0.0f64; d];
    for &(m, delta, se_d) in pairs {
        let w = 1.0 / (se_d * se_d + floor2).max(1e-6);
        let row = DeltaPosterior::row_for_mode(m);
        for (&ia, &va) in row.idx.iter().zip(row.val.iter()) {
            let a = usize::from(ia);
            xty[a] += w * va * delta;
            for (&ib, &vb) in row.idx.iter().zip(row.val.iter()) {
                xtx[a * d + usize::from(ib)] += w * va * vb;
            }
        }
    }
    xtx[0] += 1e-4;
    for m in 0..mode_count {
        let col = 1 + m;
        xtx[col * d + col] += 1.0 / tau2;
    }
    let cov_beta = cholesky_invert_with_stats(&xtx, d, stats);
    let mut beta = vec![0.0f64; d];
    for (a, slot) in beta.iter_mut().enumerate().take(d) {
        let base = a * d;
        *slot = (0..d).map(|b| cov_beta[base + b] * xty[b]).sum();
    }

    DeltaPosterior {
        fit: Some(RidgeFit {
            beta,
            cov_beta,
            tau2: floor2,
            dim: d,
            n_obs: pairs.len(),
        }),
        prior_sd,
        noise_floor,
    }
}

#[derive(Clone, Copy)]
pub(super) struct FusedScoreMarginalInput<'a> {
    pub(super) space: &'a MultiModeFactorSpace,
    pub(super) score_base: &'a RidgeFit,
    pub(super) score_delta: &'a DeltaPosterior,
    pub(super) screen_agg: &'a HashMap<MultiModeCellId, CellObsAgg>,
    pub(super) high_agg: &'a HashMap<MultiModeCellId, CellObsAgg>,
    pub(super) uses_high_as_base: bool,
    pub(super) cfg: &'a MultiModeSurrogateConfig,
    pub(super) res_opts: MultiModeResidualOptions,
}

pub(super) struct FusedScoreMarginal {
    pub(super) fit: RidgeFit,
    pub(super) obs: HashMap<MultiModeCellId, (f64, f64)>,
}

/// Builds the fused High-target score marginal surface (`score_marginal`, `fused_score_obs`)
/// leaving the Stage A `score_base` / `score_delta` acquisition models completely untouched.
///
/// - High-only (`uses_high_as_base`): reuses `score_base` and `high_agg` directly.
/// - Screen-only (`high_agg.is_empty()`): reuses `score_base` and `screen_agg` directly.
/// - Mixed-fidelity: takes `(high_mean, high_se)` for every cell in `high_agg` and shifts
///   Screen-only cells to High scale via `(screen_mean + delta_m, hypot(screen_se, delta_sd_m,
///   score_delta_noise_floor))`.
pub(super) fn build_fused_score_marginal(
    input: FusedScoreMarginalInput<'_>,
    ridge_stats: &mut CholeskyStats,
) -> LabResult<FusedScoreMarginal> {
    let FusedScoreMarginalInput {
        space,
        score_base,
        score_delta,
        screen_agg,
        high_agg,
        uses_high_as_base,
        cfg,
        res_opts,
    } = input;
    if uses_high_as_base {
        let obs = high_agg.iter().map(|(&c, a)| (c, a.score)).collect();
        return Ok(FusedScoreMarginal {
            fit: score_base.clone(),
            obs,
        });
    }
    if high_agg.is_empty() {
        let obs = screen_agg.iter().map(|(&c, a)| (c, a.score)).collect();
        return Ok(FusedScoreMarginal {
            fit: score_base.clone(),
            obs,
        });
    }

    let mut fused_obs: HashMap<MultiModeCellId, (f64, f64)> =
        HashMap::with_capacity(screen_agg.len() + high_agg.len());
    for (&cell, agg) in screen_agg {
        let (delta_m, delta_sd_m) = score_delta.predict_mode(cell.mode_idx);
        let shifted_se = agg
            .score
            .1
            .hypot(delta_sd_m)
            .hypot(cfg.score_delta_noise_floor);
        fused_obs.insert(cell, (agg.score.0 + delta_m, shifted_se));
    }
    for (&cell, agg) in high_agg {
        fused_obs.insert(cell, agg.score);
    }

    let mut fused_cells: Vec<MultiModeCellId> = fused_obs.keys().copied().collect();
    fused_cells.sort();
    let mut rows: Vec<SparseRow> = Vec::with_capacity(fused_cells.len());
    let mut ys = Vec::with_capacity(fused_cells.len());
    let mut ses = Vec::with_capacity(fused_cells.len());
    for cell in fused_cells {
        let (y, se) = fused_obs[&cell];
        rows.push(space.encode_cell(cell)?);
        ys.push(y);
        ses.push(se);
    }
    let refs: Vec<&SparseRow> = rows.iter().collect();
    let csr = pack_csr_matrix(&refs, space.dim());
    let fit = fit_weighted_ridge_sparse_with_options(
        &csr,
        &ys,
        &ses,
        RidgeOptions {
            coef_prior_sd: cfg.score_prior_sd,
            residual_init_sd: res_opts.score_residual_init_sd,
            residual_min_sd: res_opts.score_residual_min_sd,
        },
        space.main_end(),
        ridge_stats,
    );
    Ok(FusedScoreMarginal {
        fit,
        obs: fused_obs,
    })
}
