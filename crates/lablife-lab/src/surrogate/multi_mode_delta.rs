//! Conjugate hierarchical residual discrepancy model (`delta_m = mu_0 + u_m`) and cell
//! observation aggregation helpers for [`super::multi_mode_bayes`].

use super::ridge::{CholeskyStats, cholesky_invert_with_stats, quad_form_sparse};
use super::types::{RidgeFit, SparseRow};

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
