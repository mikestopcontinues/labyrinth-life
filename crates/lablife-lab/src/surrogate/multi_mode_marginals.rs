//! Population-marginal (G-computation) posterior distributions across levels of each axis
//! within a [`MultiModeFactorSpace`] mode slice, backed by [`MultiModeSurrogate`].

use super::multi_mode_bayes::MultiModeSurrogate;
use super::multi_mode_space::MultiModeFactorSpace;
use crate::error::{LabError, LabResult};

/// Population-marginal High-fidelity score posterior over all `K` levels of one axis in a mode.
#[derive(Debug, Clone, PartialEq)]
pub struct MarginalAxisPosterior {
    pub axis_name: String,
    pub level_values: Vec<String>,
    /// Marginal expected High-fidelity score `bar_x_k^T beta + delta_m` for each level `0..K`.
    pub level_means: Vec<f64>,
    /// Symmetric `K x K` epistemic posterior covariance `bar_x_i^T cov_beta bar_x_j`.
    pub cov_matrix: Vec<f64>,
    /// Number of coherent cells averaged per level `0..K`.
    pub coherent_counts: Vec<usize>,
}

impl MultiModeSurrogate {
    /// Computes exact population-marginal (G-computation) High-fidelity score posteriors for
    /// every axis of `mode_idx` in a single pass over that mode's coherent cells.
    pub fn predict_marginal_axes_for_mode(
        &self,
        space: &MultiModeFactorSpace,
        mode_idx: usize,
    ) -> LabResult<Vec<MarginalAxisPosterior>> {
        let score_base = self.score_base_fit();
        if space.dim() != score_base.dim {
            return Err(LabError::DimensionMismatch {
                metric: "multi_mode_surrogate".to_owned(),
                players: 0,
                model_dim: score_base.dim,
                expected_dim: space.dim(),
            });
        }
        let adapter = space.mode_adapter(mode_idx).ok_or_else(|| {
            LabError::InvalidFactorSpace(format!("unknown mode index {mode_idx}"))
        })?;
        let sp = adapter.space();
        let dim = score_base.dim;
        let axis_count = sp.axis_count();

        let mut sums: Vec<Vec<Vec<f64>>> = (0..axis_count)
            .map(|ax_idx| {
                let n_lvls = sp.axis(ax_idx).map_or(0, |a| a.levels.len());
                vec![vec![0.0f64; dim]; n_lvls]
            })
            .collect();
        let mut counts: Vec<Vec<usize>> = (0..axis_count)
            .map(|ax_idx| {
                let n_lvls = sp.axis(ax_idx).map_or(0, |a| a.levels.len());
                vec![0usize; n_lvls]
            })
            .collect();

        for cell in space.enumerate_mode_cells(mode_idx) {
            let Some(coords) = sp.decode_index(cell.local_cell_idx) else {
                continue;
            };
            let row = space.encode_cell(cell)?;
            for (ax_idx, &lvl) in coords.iter().enumerate() {
                if ax_idx >= axis_count || lvl >= counts[ax_idx].len() {
                    continue;
                }
                counts[ax_idx][lvl] += 1;
                let acc = &mut sums[ax_idx][lvl];
                for (&col, &val) in row.idx.iter().zip(row.val.iter()) {
                    let c = usize::from(col);
                    if c < dim {
                        acc[c] += val;
                    }
                }
            }
        }

        let mode_delta = if self.uses_high_as_base() {
            0.0
        } else {
            self.mode_score_delta(mode_idx).0
        };
        let beta = &score_base.beta;
        let cov_beta = &score_base.cov_beta;

        let mut out = Vec::with_capacity(axis_count);
        for ax_idx in 0..axis_count {
            let Some(ax) = sp.axis(ax_idx) else {
                continue;
            };
            let k = ax.levels.len();
            let mut mean_vecs: Vec<Vec<f64>> = Vec::with_capacity(k);
            let mut level_means = vec![f64::NAN; k];
            for lvl in 0..k {
                let cnt = counts[ax_idx][lvl];
                let mut x_bar = std::mem::take(&mut sums[ax_idx][lvl]);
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

            // Compute `K x K` covariance `C[i, j] = x_bar_i^T cov_beta x_bar_j`.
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
                coherent_counts: std::mem::take(&mut counts[ax_idx]),
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surrogate::{
        EvalFidelity, FactorAxisSpec, ModeSliceSpec, MultiModeCellId, MultiModeObservation,
        MultiModeSpaceSpec, MultiModeSurrogateConfig, SoloFactorSpaceSpec,
        fit_multi_mode_surrogate,
    };

    fn test_space() -> MultiModeFactorSpace {
        let spec = MultiModeSpaceSpec {
            modes: vec![ModeSliceSpec {
                mode_id: "m1".to_owned(),
                space: SoloFactorSpaceSpec {
                    axes: vec![
                        FactorAxisSpec {
                            name: "primary".to_owned(),
                            levels: vec!["bad".to_owned(), "mid".to_owned(), "good".to_owned()],
                        },
                        FactorAxisSpec {
                            name: "companion".to_owned(),
                            levels: vec!["low".to_owned(), "high".to_owned()],
                        },
                        FactorAxisSpec {
                            name: "nuisance".to_owned(),
                            levels: vec!["n0".to_owned(), "n1".to_owned(), "n2".to_owned()],
                        },
                    ],
                    forbidden_pairs: Vec::new(),
                    interactions: Vec::new(),
                },
            }],
            shared_axes: Vec::new(),
        };
        MultiModeFactorSpace::try_new(&spec).unwrap_or_else(|e| unreachable!("valid space: {e}"))
    }

    #[test]
    fn marginal_axis_posterior_recovers_unconfounded_order_and_tight_covariance() {
        let space = test_space();
        let mut obs = Vec::new();
        // Confounded observation design: `bad` only paired with `high` (+10 companion),
        // while `good` and `mid` are measured with both companions across 3 nuisance levels
        // (15 observed cells >= 12 so empirical-Bayes LOO updates `tau2`).
        // True primary effects: bad=0, mid=4, good=8.
        for cell in space.enumerate_mode_cells(0) {
            let levels = space
                .cell_axis_levels(cell)
                .unwrap_or_else(|e| unreachable!("valid cell: {e}"));
            let p_eff = match levels.get("primary").map(String::as_str) {
                Some("good") => 8.0,
                Some("mid") => 4.0,
                _ => 0.0,
            };
            let c_eff = match levels.get("companion").map(String::as_str) {
                Some("high") => 10.0,
                _ => 0.0,
            };
            if levels.get("primary").map(String::as_str) == Some("bad")
                && levels.get("companion").map(String::as_str) == Some("low")
            {
                continue;
            }
            obs.push(MultiModeObservation {
                cell: MultiModeCellId {
                    mode_idx: 0,
                    local_cell_idx: cell.local_cell_idx,
                },
                fidelity: EvalFidelity::High,
                score: 70.0 + p_eff + c_eff,
                score_se: 0.5,
                appeal: 7.2,
                appeal_se: 0.05,
            });
        }
        let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
            .unwrap_or_else(|e| unreachable!("fit: {e}"));
        let axes = surr
            .predict_marginal_axes_for_mode(&space, 0)
            .unwrap_or_else(|e| unreachable!("marginals: {e}"));
        assert_eq!(axes.len(), 3);
        let prim = &axes[0];
        assert_eq!(prim.axis_name, "primary");
        assert_eq!(prim.coherent_counts, vec![6, 6, 6]);
        assert!(
            prim.level_means[2] > prim.level_means[1] + 2.0,
            "good ({}) should beat mid ({})",
            prim.level_means[2],
            prim.level_means[1]
        );
        assert!(
            prim.level_means[1] > prim.level_means[0] + 2.0,
            "mid ({}) should beat bad ({}) despite bad having higher raw average (80 vs 79)",
            prim.level_means[1],
            prim.level_means[0]
        );
        // Contrast variance between `good` (idx 2) and `bad` (idx 0) must be strictly positive,
        // finite, and strictly smaller than the single-level prior variance (`score_prior_sd^2 = 400`).
        let k = 3;
        let var_gb = prim.cov_matrix[2 * k + 2] + prim.cov_matrix[0] - 2.0 * prim.cov_matrix[2 * k];
        assert!(
            var_gb.is_finite() && var_gb > 0.0 && var_gb < 100.0,
            "expected finite contrast variance in (0, 100), got {var_gb}"
        );
    }
}
