//! Population-marginal (G-computation) posterior distributions across levels of each axis
//! within a [`MultiModeFactorSpace`] mode slice, backed by [`MultiModeSurrogate`]'s mode-local
//! fused High-target marginal surface (`mode_score_marginals`).

use super::multi_mode_bayes::MultiModeSurrogate;
use super::multi_mode_extrap::{CompanionImbalanceTracker, estimate_mode_two_way_interaction_var};
use super::multi_mode_space::{MultiModeCellId, MultiModeFactorSpace};
use super::multi_mode_sweep::MultiModeActiveMask;
use crate::error::{LabError, LabResult};

/// Population-marginal High-fidelity score posterior over all `K` levels of one axis in a mode.
#[derive(Debug, Clone, PartialEq)]
pub struct MarginalAxisPosterior {
    pub axis_name: String,
    pub level_values: Vec<String>,
    /// Marginal expected High-fidelity score `bar_x_k^T beta` for each level `0..K`
    /// (fused High-scale additive basis; adds mode shift `delta_m` only on Screen-only fits).
    pub level_means: Vec<f64>,
    /// Symmetric PSD `K x K` posterior covariance `bar_x_i^T cov_hc2 bar_x_j` using
    /// Bayesian-regularized HC2 sandwich covariance on `score_marginal`, plus a diagonal
    /// companion-imbalance interaction extrapolation term `sum_b sig_int(m,a,b)^2 ||p_bar_b - p_hat_b||^2`
    /// (`0.0` when balanced across scoped companions).
    pub cov_matrix: Vec<f64>,
    /// Number of coherent cells averaged per level `0..K`.
    pub coherent_counts: Vec<usize>,
}

/// Counts axes in `coords` whose coordinate falls outside `levels` (ignoring axes where
/// `axis_has_levels[ax]` is `false`), returning `(out_count, sole_out_axis)`.
fn companion_out_of_scope(
    coords: &[usize],
    levels: &[Vec<bool>],
    axis_has_levels: &[bool],
) -> (usize, usize) {
    let mut out_cnt = 0usize;
    let mut sole_ax = 0usize;
    for (ax_idx, &lvl) in coords.iter().enumerate() {
        if ax_idx < axis_has_levels.len()
            && axis_has_levels[ax_idx]
            && !levels
                .get(ax_idx)
                .and_then(|v| v.get(lvl))
                .copied()
                .unwrap_or(false)
        {
            out_cnt += 1;
            sole_ax = ax_idx;
        }
    }
    (out_cnt, sole_ax)
}

impl MultiModeSurrogate {
    /// Computes population-marginal (G-computation) High-fidelity score posteriors for every
    /// axis of `mode_idx` over the fused High-scale marginal support (no active-mask scoping).
    pub fn predict_marginal_axes_for_mode(
        &self,
        space: &MultiModeFactorSpace,
        mode_idx: usize,
    ) -> LabResult<Vec<MarginalAxisPosterior>> {
        self.predict_marginal_axes_for_mode_scoped(space, mode_idx, None)
    }

    /// Computes population-marginal (G-computation) High-fidelity score posteriors for every
    /// axis of `mode_idx` over that mode's local fused High-target marginal surface,
    /// optionally scoped to an active sweep mask (zero cross-mode shared-axis pooling).
    ///
    /// When `active_mask` is `Some(mask)` and `mask.is_mode_enabled(mode_idx)`:
    /// - For every companion axis `b != ax_idx`, averaged companion cells are restricted to
    ///   levels that are BOTH tested in `fused_score_obs` AND active in `mask` (falling back
    ///   to all tested levels on `b` only if zero active levels on `b` are tested).
    /// - ALL levels of `ax_idx` itself (including disabled levels) are evaluated on that scoped
    ///   companion slice so counterfactuals reflect the user's chosen chassis.
    /// - `CompanionImbalanceTracker` records observed support strictly over cells whose
    ///   companion coordinates `b != ax_idx` fall inside the scoped companion set, avoiding
    ///   artificial extrapolation penalties from disabled historical rows.
    pub fn predict_marginal_axes_for_mode_scoped(
        &self,
        space: &MultiModeFactorSpace,
        mode_idx: usize,
        active_mask: Option<&MultiModeActiveMask>,
    ) -> LabResult<Vec<MarginalAxisPosterior>> {
        let adapter = space.mode_adapter(mode_idx).ok_or_else(|| {
            LabError::InvalidFactorSpace(format!("unknown mode index {mode_idx}"))
        })?;
        let sp = adapter.space();
        let axis_count = sp.axis_count();
        let mut fused_tested: Vec<Vec<bool>> = (0..axis_count)
            .map(|ax_idx| vec![false; sp.axis(ax_idx).map_or(0, |a| a.levels.len())])
            .collect();
        for cell in self.marginal_score_obs().keys() {
            if cell.mode_idx != mode_idx {
                continue;
            }
            if let Some(coords) = sp.decode_index(cell.local_cell_idx) {
                for (ax_idx, &lvl) in coords.iter().enumerate() {
                    if let Some(slot) = fused_tested.get_mut(ax_idx).and_then(|v| v.get_mut(lvl)) {
                        *slot = true;
                    }
                }
            }
        }

        let scoped_levels: Vec<Vec<bool>> = match active_mask {
            Some(mask) if mask.is_mode_enabled(mode_idx) => {
                let mut active_levels: Vec<Vec<bool>> = (0..axis_count)
                    .map(|ax_idx| vec![false; sp.axis(ax_idx).map_or(0, |a| a.levels.len())])
                    .collect();
                for local_cell_idx in sp.enumerate_coherent_indices() {
                    let cell = MultiModeCellId {
                        mode_idx,
                        local_cell_idx,
                    };
                    if !mask.is_cell_active(cell) {
                        continue;
                    }
                    if let Some(coords) = sp.decode_index(local_cell_idx) {
                        for (ax_idx, &lvl) in coords.iter().enumerate() {
                            if let Some(slot) =
                                active_levels.get_mut(ax_idx).and_then(|v| v.get_mut(lvl))
                            {
                                *slot = true;
                            }
                        }
                    }
                }
                (0..axis_count)
                    .map(|ax_idx| {
                        let both: Vec<bool> = fused_tested[ax_idx]
                            .iter()
                            .zip(active_levels[ax_idx].iter())
                            .map(|(&t, &a)| t && a)
                            .collect();
                        if both.iter().any(|&b| b) {
                            both
                        } else {
                            fused_tested[ax_idx].clone()
                        }
                    })
                    .collect()
            }
            _ => fused_tested,
        };

        let axis_has_scoped: Vec<bool> = (0..axis_count)
            .map(|ax| scoped_levels[ax].iter().any(|&b| b))
            .collect();
        let mut imbalance = CompanionImbalanceTracker::new(sp);
        let mut unscoped_imbalance = CompanionImbalanceTracker::new(sp);
        for cell in self.marginal_score_obs().keys() {
            if cell.mode_idx != mode_idx {
                continue;
            }
            let Some(coords) = sp.decode_index(cell.local_cell_idx) else {
                continue;
            };
            let (out_cnt, sole_ax) =
                companion_out_of_scope(&coords, &scoped_levels, &axis_has_scoped);
            for (ax_idx, &lvl) in coords.iter().enumerate().take(axis_count) {
                unscoped_imbalance.record_averaged(ax_idx, lvl, &coords);
                if out_cnt == 0 || (out_cnt == 1 && sole_ax == ax_idx) {
                    imbalance.record_averaged(ax_idx, lvl, &coords);
                }
            }
        }
        self.predict_marginal_axes_with_mask(
            space,
            mode_idx,
            Some(&scoped_levels),
            Some((&imbalance, Some(&unscoped_imbalance))),
        )
    }

    pub(super) fn predict_marginal_axes_with_mask(
        &self,
        space: &MultiModeFactorSpace,
        mode_idx: usize,
        tested_levels: Option<&[Vec<bool>]>,
        imbalance: Option<(
            &CompanionImbalanceTracker,
            Option<&CompanionImbalanceTracker>,
        )>,
    ) -> LabResult<Vec<MarginalAxisPosterior>> {
        let adapter = space.mode_adapter(mode_idx).ok_or_else(|| {
            LabError::InvalidFactorSpace(format!("unknown mode index {mode_idx}"))
        })?;
        let sp = adapter.space();
        let basis = adapter.basis();
        let axis_count = sp.axis_count();
        let Some(score_fit) = self.mode_score_marginal_fit(mode_idx) else {
            return Ok((0..axis_count)
                .filter_map(|ax_idx| {
                    let ax = sp.axis(ax_idx)?;
                    let k = ax.levels.len();
                    Some(MarginalAxisPosterior {
                        axis_name: ax.name.clone(),
                        level_values: ax.levels.clone(),
                        level_means: vec![f64::NAN; k],
                        cov_matrix: vec![0.0f64; k * k],
                        coherent_counts: vec![0usize; k],
                    })
                })
                .collect());
        };
        if basis.dim() != score_fit.dim {
            return Err(LabError::DimensionMismatch {
                metric: "multi_mode_marginal".to_owned(),
                players: 0,
                model_dim: score_fit.dim,
                expected_dim: basis.dim(),
            });
        }
        let dim = score_fit.dim;

        let make_sums = || -> Vec<Vec<Vec<f64>>> {
            (0..axis_count)
                .map(|ax_idx| {
                    let n_lvls = sp.axis(ax_idx).map_or(0, |a| a.levels.len());
                    vec![vec![0.0f64; dim]; n_lvls]
                })
                .collect()
        };
        let make_counts = || -> Vec<Vec<usize>> {
            (0..axis_count)
                .map(|ax_idx| {
                    let n_lvls = sp.axis(ax_idx).map_or(0, |a| a.levels.len());
                    vec![0usize; n_lvls]
                })
                .collect()
        };

        let mut filt_sums = make_sums();
        let mut filt_counts = make_counts();
        let mut all_sums = tested_levels.map(|_| make_sums());
        let mut all_counts = tested_levels.map(|_| make_counts());
        let mut avg_tracker = imbalance.map(|_| CompanionImbalanceTracker::new(sp));

        // Precompute whether each axis has at least one scoped/tested level; axes with zero
        // scoped levels are left unconstrained so every cell remains eligible.
        let axis_has_tested: Vec<bool> = match tested_levels {
            Some(tl) => (0..axis_count)
                .map(|ax| tl.get(ax).is_some_and(|v| v.iter().any(|&b| b)))
                .collect(),
            None => vec![false; axis_count],
        };

        for cell in space.enumerate_mode_cells(mode_idx) {
            let Some(coords) = sp.decode_index(cell.local_cell_idx) else {
                continue;
            };
            let row = basis.encode_coords(&coords)?;

            let (untested_cnt, sole_untested_ax) = match tested_levels {
                Some(tl) => companion_out_of_scope(&coords, tl, &axis_has_tested),
                None => (0, 0),
            };

            for (ax_idx, &lvl) in coords.iter().enumerate() {
                if ax_idx >= axis_count || lvl >= filt_counts[ax_idx].len() {
                    continue;
                }
                if let (Some(a_sums), Some(a_cnts)) = (all_sums.as_mut(), all_counts.as_mut()) {
                    a_cnts[ax_idx][lvl] += 1;
                    let acc = &mut a_sums[ax_idx][lvl];
                    for (&col, &val) in row.idx.iter().zip(row.val.iter()) {
                        let c = usize::from(col);
                        if c < dim {
                            acc[c] += val;
                        }
                    }
                }
                if untested_cnt == 0 || (untested_cnt == 1 && sole_untested_ax == ax_idx) {
                    filt_counts[ax_idx][lvl] += 1;
                    if let Some(tr) = avg_tracker.as_mut() {
                        tr.record_averaged(ax_idx, lvl, &coords);
                    }
                    let acc = &mut filt_sums[ax_idx][lvl];
                    for (&col, &val) in row.idx.iter().zip(row.val.iter()) {
                        let c = usize::from(col);
                        if c < dim {
                            acc[c] += val;
                        }
                    }
                }
            }
        }

        let mode_delta = if self.has_high_scale_marginal() {
            0.0
        } else {
            self.mode_score_delta(mode_idx).0
        };
        let beta = &score_fit.beta;
        let cov_beta = self
            .calibrated_mode_score_marginal_cov(space, mode_idx)?
            .unwrap_or_else(|| score_fit.cov_beta.clone());
        let sig_int = if imbalance.is_some() {
            Some(estimate_mode_two_way_interaction_var(
                self, mode_idx, sp, basis, score_fit,
            )?)
        } else {
            None
        };

        let mut out = Vec::with_capacity(axis_count);
        for ax_idx in 0..axis_count {
            let Some(ax) = sp.axis(ax_idx) else {
                continue;
            };
            let k = ax.levels.len();
            let mut mean_vecs: Vec<Vec<f64>> = Vec::with_capacity(k);
            let mut level_means = vec![f64::NAN; k];
            let mut effective_counts = vec![0usize; k];
            for lvl in 0..k {
                let (cnt, mut x_bar) = if filt_counts[ax_idx][lvl] > 0 {
                    (
                        filt_counts[ax_idx][lvl],
                        std::mem::take(&mut filt_sums[ax_idx][lvl]),
                    )
                } else if let (Some(a_sums), Some(a_cnts)) =
                    (all_sums.as_mut(), all_counts.as_mut())
                {
                    (
                        a_cnts[ax_idx][lvl],
                        std::mem::take(&mut a_sums[ax_idx][lvl]),
                    )
                } else {
                    (0, std::mem::take(&mut filt_sums[ax_idx][lvl]))
                };
                effective_counts[lvl] = cnt;
                if cnt > 0 {
                    let inv = 1.0 / (cnt as f64);
                    for v in &mut x_bar {
                        *v *= inv;
                    }
                    let mut m = mode_delta;
                    for (xi, bi) in x_bar.iter().zip(beta.iter()) {
                        m += xi * bi;
                    }
                    level_means[lvl] = m;
                }
                mean_vecs.push(x_bar);
            }

            let mut cov_x: Vec<Vec<f64>> = Vec::with_capacity(k);
            for xj in &mean_vecs {
                let mut tmp = vec![0.0f64; dim];
                for (r, slot) in tmp.iter_mut().enumerate() {
                    let row_off = r * dim;
                    let mut s = 0.0;
                    for (c, &xc) in xj.iter().enumerate() {
                        if xc != 0.0 {
                            s += cov_beta[row_off + c] * xc;
                        }
                    }
                    *slot = s;
                }
                cov_x.push(tmp);
            }
            let mut cov_matrix = vec![0.0f64; k * k];
            for i in 0..k {
                for j in 0..=i {
                    let mut dot = 0.0;
                    for (xi, cxj) in mean_vecs[i].iter().zip(cov_x[j].iter()) {
                        dot += xi * cxj;
                    }
                    if i == j {
                        dot = dot.max(0.0);
                        if let (Some((obs_tr, fallback_tr)), Some(avg_tr), Some(si)) =
                            (imbalance, avg_tracker.as_ref(), sig_int.as_ref())
                            && filt_counts[ax_idx][i] > 0
                        {
                            dot += obs_tr.extrapolation_var_with_fallback(
                                fallback_tr,
                                avg_tr,
                                ax_idx,
                                i,
                                si,
                            );
                        }
                    }
                    cov_matrix[i * k + j] = dot;
                    cov_matrix[j * k + i] = dot;
                }
            }

            out.push(MarginalAxisPosterior {
                axis_name: ax.name.clone(),
                level_values: ax.levels.clone(),
                level_means,
                cov_matrix,
                coherent_counts: effective_counts,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
#[path = "multi_mode_marginals_tests.rs"]
mod tests;
