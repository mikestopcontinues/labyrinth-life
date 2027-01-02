//! Multi-fidelity block-structured Bayesian surrogate over [`MultiModeFactorSpace`].
//!
//! Fits CSR weighted ridge surfaces for primary `score` and `appeal` plus a permutation-symmetric
//! conjugate hierarchical residual discrepancy model (`delta_m = mu_0 + u_m` across all modes
//! `m = 0..M`) so systematic `Screen -> High` inversions (e.g. `AZ < Club32`) are corrected
//! automatically once calibration pairs arrive.

use super::multi_mode_delta::{
    AggregatedCell, CellObsAgg, DeltaPosterior, FusedScoreMarginalInput,
    build_fused_score_marginal, fit_hierarchical_delta,
};
use super::multi_mode_space::{MultiModeCellId, MultiModeFactorSpace};
use super::ridge::{
    CholeskyStats, RidgeOptions, fit_weighted_ridge_sparse_with_options, pack_csr_matrix,
    predict_ridge_sparse, regularized_hc2_cov_sparse,
};
use super::types::{RidgeFit, SparseRow};
use crate::error::{LabError, LabResult};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Evaluation fidelity tier inside the 2-stage multi-fidelity pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EvalFidelity {
    Screen,
    High,
}

/// One measured cell observation at either [`EvalFidelity::Screen`] or [`EvalFidelity::High`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiModeObservation {
    pub cell: MultiModeCellId,
    pub fidelity: EvalFidelity,
    pub score: f64,
    pub score_se: f64,
    pub appeal: f64,
    pub appeal_se: f64,
}

/// Prior hyperparameters for [`fit_multi_mode_surrogate`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiModeSurrogateConfig {
    pub score_prior_sd: f64,
    pub appeal_prior_sd: f64,
    pub score_delta_prior_sd: f64,
    pub appeal_delta_prior_sd: f64,
    pub score_delta_noise_floor: f64,
    pub appeal_delta_noise_floor: f64,
}

impl Default for MultiModeSurrogateConfig {
    fn default() -> Self {
        Self {
            score_prior_sd: 20.0,
            appeal_prior_sd: 0.80,
            score_delta_prior_sd: 15.0,
            appeal_delta_prior_sd: 0.60,
            score_delta_noise_floor: 2.25,
            appeal_delta_noise_floor: 0.09,
        }
    }
}

/// Posterior High-fidelity prediction and multi-fidelity discrepancy components for one cell.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CellPosterior {
    pub cell: MultiModeCellId,
    pub score_mean: f64,
    pub score_sd: f64,
    pub appeal_mean: f64,
    pub appeal_sd: f64,
    /// Reducible Stage A base posterior SD (excluding Stage A->B discrepancy uncertainty).
    pub base_score_sd: f64,
    pub base_appeal_sd: f64,
    pub score_delta_mean: f64,
    pub score_delta_sd: f64,
    pub appeal_delta_mean: f64,
    pub appeal_delta_sd: f64,
    pub has_screen: bool,
    pub has_high: bool,
}

/// Opt-in residual variance calibration overrides decoupling coefficient L2 regularization
/// from cell-level residual variance estimation (`tau2`) during surrogate fitting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiModeResidualOptions {
    pub score_residual_init_sd: Option<f64>,
    pub score_residual_min_sd: Option<f64>,
    pub appeal_residual_init_sd: Option<f64>,
    pub appeal_residual_min_sd: Option<f64>,
}

/// Fitted multi-fidelity surrogate over a [`MultiModeFactorSpace`].
#[derive(Debug, Clone)]
pub struct MultiModeSurrogate {
    score_base: RidgeFit,
    score_marginal: RidgeFit,
    appeal_base: RidgeFit,
    score_delta: DeltaPosterior,
    appeal_delta: DeltaPosterior,
    screen_cells: HashSet<MultiModeCellId>,
    high_cells: HashSet<MultiModeCellId>,
    screen_agg: HashMap<MultiModeCellId, CellObsAgg>,
    high_agg: HashMap<MultiModeCellId, CellObsAgg>,
    fused_score_obs: HashMap<MultiModeCellId, (f64, f64)>,
    pair_counts_by_mode: Vec<usize>,
    uses_high_as_base: bool,
    score_prior_sd: f64,
    ridge_stats: CholeskyStats,
}

fn validate_positive_finite(name: &str, v: f64) -> LabResult<()> {
    let v2 = v * v;
    if !v.is_finite() || v <= 0.0 || !v2.is_finite() || v2 <= 0.0 {
        return Err(LabError::InvalidFactorSpace(format!(
            "{name} must be finite and > 0 with finite non-zero variance, got {v}"
        )));
    }
    Ok(())
}

fn validate_non_negative_finite_sq(name: &str, v: f64) -> LabResult<()> {
    if !v.is_finite() || v < 0.0 || !(v * v).is_finite() {
        return Err(LabError::InvalidFactorSpace(format!(
            "{name} must be finite and >= 0 with finite square, got {v}"
        )));
    }
    Ok(())
}

fn eb_screen_posterior(
    ridge_mean: f64,
    ridge_var: f64,
    tau2: f64,
    direct: Option<(f64, f64)>,
) -> (f64, f64) {
    let Some((y_screen, se_screen)) = direct else {
        return (ridge_mean, ridge_var.max(0.0).sqrt());
    };
    let qf_screen = (ridge_var - tau2).max(0.0);
    let safe_tau2 = tau2.max(1e-12);
    let se2 = se_screen * se_screen;
    let k = safe_tau2 / (safe_tau2 + se2);
    let one_minus_k = 1.0 - k;
    let post_mean = ridge_mean + k * (y_screen - ridge_mean);
    let post_var = one_minus_k * one_minus_k * qf_screen + one_minus_k * safe_tau2;
    (post_mean, post_var.max(0.0).sqrt())
}

/// Fits the Stage A (`Screen`) CSR weighted ridge models plus the Stage A->B hierarchical
/// residual discrepancy model (`delta = High - Screen`) using default production variance floors.
pub fn fit_multi_mode_surrogate(
    space: &MultiModeFactorSpace,
    observations: &[MultiModeObservation],
    cfg: &MultiModeSurrogateConfig,
) -> LabResult<MultiModeSurrogate> {
    fit_multi_mode_surrogate_with_options(
        space,
        observations,
        cfg,
        MultiModeResidualOptions::default(),
    )
}

/// Opt-in variant of [`fit_multi_mode_surrogate`] accepting decoupled residual variance bounds
/// (`tau2`) without altering the default coefficient L2 regularization prior.
pub fn fit_multi_mode_surrogate_with_options(
    space: &MultiModeFactorSpace,
    observations: &[MultiModeObservation],
    cfg: &MultiModeSurrogateConfig,
    res_opts: MultiModeResidualOptions,
) -> LabResult<MultiModeSurrogate> {
    validate_positive_finite("score_prior_sd", cfg.score_prior_sd)?;
    validate_positive_finite("appeal_prior_sd", cfg.appeal_prior_sd)?;
    validate_positive_finite("score_delta_prior_sd", cfg.score_delta_prior_sd)?;
    validate_positive_finite("appeal_delta_prior_sd", cfg.appeal_delta_prior_sd)?;
    validate_non_negative_finite_sq("score_delta_noise_floor", cfg.score_delta_noise_floor)?;
    validate_non_negative_finite_sq("appeal_delta_noise_floor", cfg.appeal_delta_noise_floor)?;
    for (name, v) in [
        ("score_residual_init_sd", res_opts.score_residual_init_sd),
        ("score_residual_min_sd", res_opts.score_residual_min_sd),
        ("appeal_residual_init_sd", res_opts.appeal_residual_init_sd),
        ("appeal_residual_min_sd", res_opts.appeal_residual_min_sd),
    ] {
        if let Some(sd) = v {
            validate_positive_finite(name, sd)?;
        }
    }

    let mut screen_map: HashMap<MultiModeCellId, (AggregatedCell, AggregatedCell)> = HashMap::new();
    let mut high_map: HashMap<MultiModeCellId, (AggregatedCell, AggregatedCell)> = HashMap::new();

    for obs in observations {
        if !space.is_valid_cell(obs.cell) {
            return Err(LabError::InvalidFactorSpace(format!(
                "observation cell ({}, {}) is invalid or incoherent",
                obs.cell.mode_idx, obs.cell.local_cell_idx
            )));
        }
        if !obs.score.is_finite()
            || !obs.score_se.is_finite()
            || !obs.appeal.is_finite()
            || !obs.appeal_se.is_finite()
            || obs.score_se < 0.0
            || obs.appeal_se < 0.0
        {
            return Err(LabError::InvalidFactorSpace(
                "observation contains non-finite values or negative SE".to_owned(),
            ));
        }
        let target = match obs.fidelity {
            EvalFidelity::Screen => &mut screen_map,
            EvalFidelity::High => &mut high_map,
        };
        let entry = target
            .entry(obs.cell)
            .or_insert((AggregatedCell::zero(), AggregatedCell::zero()));
        entry.0.push(obs.score, obs.score_se);
        entry.1.push(obs.appeal, obs.appeal_se);
    }

    let uses_high_as_base = screen_map.is_empty() && !high_map.is_empty();
    let base_map = if uses_high_as_base {
        &high_map
    } else {
        &screen_map
    };

    let mut base_cells: Vec<MultiModeCellId> = base_map.keys().copied().collect();
    base_cells.sort();
    let mut rows: Vec<SparseRow> = Vec::with_capacity(base_cells.len());
    let mut sy = Vec::with_capacity(base_cells.len());
    let mut sse = Vec::with_capacity(base_cells.len());
    let mut ay = Vec::with_capacity(base_cells.len());
    let mut ase = Vec::with_capacity(base_cells.len());
    for cell in &base_cells {
        let (sa, aa) = base_map[cell];
        let (sm, ss) = sa.mean_and_se();
        let (am, as_) = aa.mean_and_se();
        rows.push(space.encode_cell(*cell)?);
        sy.push(sm);
        sse.push(ss);
        ay.push(am);
        ase.push(as_);
    }
    let refs: Vec<&SparseRow> = rows.iter().collect();
    let csr = pack_csr_matrix(&refs, space.dim());
    let mut ridge_stats = CholeskyStats::default();
    let score_base = fit_weighted_ridge_sparse_with_options(
        &csr,
        &sy,
        &sse,
        RidgeOptions {
            coef_prior_sd: cfg.score_prior_sd,
            residual_init_sd: res_opts.score_residual_init_sd,
            residual_min_sd: res_opts.score_residual_min_sd,
        },
        space.main_end(),
        &mut ridge_stats,
    );
    let appeal_base = fit_weighted_ridge_sparse_with_options(
        &csr,
        &ay,
        &ase,
        RidgeOptions {
            coef_prior_sd: cfg.appeal_prior_sd,
            residual_init_sd: res_opts.appeal_residual_init_sd,
            residual_min_sd: res_opts.appeal_residual_min_sd,
        },
        space.main_end(),
        &mut ridge_stats,
    );

    let mut screen_agg = HashMap::with_capacity(screen_map.len());
    for (&cell, &(ss, sa)) in &screen_map {
        screen_agg.insert(
            cell,
            CellObsAgg {
                score: ss.mean_and_se(),
                appeal: sa.mean_and_se(),
            },
        );
    }

    let mut high_cells_sorted: Vec<MultiModeCellId> = high_map.keys().copied().collect();
    high_cells_sorted.sort();
    let mut high_agg = HashMap::with_capacity(high_map.len());
    let mut score_pairs = Vec::new();
    let mut appeal_pairs = Vec::new();
    let mut pair_counts_by_mode = vec![0usize; space.mode_count()];
    for cell in high_cells_sorted {
        let (hs, ha) = high_map[&cell];
        let (hm_s, hs_se) = hs.mean_and_se();
        let (hm_a, ha_se) = ha.mean_and_se();
        high_agg.insert(
            cell,
            CellObsAgg {
                score: (hm_s, hs_se),
                appeal: (hm_a, ha_se),
            },
        );
        if let Some(sc) = screen_agg.get(&cell) {
            score_pairs.push((cell.mode_idx, hm_s - sc.score.0, hs_se.hypot(sc.score.1)));
            appeal_pairs.push((cell.mode_idx, hm_a - sc.appeal.0, ha_se.hypot(sc.appeal.1)));
            pair_counts_by_mode[cell.mode_idx] += 1;
        }
    }

    let empty_delta = || DeltaPosterior {
        fit: None,
        prior_sd: 0.0,
        noise_floor: 0.0,
    };
    let (score_delta, appeal_delta) = if uses_high_as_base {
        (empty_delta(), empty_delta())
    } else {
        (
            fit_hierarchical_delta(
                &score_pairs,
                space.mode_count(),
                cfg.score_delta_prior_sd,
                cfg.score_delta_noise_floor,
                &mut ridge_stats,
            ),
            fit_hierarchical_delta(
                &appeal_pairs,
                space.mode_count(),
                cfg.appeal_delta_prior_sd,
                cfg.appeal_delta_noise_floor,
                &mut ridge_stats,
            ),
        )
    };

    let fused = build_fused_score_marginal(
        FusedScoreMarginalInput {
            space,
            score_base: &score_base,
            score_delta: &score_delta,
            screen_agg: &screen_agg,
            high_agg: &high_agg,
            uses_high_as_base,
            cfg,
            res_opts,
        },
        &mut ridge_stats,
    )?;

    Ok(MultiModeSurrogate {
        score_base,
        score_marginal: fused.fit,
        appeal_base,
        score_delta,
        appeal_delta,
        screen_cells: screen_map.into_keys().collect(),
        high_cells: high_map.into_keys().collect(),
        screen_agg,
        high_agg,
        fused_score_obs: fused.obs,
        pair_counts_by_mode,
        uses_high_as_base,
        score_prior_sd: cfg.score_prior_sd,
        ridge_stats,
    })
}

impl MultiModeSurrogate {
    /// Returns Cholesky jitter escalation and diagonal-fallback counts recorded during fitting.
    #[must_use]
    pub const fn ridge_cholesky_stats(&self) -> CholeskyStats {
        self.ridge_stats
    }
    /// Returns how many `(Screen, High)` calibration pairs exist for `mode_idx`.
    #[must_use]
    pub fn pair_count(&self, mode_idx: usize) -> usize {
        self.pair_counts_by_mode.get(mode_idx).copied().unwrap_or(0)
    }

    /// Returns the number of modes calibrated by this surrogate.
    #[must_use]
    pub const fn mode_count(&self) -> usize {
        self.pair_counts_by_mode.len()
    }

    pub(super) const fn delta_noise_floors(&self) -> (f64, f64) {
        (self.score_delta.noise_floor, self.appeal_delta.noise_floor)
    }

    /// Returns the learned epistemic `(score_delta_mean, score_delta_sd)` discrepancy for `mode_idx`.
    #[must_use]
    pub fn mode_score_delta(&self, mode_idx: usize) -> (f64, f64) {
        self.score_delta.predict_mode(mode_idx)
    }

    /// Returns the learned epistemic `(appeal_delta_mean, appeal_delta_sd)` discrepancy for `mode_idx`.
    #[must_use]
    pub fn mode_appeal_delta(&self, mode_idx: usize) -> (f64, f64) {
        self.appeal_delta.predict_mode(mode_idx)
    }

    #[must_use]
    pub const fn score_base_fit(&self) -> &RidgeFit {
        &self.score_base
    }

    pub(super) const fn appeal_base_fit(&self) -> &RidgeFit {
        &self.appeal_base
    }

    /// Returns the `(1+M) x (1+M)` joint hierarchical discrepancy posterior `(beta, cov, floor)`
    /// for score (`is_appeal = false`) or appeal (`is_appeal = true`).
    #[must_use]
    pub fn delta_joint_posterior(
        &self,
        is_appeal: bool,
        mode_count: usize,
    ) -> (Vec<f64>, Vec<f64>, f64) {
        let dp = if is_appeal {
            &self.appeal_delta
        } else {
            &self.score_delta
        };
        let d = 1 + mode_count;
        if let Some(fit) = &dp.fit
            && fit.dim == d
            && fit.beta.len() == d
            && fit.cov_beta.len() == d * d
        {
            return (fit.beta.clone(), fit.cov_beta.clone(), dp.noise_floor);
        }
        // Uncalibrated exact prior covariance: `col 0 = mu_0` pinned at 0, `col 1+m = u_m ~ N(0, prior_sd^2)`.
        let mut cov = vec![0.0f64; d * d];
        let p2 = dp.prior_sd * dp.prior_sd;
        for m in 0..mode_count {
            let col = 1 + m;
            cov[col * d + col] = p2;
        }
        (vec![0.0f64; d], cov, dp.noise_floor)
    }

    /// Returns median observed `(score_se, appeal_se)` across Screen cells (falling back to
    /// canonical defaults `[3.5, 0.14]` when no Screen cells exist).
    #[must_use]
    pub fn typical_screen_se(&self) -> (f64, f64) {
        let mut s: Vec<f64> = self
            .screen_agg
            .values()
            .map(|a| a.score.1)
            .filter(|v| v.is_finite() && *v > 0.0)
            .collect();
        let mut a: Vec<f64> = self
            .screen_agg
            .values()
            .map(|a| a.appeal.1)
            .filter(|v| v.is_finite() && *v > 0.0)
            .collect();
        s.sort_by(f64::total_cmp);
        a.sort_by(f64::total_cmp);
        (
            s.get(s.len() / 2).copied().unwrap_or(3.5),
            a.get(a.len() / 2).copied().unwrap_or(0.14),
        )
    }

    /// Returns median observed `(score_se, appeal_se)` across High cells (falling back to
    /// canonical defaults `[1.5, 0.06]` when no High cells exist).
    #[must_use]
    pub fn typical_high_se(&self) -> (f64, f64) {
        let mut s: Vec<f64> = self
            .high_agg
            .values()
            .map(|a| a.score.1)
            .filter(|v| v.is_finite() && *v > 0.0)
            .collect();
        let mut a: Vec<f64> = self
            .high_agg
            .values()
            .map(|a| a.appeal.1)
            .filter(|v| v.is_finite() && *v > 0.0)
            .collect();
        s.sort_by(f64::total_cmp);
        a.sort_by(f64::total_cmp);
        (
            s.get(s.len() / 2).copied().unwrap_or(1.5),
            a.get(a.len() / 2).copied().unwrap_or(0.06),
        )
    }

    pub(super) fn direct_screen_obs(
        &self,
        cell: MultiModeCellId,
    ) -> Option<((f64, f64), (f64, f64))> {
        self.screen_agg.get(&cell).map(|a| (a.score, a.appeal))
    }

    pub(super) fn has_screen_cell(&self, cell: MultiModeCellId) -> bool {
        self.screen_cells.contains(&cell)
    }

    pub(super) fn has_high_cell(&self, cell: MultiModeCellId) -> bool {
        self.high_cells.contains(&cell)
    }

    pub(super) const fn uses_high_as_base(&self) -> bool {
        self.uses_high_as_base
    }

    pub(super) const fn score_marginal_fit(&self) -> &RidgeFit {
        &self.score_marginal
    }

    pub(super) const fn marginal_score_obs(&self) -> &HashMap<MultiModeCellId, (f64, f64)> {
        &self.fused_score_obs
    }

    pub(super) fn has_high_scale_marginal(&self) -> bool {
        !self.high_cells.is_empty()
    }

    pub(super) const fn score_prior_sd_val(&self) -> f64 {
        self.score_prior_sd
    }

    /// Computes Bayesian-regularized HC2 sandwich covariance for `score_marginal` so marginal
    /// contrast SEs reflect empirical High-scale residual dispersion without perturbing `score_base`.
    pub(super) fn calibrated_score_marginal_cov(
        &self,
        space: &MultiModeFactorSpace,
    ) -> LabResult<Vec<f64>> {
        if space.dim() != self.score_marginal.dim {
            return Err(LabError::DimensionMismatch {
                metric: "multi_mode_surrogate".to_owned(),
                players: 0,
                model_dim: self.score_marginal.dim,
                expected_dim: space.dim(),
            });
        }
        let mut cells: Vec<MultiModeCellId> = self.fused_score_obs.keys().copied().collect();
        cells.sort();
        let mut rows: Vec<SparseRow> = Vec::with_capacity(cells.len());
        let mut ys = Vec::with_capacity(cells.len());
        let mut ses = Vec::with_capacity(cells.len());
        for cell in cells {
            if let Some(&(y, se)) = self.fused_score_obs.get(&cell) {
                rows.push(space.encode_cell(cell)?);
                ys.push(y);
                ses.push(se);
            }
        }
        let refs: Vec<&SparseRow> = rows.iter().collect();
        let csr = pack_csr_matrix(&refs, space.dim());
        Ok(regularized_hc2_cov_sparse(
            &csr,
            &ys,
            &ses,
            &self.score_marginal,
            self.score_prior_sd,
            space.main_end(),
        ))
    }

    /// Predicts discrepancy-corrected High-fidelity `(score, appeal)` posteriors at `cell`.
    pub fn predict_cell(
        &self,
        space: &MultiModeFactorSpace,
        cell: MultiModeCellId,
    ) -> LabResult<CellPosterior> {
        if space.dim() != self.score_base.dim {
            return Err(LabError::DimensionMismatch {
                metric: "multi_mode_surrogate".to_owned(),
                players: 0,
                model_dim: self.score_base.dim,
                expected_dim: space.dim(),
            });
        }
        if space.mode_count() != self.pair_counts_by_mode.len() {
            return Err(LabError::DimensionMismatch {
                metric: "multi_mode_count".to_owned(),
                players: 0,
                model_dim: self.pair_counts_by_mode.len(),
                expected_dim: space.mode_count(),
            });
        }
        let row = space.encode_cell(cell)?;
        let (s_ridge, s_var) = predict_ridge_sparse(&self.score_base, &row);
        let (a_ridge, a_var) = predict_ridge_sparse(&self.appeal_base, &row);
        let (sd_m, sd_s) = self.score_delta.predict_mode(cell.mode_idx);
        let (ad_m, ad_s) = self.appeal_delta.predict_mode(cell.mode_idx);

        let (score_mean, score_sd, appeal_mean, appeal_sd, base_score_sd, base_appeal_sd) =
            if let Some(agg) = self.high_agg.get(&cell) {
                (
                    agg.score.0,
                    agg.score.1,
                    agg.appeal.0,
                    agg.appeal.1,
                    0.0,
                    0.0,
                )
            } else {
                let sc = self.screen_agg.get(&cell);
                let (s_post, s_sd_base) =
                    eb_screen_posterior(s_ridge, s_var, self.score_base.tau2, sc.map(|a| a.score));
                let (a_post, a_sd_base) = eb_screen_posterior(
                    a_ridge,
                    a_var,
                    self.appeal_base.tau2,
                    sc.map(|a| a.appeal),
                );
                if self.uses_high_as_base {
                    (s_post, s_sd_base, a_post, a_sd_base, s_sd_base, a_sd_base)
                } else {
                    (
                        s_post + sd_m,
                        s_sd_base.hypot(sd_s).hypot(self.score_delta.noise_floor),
                        a_post + ad_m,
                        a_sd_base.hypot(ad_s).hypot(self.appeal_delta.noise_floor),
                        s_sd_base,
                        a_sd_base,
                    )
                }
            };

        Ok(CellPosterior {
            cell,
            score_mean,
            score_sd,
            appeal_mean,
            appeal_sd,
            base_score_sd,
            base_appeal_sd,
            score_delta_mean: sd_m,
            score_delta_sd: sd_s,
            appeal_delta_mean: ad_m,
            appeal_delta_sd: ad_s,
            has_screen: self.screen_cells.contains(&cell),
            has_high: self.high_cells.contains(&cell),
        })
    }
}
