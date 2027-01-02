//! Companion-support extrapolation variance for [`super::multi_mode_marginals`].
//!
//! When a level `(a, i)` is only observed under a subset of companion levels (`p_hat_b != p_bar_b`),
//! an additive model's G-computation marginal extrapolates across undeclared two-way interactions
//! `(a, i) x (b, l)`. Under random interaction effects `gamma ~ N(0, sigma_int^2)`, the exact
//! diagonal extrapolation variance is `sum_{b != a} sigma_int(m, a, b)^2 * ||p_bar_b - p_hat_b||^2`.
//! It equals `0.0` identically on balanced designs and preserves symmetry and positive semidefiniteness.

use super::factor_space::{FactorFeatureBasis, FactorSpace};
use super::multi_mode_bayes::MultiModeSurrogate;
use super::types::RidgeFit;
use crate::error::LabResult;

/// Empirical per-mode and per-pair two-way interaction variance estimates from marginal-fit residuals.
#[derive(Debug, Clone)]
pub(super) struct TwoWayInteractionVar {
    mode_mean: f64,
    axis_count: usize,
    /// Symmetric `axis_count x axis_count` matrix storing `max(mode_mean, pair_est)`.
    pair_var: Vec<f64>,
}

impl TwoWayInteractionVar {
    pub(super) fn zero(axis_count: usize) -> Self {
        Self {
            mode_mean: 0.0,
            axis_count,
            pair_var: vec![0.0; axis_count * axis_count],
        }
    }

    pub(super) fn for_pair(&self, a: usize, b: usize) -> f64 {
        if a < self.axis_count && b < self.axis_count {
            self.pair_var[a * self.axis_count + b].max(self.mode_mean)
        } else {
            self.mode_mean
        }
    }
}

/// Estimates empirical two-way interaction variance net of within-group noise via one-way
/// random-effects ANOVA on mode-local marginal-fit residuals `r_i = y_i - x_i^T beta`.
pub(super) fn estimate_mode_two_way_interaction_var(
    surrogate: &MultiModeSurrogate,
    mode_idx: usize,
    sp: &FactorSpace,
    basis: &FactorFeatureBasis,
    marginal_fit: &RidgeFit,
) -> LabResult<TwoWayInteractionVar> {
    let ax_cnt = sp.axis_count();
    let cap_sq = (surrogate.score_prior_sd_val() * surrogate.score_prior_sd_val()) / 6.0;
    if ax_cnt < 2 || !cap_sq.is_finite() || cap_sq <= 0.0 {
        return Ok(TwoWayInteractionVar::zero(ax_cnt));
    }

    let mut cell_res: Vec<(Vec<usize>, f64)> = Vec::new();
    for (&cell, &(y, _se)) in surrogate.marginal_score_obs() {
        if cell.mode_idx != mode_idx {
            continue;
        }
        let Some(coords) = sp.decode_index(cell.local_cell_idx) else {
            continue;
        };
        let row = basis.encode_coords(&coords)?;
        let mut pred = 0.0f64;
        for (&col, &val) in row.idx.iter().zip(row.val.iter()) {
            let c = usize::from(col);
            if c < marginal_fit.beta.len() {
                pred += val * marginal_fit.beta[c];
            }
        }
        let r = y - pred;
        if r.is_finite() {
            cell_res.push((coords, r));
        }
    }

    let n_m = cell_res.len();
    if n_m < 12 {
        return Ok(TwoWayInteractionVar::zero(ax_cnt));
    }
    let grand_mean = cell_res.iter().map(|(_, r)| *r).sum::<f64>() / (n_m as f64);

    let mut pair_var = vec![0.0f64; ax_cnt * ax_cnt];
    let mut est_sum = 0.0f64;
    let mut est_cnt = 0usize;
    for a in 0..ax_cnt {
        let la = sp.axis(a).map_or(0, |ax| ax.levels.len());
        for b in (a + 1)..ax_cnt {
            let lb = sp.axis(b).map_or(0, |ax| ax.levels.len());
            if la < 2 || lb < 2 {
                continue;
            }
            let n_groups = la * lb;
            let mut sums = vec![0.0f64; n_groups];
            let mut sq_sums = vec![0.0f64; n_groups];
            let mut cnts = vec![0usize; n_groups];
            for (co, r) in &cell_res {
                let g = co[a] * lb + co[b];
                sums[g] += *r;
                sq_sums[g] += r * r;
                cnts[g] += 1;
            }
            let mut active_g = 0usize;
            let mut a_seen = vec![false; la];
            let mut b_seen = vec![false; lb];
            let mut ssb = 0.0f64;
            let mut ssw = 0.0f64;
            let mut sum_n2 = 0.0f64;
            let mut n_tot = 0usize;
            for g in 0..n_groups {
                let ng = cnts[g];
                if ng == 0 {
                    continue;
                }
                active_g += 1;
                a_seen[g / lb] = true;
                b_seen[g % lb] = true;
                let ng_f = ng as f64;
                let mg = sums[g] / ng_f;
                let diff = mg - grand_mean;
                ssb += ng_f * diff * diff;
                ssw += (sq_sums[g] - ng_f * mg * mg).max(0.0);
                sum_n2 += ng_f * ng_f;
                n_tot += ng;
            }
            let la_obs = a_seen.iter().filter(|&&b| b).count();
            let lb_obs = b_seen.iter().filter(|&&b| b).count();
            // Residuals already have intercept + main effects of both axes projected out, so exact
            // two-way interaction df is `active_g - la_obs - lb_obs + 1` (`(la-1)*(lb-1)` when full).
            let df_int_u = (active_g + 1).saturating_sub(la_obs + lb_obs);
            // Require >= 1 interaction df and >= 4 within-group residual df for stable MS_within.
            if df_int_u < 1 || active_g < 2 || n_tot < active_g + 4 {
                continue;
            }
            let df_b = (active_g - 1) as f64;
            let df_int = df_int_u as f64;
            let df_w = (n_tot - active_g) as f64;
            let ms_int = ssb / df_int;
            let ms_w = ssw / df_w;
            let n0 = (n_tot as f64 - sum_n2 / (n_tot as f64)) / df_b;
            // Conservative heuristic multiplier `df_int / (df_int - 2)` (capped at `2.0` for
            // `df_int <= 2`) reflecting finite-df variance estimation uncertainty; balanced
            // designs still yield `0.0` identically via `||p_bar - p_hat||^2 = 0`.
            let df_scale = if df_int > 2.0 {
                (df_int / (df_int - 2.0)).min(2.0)
            } else {
                2.0
            };
            let est = if n0 > 1e-6 && ms_int.is_finite() && ms_w.is_finite() {
                (((ms_int - ms_w) / n0).max(0.0) * df_scale).clamp(0.0, cap_sq)
            } else {
                0.0
            };
            pair_var[a * ax_cnt + b] = est;
            pair_var[b * ax_cnt + a] = est;
            est_sum += est;
            est_cnt += 1;
        }
    }

    let mode_mean = if est_cnt > 0 {
        (est_sum / (est_cnt as f64)).clamp(0.0, cap_sq)
    } else {
        0.0
    };
    for v in &mut pair_var {
        if *v < mode_mean {
            *v = mode_mean;
        }
    }
    Ok(TwoWayInteractionVar {
        mode_mean,
        axis_count: ax_cnt,
        pair_var,
    })
}

/// Tracks companion-axis level distributions for one set of cells (either observed base-fit
/// cells `p_hat` or averaged G-computation cells `p_bar`) to price undeclared interaction
/// extrapolation.
pub(super) struct CompanionImbalanceTracker {
    level_counts: Vec<usize>,
    counts: Vec<Vec<usize>>,
    comp: Vec<Vec<Vec<Vec<usize>>>>,
}

impl CompanionImbalanceTracker {
    pub(super) fn new(sp: &FactorSpace) -> Self {
        let level_counts: Vec<usize> = (0..sp.axis_count())
            .map(|a| sp.axis(a).map_or(0, |ax| ax.levels.len()))
            .collect();
        let counts = level_counts.iter().map(|&k| vec![0usize; k]).collect();
        let comp = level_counts
            .iter()
            .map(|&ka| {
                (0..ka)
                    .map(|_| level_counts.iter().map(|&kb| vec![0usize; kb]).collect())
                    .collect()
            })
            .collect();
        Self {
            level_counts,
            counts,
            comp,
        }
    }

    #[cfg(test)]
    pub(super) fn record_observed(&mut self, coords: &[usize]) {
        let ax_cnt = self.level_counts.len();
        for (a, &la) in coords.iter().enumerate().take(ax_cnt) {
            if la >= self.level_counts[a] {
                continue;
            }
            self.counts[a][la] += 1;
            for (b, &lb) in coords.iter().enumerate().take(ax_cnt) {
                if b != a && lb < self.level_counts[b] {
                    self.comp[a][la][b][lb] += 1;
                }
            }
        }
    }

    pub(super) fn record_averaged(&mut self, a: usize, la: usize, coords: &[usize]) {
        let ax_cnt = self.level_counts.len();
        if a >= ax_cnt || la >= self.level_counts[a] {
            return;
        }
        self.counts[a][la] += 1;
        for (b, &lb) in coords.iter().enumerate().take(ax_cnt) {
            if b != a && lb < self.level_counts[b] {
                self.comp[a][la][b][lb] += 1;
            }
        }
    }

    /// Returns `sum_{b != a} sig_int(m, a, b)^2 * ||p_bar_b - p_hat_b||_2^2` (`0.0` when balanced
    /// or when `(a, la)` has zero observed cells).
    pub(super) fn extrapolation_var_against(
        &self,
        avg: &Self,
        a: usize,
        la: usize,
        sig_int: &TwoWayInteractionVar,
    ) -> f64 {
        let n_obs = self.counts[a][la];
        let n_avg = avg.counts[a][la];
        if n_obs == 0 || n_avg == 0 {
            return 0.0;
        }
        let inv_obs = 1.0 / (n_obs as f64);
        let inv_avg = 1.0 / (n_avg as f64);
        let mut total = 0.0f64;
        for (b, &kb) in self.level_counts.iter().enumerate() {
            if b == a {
                continue;
            }
            let var_ab = sig_int.for_pair(a, b);
            if var_ab <= 0.0 {
                continue;
            }
            let mut l2_sq = 0.0f64;
            for lb in 0..kb {
                let p_bar = (avg.comp[a][la][b][lb] as f64) * inv_avg;
                let p_hat = (self.comp[a][la][b][lb] as f64) * inv_obs;
                let d = p_bar - p_hat;
                l2_sq += d * d;
            }
            total += var_ab * l2_sq;
        }
        total.max(0.0)
    }

    /// Computes extrapolation variance using in-slice support `self` when present, falling back
    /// to unscoped observed support `fallback` when `(a, la)` has zero in-slice observations so
    /// off-slice-only levels still receive honest extrapolation variance.
    pub(super) fn extrapolation_var_with_fallback(
        &self,
        fallback: Option<&Self>,
        avg: &Self,
        a: usize,
        la: usize,
        sig_int: &TwoWayInteractionVar,
    ) -> f64 {
        if self.counts[a][la] > 0 {
            self.extrapolation_var_against(avg, a, la, sig_int)
        } else if let Some(fb) = fallback {
            fb.extrapolation_var_against(avg, a, la, sig_int)
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surrogate::FactorAxisSpec;

    #[test]
    fn balanced_companion_support_has_zero_extrapolation_penalty() {
        let sp = FactorSpace::try_new(vec![
            FactorAxisSpec {
                name: "a".to_owned(),
                levels: vec!["a0".to_owned(), "a1".to_owned()],
            },
            FactorAxisSpec {
                name: "b".to_owned(),
                levels: vec!["b0".to_owned(), "b1".to_owned(), "b2".to_owned()],
            },
        ])
        .unwrap_or_else(|e| unreachable!("{e}"));
        let mut obs = CompanionImbalanceTracker::new(&sp);
        let mut avg = CompanionImbalanceTracker::new(&sp);
        for la in 0..2 {
            for lb in 0..3 {
                obs.record_observed(&[la, lb]);
                avg.record_averaged(0, la, &[la, lb]);
                avg.record_averaged(1, lb, &[la, lb]);
            }
        }
        let sig = TwoWayInteractionVar {
            mode_mean: 4.0,
            axis_count: 2,
            pair_var: vec![4.0; 4],
        };
        assert_eq!(obs.extrapolation_var_against(&avg, 0, 0, &sig), 0.0);
        assert_eq!(obs.extrapolation_var_against(&avg, 0, 1, &sig), 0.0);

        // Observing `a1` only at `b1` yields exact `||p_bar - p_hat||^2 = 2/3`.
        let mut obs_imb = CompanionImbalanceTracker::new(&sp);
        for lb in 0..3 {
            obs_imb.record_observed(&[0, lb]);
        }
        obs_imb.record_observed(&[1, 1]);
        assert_eq!(obs_imb.extrapolation_var_against(&avg, 0, 0, &sig), 0.0);
        let pen = obs_imb.extrapolation_var_against(&avg, 0, 1, &sig);
        assert!((pen - 4.0 * (2.0 / 3.0)).abs() < 1e-12, "pen={pen}");
    }
}
