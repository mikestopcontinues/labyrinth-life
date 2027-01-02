//! Population-marginal (G-computation) posterior distributions across levels of each axis
//! within a [`MultiModeFactorSpace`] mode slice, backed by [`MultiModeSurrogate`].

use super::multi_mode_bayes::MultiModeSurrogate;
use super::multi_mode_extrap::{CompanionImbalanceTracker, estimate_mode_two_way_interaction_var};
use super::multi_mode_space::MultiModeFactorSpace;
use crate::error::{LabError, LabResult};

/// Population-marginal High-fidelity score posterior over all `K` levels of one axis in a mode.
#[derive(Debug, Clone, PartialEq)]
pub struct MarginalAxisPosterior {
    pub axis_name: String,
    pub level_values: Vec<String>,
    /// Marginal expected High-fidelity score `bar_x_k^T beta + delta_m` for each level `0..K`
    /// (Screen-scale additive basis plus mode shift `delta_m` on mixed-fidelity fits).
    pub level_means: Vec<f64>,
    /// Symmetric PSD `K x K` posterior covariance `bar_x_i^T cov_hc2 bar_x_j` using
    /// Bayesian-regularized HC2 sandwich covariance on `score_base`, plus a diagonal
    /// companion-imbalance interaction extrapolation term `sum_b sig_int(m,a,b)^2 ||p_bar_b - p_hat_b||^2`
    /// (`0.0` when balanced across companions). Assumes an additive + declared-interactions model.
    pub cov_matrix: Vec<f64>,
    /// Number of coherent cells averaged per level `0..K`.
    pub coherent_counts: Vec<usize>,
}

impl MultiModeSurrogate {
    /// Computes population-marginal (G-computation) High-fidelity score posteriors for every
    /// axis of `mode_idx` in a single pass over that mode's coherent cells.
    ///
    /// Companion axes are automatically restricted to levels present in `self.base_fit_cells()`
    /// (exact support of `score_base`: `screen_cells` in mixed-fidelity fits, `high_cells` in
    /// High-only fits) so untested or non-base-fit companion levels and their unestimated
    /// interaction columns never inject prior shrinkage or variance inflation into well-tested
    /// axes.
    ///
    /// **Invariant:** Because every cell in `self.base_fit_cells()` is coherent and marks all
    /// of its own axis coordinates as tested, every base-tested level `(ax, lvl)` is guaranteed
    /// to have `filt_counts[ax][lvl] >= 1` even under arbitrary `forbidden_pairs`. Per-level
    /// fallback to all coherent cells can therefore trigger ONLY for a non-base-tested level
    /// (leaving every base-tested level mean and the entire base-tested covariance submatrix
    /// completely isolated and unchanged, while preserving a valid PSD `X_bar Cov X_bar^T`
    /// matrix across all `K` levels).
    pub fn predict_marginal_axes_for_mode(
        &self,
        space: &MultiModeFactorSpace,
        mode_idx: usize,
    ) -> LabResult<Vec<MarginalAxisPosterior>> {
        let adapter = space.mode_adapter(mode_idx).ok_or_else(|| {
            LabError::InvalidFactorSpace(format!("unknown mode index {mode_idx}"))
        })?;
        let sp = adapter.space();
        let axis_count = sp.axis_count();
        let mut base_tested: Vec<Vec<bool>> = (0..axis_count)
            .map(|ax_idx| vec![false; sp.axis(ax_idx).map_or(0, |a| a.levels.len())])
            .collect();
        let mut imbalance = CompanionImbalanceTracker::new(sp);
        for cell in self.base_fit_cells() {
            if cell.mode_idx != mode_idx {
                continue;
            }
            if let Some(coords) = sp.decode_index(cell.local_cell_idx) {
                imbalance.record_observed(&coords);
                for (ax_idx, &lvl) in coords.iter().enumerate() {
                    if let Some(slot) = base_tested.get_mut(ax_idx).and_then(|v| v.get_mut(lvl)) {
                        *slot = true;
                    }
                }
            }
        }
        self.predict_marginal_axes_with_mask(space, mode_idx, Some(&base_tested), Some(&imbalance))
    }

    fn predict_marginal_axes_with_mask(
        &self,
        space: &MultiModeFactorSpace,
        mode_idx: usize,
        tested_levels: Option<&[Vec<bool>]>,
        imbalance: Option<&CompanionImbalanceTracker>,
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

        // Precompute whether each axis has at least one tested level; axes with zero tested
        // levels are left unconstrained so every cell remains eligible.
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
            let row = space.encode_cell(cell)?;

            // O(1) companion check: a cell has all OTHER axes tested iff `untested_cnt == 0`
            // or (`untested_cnt == 1` and the sole untested axis is `ax_idx` itself).
            let mut untested_cnt = 0usize;
            let mut sole_untested_ax = 0usize;
            if let Some(tl) = tested_levels {
                for (ax_idx, &lvl) in coords.iter().enumerate() {
                    if ax_idx < axis_count
                        && axis_has_tested[ax_idx]
                        && !tl
                            .get(ax_idx)
                            .and_then(|v| v.get(lvl))
                            .copied()
                            .unwrap_or(false)
                    {
                        untested_cnt += 1;
                        sole_untested_ax = ax_idx;
                    }
                }
            }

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

        let mode_delta = if self.uses_high_as_base() {
            0.0
        } else {
            self.mode_score_delta(mode_idx).0
        };
        let beta = &score_base.beta;
        let cov_beta = self.calibrated_score_marginal_cov(space)?;
        let sig_int = if imbalance.is_some() {
            Some(estimate_mode_two_way_interaction_var(
                self, space, mode_idx, sp,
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

            // Compute `K x K` covariance `C[i, j] = x_bar_i^T cov_hc2 x_bar_j` plus diagonal
            // companion-imbalance interaction extrapolation variance (zero when balanced).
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
                        if let (Some(obs_tr), Some(avg_tr), Some(si)) =
                            (imbalance, avg_tracker.as_ref(), sig_int.as_ref())
                            && filt_counts[ax_idx][i] > 0
                        {
                            dot += obs_tr.extrapolation_var_against(avg_tr, ax_idx, i, si);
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

    fn make_patron_like_spec(with_forbidden: bool) -> MultiModeSpaceSpec {
        let mut motion_levels = vec!["rotate".to_owned(), "wander".to_owned()];
        let mut selfie_levels = vec!["false".to_owned(), "true".to_owned()];
        let mut forbidden_pairs = Vec::new();
        if with_forbidden {
            motion_levels.push("legacy".to_owned());
            selfie_levels.push("legacy-only".to_owned());
            // `motion = legacy` is ONLY coherent when `selfie = legacy-only` (untested).
            forbidden_pairs.push((
                "motion".to_owned(),
                "legacy".to_owned(),
                "selfie".to_owned(),
                "false".to_owned(),
            ));
            forbidden_pairs.push((
                "motion".to_owned(),
                "legacy".to_owned(),
                "selfie".to_owned(),
                "true".to_owned(),
            ));
        }
        MultiModeSpaceSpec {
            modes: vec![ModeSliceSpec {
                mode_id: "patron-tour".to_owned(),
                space: SoloFactorSpaceSpec {
                    axes: vec![
                        FactorAxisSpec {
                            name: "motion".to_owned(),
                            levels: motion_levels,
                        },
                        FactorAxisSpec {
                            name: "selfie".to_owned(),
                            levels: selfie_levels,
                        },
                        FactorAxisSpec {
                            name: "deck".to_owned(),
                            levels: vec![
                                "20".to_owned(),
                                "22".to_owned(),
                                "24".to_owned(),
                                "26".to_owned(),
                                "28".to_owned(),
                                "30".to_owned(),
                            ],
                        },
                    ],
                    forbidden_pairs,
                    interactions: vec![(
                        "motion".to_owned(),
                        "wander".to_owned(),
                        "selfie".to_owned(),
                        "true".to_owned(),
                    )],
                },
            }],
            shared_axes: Vec::new(),
        }
    }

    fn mk_obs(
        cell: super::super::multi_mode_space::MultiModeCellId,
        fidelity: EvalFidelity,
        score: f64,
        score_se: f64,
    ) -> MultiModeObservation {
        MultiModeObservation {
            cell,
            fidelity,
            score,
            score_se,
            appeal: 7.3,
            appeal_se: 0.05,
        }
    }

    fn contrast_var_01(post: &MarginalAxisPosterior) -> f64 {
        let k = post.level_values.len();
        post.cov_matrix[0] + post.cov_matrix[k + 1] - 2.0 * post.cov_matrix[1]
    }

    #[test]
    fn high_only_fit_derives_base_support_and_eliminates_untested_variance() {
        let space = MultiModeFactorSpace::try_new(&make_patron_like_spec(false))
            .unwrap_or_else(|e| unreachable!("{e}"));
        let obs: Vec<_> = space
            .enumerate_mode_cells(0)
            .into_iter()
            .filter_map(|cell| {
                let lvls = space.cell_axis_levels(cell).ok()?;
                (lvls.get("selfie").map(String::as_str) == Some("false")).then(|| {
                    let s = if lvls.get("motion").map(String::as_str) == Some("wander") {
                        84.0
                    } else {
                        78.0
                    };
                    mk_obs(cell, EvalFidelity::High, s, 0.5)
                })
            })
            .collect();
        let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
            .unwrap_or_else(|e| unreachable!("{e}"));
        let v_unfilt = contrast_var_01(
            &surr
                .predict_marginal_axes_with_mask(&space, 0, None, None)
                .unwrap_or_else(|e| unreachable!("{e}"))[0],
        );
        let v_filt = contrast_var_01(
            &surr
                .predict_marginal_axes_for_mode(&space, 0)
                .unwrap_or_else(|e| unreachable!("{e}"))[0],
        );
        assert!(
            v_filt < v_unfilt * 0.75,
            "High-only fit should exclude untested companions (filt={v_filt}, unfilt={v_unfilt})"
        );
    }

    #[test]
    fn mixed_fidelity_excludes_high_only_companion_not_in_screen_base_fit() {
        let space = MultiModeFactorSpace::try_new(&make_patron_like_spec(false))
            .unwrap_or_else(|e| unreachable!("{e}"));
        let mut obs = Vec::new();
        for cell in space.enumerate_mode_cells(0) {
            let lvls = space
                .cell_axis_levels(cell)
                .unwrap_or_else(|e| unreachable!("{e}"));
            let (selfie, motion, deck) = (
                lvls.get("selfie").map(String::as_str),
                lvls.get("motion").map(String::as_str),
                lvls.get("deck").map(String::as_str),
            );
            let score = if motion == Some("wander") { 84.0 } else { 78.0 };
            if selfie == Some("false") {
                obs.push(mk_obs(cell, EvalFidelity::Screen, score, 0.6));
                if deck == Some("24") {
                    obs.push(mk_obs(cell, EvalFidelity::High, score + 2.0, 0.4));
                }
            } else if selfie == Some("true") && motion == Some("wander") && deck == Some("24") {
                // High-only cell on `selfie = true` (never entered `score_base`).
                obs.push(mk_obs(cell, EvalFidelity::High, 86.0, 0.4));
            }
        }
        let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
            .unwrap_or_else(|e| unreachable!("{e}"));
        let naive_all_measured = vec![vec![true, true], vec![true, true], vec![true; 6]];
        let v_inflated = contrast_var_01(
            &surr
                .predict_marginal_axes_with_mask(&space, 0, Some(&naive_all_measured), None)
                .unwrap_or_else(|e| unreachable!("{e}"))[0],
        );
        let v_base = contrast_var_01(
            &surr
                .predict_marginal_axes_for_mode(&space, 0)
                .unwrap_or_else(|e| unreachable!("{e}"))[0],
        );
        assert!(
            v_base < v_inflated * 0.75,
            "mixed-fidelity base support must ignore High-only companions (base={v_base}, inflated={v_inflated})"
        );
    }

    #[test]
    fn forbidden_pair_fallback_isolates_tested_submatrix_and_avoids_nan() {
        let space = MultiModeFactorSpace::try_new(&make_patron_like_spec(true))
            .unwrap_or_else(|e| unreachable!("{e}"));
        let obs: Vec<_> = space
            .enumerate_mode_cells(0)
            .into_iter()
            .filter_map(|cell| {
                let lvls = space.cell_axis_levels(cell).ok()?;
                let (selfie, motion) = (
                    lvls.get("selfie").map(String::as_str),
                    lvls.get("motion").map(String::as_str),
                );
                (selfie == Some("false") && motion != Some("legacy")).then(|| {
                    let s = if motion == Some("wander") { 85.0 } else { 77.0 };
                    mk_obs(cell, EvalFidelity::Screen, s, 0.6)
                })
            })
            .collect();
        let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
            .unwrap_or_else(|e| unreachable!("{e}"));
        let posts = surr
            .predict_marginal_axes_for_mode(&space, 0)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let motion = &posts[0];
        assert_eq!(motion.level_values, vec!["rotate", "wander", "legacy"]);
        assert_eq!(motion.coherent_counts, vec![6, 6, 6]);
        assert!(motion.level_means.iter().all(|m| m.is_finite()));
        // Exact Ridge marginal over the 6 tested `(lvl, selfie=false, deck)` cells proves
        // `legacy`'s per-level fallback never contaminates the tested means or 2x2 covariance.
        let base_fit = surr.score_base_fit();
        let delta_m = surr.mode_score_delta(0).0;
        let mut exact_xbars = Vec::new();
        for (lvl_idx, lvl_name) in ["rotate", "wander"].iter().enumerate() {
            let mut xbar = vec![0.0f64; base_fit.dim];
            for cell in space.enumerate_mode_cells(0) {
                let lvls = space
                    .cell_axis_levels(cell)
                    .unwrap_or_else(|e| unreachable!("{e}"));
                if lvls.get("selfie").map(String::as_str) == Some("false")
                    && lvls.get("motion").map(String::as_str) == Some(*lvl_name)
                {
                    let row = space
                        .encode_cell(cell)
                        .unwrap_or_else(|e| unreachable!("{e}"));
                    for (&c, &v) in row.idx.iter().zip(row.val.iter()) {
                        xbar[usize::from(c)] += v / 6.0;
                    }
                }
            }
            let exact_mean = delta_m
                + xbar
                    .iter()
                    .zip(&base_fit.beta)
                    .map(|(x, b)| x * b)
                    .sum::<f64>();
            assert!((motion.level_means[lvl_idx] - exact_mean).abs() < 1e-11);
            exact_xbars.push(xbar);
        }
        let k = motion.level_values.len();
        let expected_cov_beta = surr
            .calibrated_score_marginal_cov(&space)
            .unwrap_or_else(|e| unreachable!("{e}"));
        for i in 0..2 {
            for j in 0..2 {
                let expected_cov: f64 = (0..base_fit.dim)
                    .map(|r| {
                        (0..base_fit.dim)
                            .map(|c| {
                                exact_xbars[i][r]
                                    * expected_cov_beta[r * base_fit.dim + c]
                                    * exact_xbars[j][c]
                            })
                            .sum::<f64>()
                    })
                    .sum();
                assert!((motion.cov_matrix[i * k + j] - expected_cov).abs() < 1e-11);
            }
        }
        let v_tested = contrast_var_01(motion);
        let v_unfilt = contrast_var_01(
            &surr
                .predict_marginal_axes_with_mask(&space, 0, None, None)
                .unwrap_or_else(|e| unreachable!("{e}"))[0],
        );
        assert!(
            v_tested < v_unfilt * 0.85,
            "tested submatrix must stay isolated (tested={v_tested}, unfilt={v_unfilt})"
        );
    }
}
