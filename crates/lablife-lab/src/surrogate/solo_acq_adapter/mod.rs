//! Production-faithful Solo (`MultiModeSurrogate`) posterior adapters for [`select_unified_batch`].

#[cfg(test)]
mod tests;

use super::cokriging::sherman_morrison_update;
use super::multi_mode_bayes::MultiModeSurrogate;
use super::multi_mode_space::{MultiModeCellId, MultiModeFactorSpace};
use super::multi_mode_sweep::MultiModeActiveMask;
use super::types::SparseRow;
use super::unified_acq::{
    AcqBudget, AcqCandidateSpec, AcqDiagnostics, AcqDistribution, AcqSelector, JointActionDraw,
    PosteriorAdapter, ScalarizationMode, StreamRng, UnifiedAcqConfig, UnifiedBatchResult,
    cholesky_lower_with_diagnostics, draw_correlated_vector, select_unified_batch,
};
use crate::error::{LabError, LabResult};

/// Frozen domain normalization scales for Solo 2D `(SoloScore, 1P BGG)` Pareto scalarization.
pub const SOLO_FROZEN_OBJECTIVE_SCALES: [f64; 2] = [10.0, 0.50];

fn validate_space_surrogate(
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
) -> LabResult<()> {
    let sb = surrogate.score_base_fit();
    let ab = surrogate.appeal_base_fit();
    if space.dim() != sb.dim || space.dim() != ab.dim {
        return Err(LabError::DimensionMismatch {
            metric: "solo_acq_adapter_dim".to_owned(),
            players: 0,
            model_dim: sb.dim,
            expected_dim: space.dim(),
        });
    }
    if space.mode_count() != surrogate.mode_count() {
        return Err(LabError::DimensionMismatch {
            metric: "solo_acq_adapter_modes".to_owned(),
            players: 0,
            model_dim: surrogate.mode_count(),
            expected_dim: space.mode_count(),
        });
    }
    let d2 = sb.dim.checked_mul(sb.dim).ok_or_else(|| {
        LabError::InvalidFactorSpace(format!("surrogate dim*dim overflow ({})", sb.dim))
    })?;
    if sb.beta.len() != sb.dim
        || ab.beta.len() != ab.dim
        || sb.cov_beta.len() != d2
        || ab.cov_beta.len() != d2
    {
        return Err(LabError::InvalidFactorSpace(
            "surrogate base fit shapes do not match dim".to_owned(),
        ));
    }
    Ok(())
}

/// Stage A (`Screen`) posterior adapter over unscreened Solo cells.
pub struct SoloStageAAdapter {
    dim: usize,
    rows: Vec<SparseRow>,
    score_beta: Vec<f64>,
    score_cov: Vec<f64>,
    score_chol: Vec<f64>,
    score_kb_noise_var: f64,
    appeal_beta: Vec<f64>,
    appeal_cov: Vec<f64>,
    appeal_chol: Vec<f64>,
    appeal_kb_noise_var: f64,
}

impl SoloStageAAdapter {
    pub fn try_new(
        space: &MultiModeFactorSpace,
        surrogate: &MultiModeSurrogate,
        cells: &[MultiModeCellId],
        diag: &mut AcqDiagnostics,
    ) -> LabResult<Self> {
        validate_space_surrogate(space, surrogate)?;
        let sb = surrogate.score_base_fit();
        let ab = surrogate.appeal_base_fit();
        let dim = sb.dim;
        let mut rows = Vec::with_capacity(cells.len());
        for &cell in cells {
            rows.push(space.encode_cell(cell)?);
        }
        let (typ_scr_s, typ_scr_a) = surrogate.typical_screen_se();
        let score_chol = cholesky_lower_with_diagnostics(&sb.cov_beta, dim, diag)?;
        let appeal_chol = cholesky_lower_with_diagnostics(&ab.cov_beta, dim, diag)?;
        Ok(Self {
            dim,
            rows,
            score_beta: sb.beta.clone(),
            score_cov: sb.cov_beta.clone(),
            score_chol,
            score_kb_noise_var: (sb.tau2 + typ_scr_s * typ_scr_s).max(1e-4),
            appeal_beta: ab.beta.clone(),
            appeal_cov: ab.cov_beta.clone(),
            appeal_chol,
            appeal_kb_noise_var: (ab.tau2 + typ_scr_a * typ_scr_a).max(1e-6),
        })
    }
}

impl PosteriorAdapter for SoloStageAAdapter {
    fn candidate_count(&self) -> usize {
        self.rows.len()
    }

    fn num_objectives(&self) -> usize {
        2
    }

    fn objective_scales(&self) -> [f64; 2] {
        SOLO_FROZEN_OBJECTIVE_SCALES
    }

    fn draw_joint_landscape(
        &self,
        scale_mult: f64,
        rng: &mut StreamRng,
        diag: &mut AcqDiagnostics,
        out: &mut [JointActionDraw],
    ) {
        let mut z = vec![0.0; self.dim];
        let mut b_s = vec![0.0; self.dim];
        let mut b_a = vec![0.0; self.dim];
        if draw_correlated_vector(
            &self.score_beta,
            &self.score_chol,
            self.dim,
            scale_mult,
            rng,
            &mut z,
            &mut b_s,
        )
        .is_err()
            || draw_correlated_vector(
                &self.appeal_beta,
                &self.appeal_chol,
                self.dim,
                scale_mult,
                rng,
                &mut z,
                &mut b_a,
            )
            .is_err()
        {
            diag.nonfinite_draws += out.len();
            return;
        }
        for (slot, row) in out.iter_mut().zip(&self.rows) {
            let mut s = 0.0;
            let mut a = 0.0;
            for (&c, &w) in row.idx.iter().zip(&row.val) {
                let idx = usize::from(c);
                if let (Some(&bs), Some(&ba)) = (b_s.get(idx), b_a.get(idx)) {
                    s += w * bs;
                    a += w * ba;
                }
            }
            *slot = JointActionDraw {
                obj0: s,
                obj1: a,
                feasible: true,
                feasibility_prob: 1.0,
            };
        }
    }

    fn apply_fantasy_update(&mut self, action_idx: usize, diag: &mut AcqDiagnostics) {
        let Some(row) = self.rows.get(action_idx) else {
            return;
        };
        sherman_morrison_update(&mut self.score_cov, row, self.dim, self.score_kb_noise_var);
        sherman_morrison_update(
            &mut self.appeal_cov,
            row,
            self.dim,
            self.appeal_kb_noise_var,
        );
        if let Ok(sc) = cholesky_lower_with_diagnostics(&self.score_cov, self.dim, diag) {
            self.score_chol = sc;
        }
        if let Ok(ac) = cholesky_lower_with_diagnostics(&self.appeal_cov, self.dim, diag) {
            self.appeal_chol = ac;
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct StageBCellCache {
    mode_idx: usize,
    k_score: f64,
    y_score: f64,
    cell_sd_score: f64,
    k_appeal: f64,
    y_appeal: f64,
    cell_sd_appeal: f64,
    /// Per-cell Stage B pair discrepancy observation variance `screen_se^2 + high_se^2 + floor^2`.
    pair_var_score: f64,
    pair_var_appeal: f64,
}

/// Stage B (`Promote`) posterior adapter over screened Solo cells.
///
/// Combines direct Screen EB shrinkage `(1 - k_i) x_i^T beta_tilde + k_i y_{S,i}` with exact
/// `(1 + M) x (1 + M)` joint hierarchical mode discrepancy draws (`delta_m = mu_0 + u_m`) and
/// fantasy-updates ONLY the discrepancy covariances with exact per-cell pair observation variance
/// `screen_se^2 + high_se^2 + floor^2` (matching `fit_delta_model` weighting).
///
/// Cold-start semantics: when 0 calibration pairs exist across all modes, `delta_joint_posterior`
/// pins the unidentifiable common intercept `mu_0 = 0` and assigns each mode `u_m ~ N(0, prior_sd^2)`
/// so marginal mode variances match `DeltaPosterior::predict_mode` prior to the first pair.
pub struct SoloStageBAdapter {
    dim: usize,
    pub(super) delta_dim: usize,
    uses_high_as_base: bool,
    include_cell_residual: bool,
    rows: Vec<SparseRow>,
    cell_eb: Vec<StageBCellCache>,
    score_beta: Vec<f64>,
    score_chol: Vec<f64>,
    appeal_beta: Vec<f64>,
    appeal_chol: Vec<f64>,
    score_delta_beta: Vec<f64>,
    pub(super) score_delta_cov: Vec<f64>,
    score_delta_chol: Vec<f64>,
    appeal_delta_beta: Vec<f64>,
    appeal_delta_cov: Vec<f64>,
    appeal_delta_chol: Vec<f64>,
}

impl SoloStageBAdapter {
    pub fn try_new(
        space: &MultiModeFactorSpace,
        surrogate: &MultiModeSurrogate,
        cells: &[MultiModeCellId],
        include_cell_residual: bool,
        diag: &mut AcqDiagnostics,
    ) -> LabResult<Self> {
        validate_space_surrogate(space, surrogate)?;
        let sb = surrogate.score_base_fit();
        let ab = surrogate.appeal_base_fit();
        let dim = sb.dim;
        let mode_count = space.mode_count();
        let delta_dim = 1 + mode_count;

        let (typ_scr_s, typ_scr_a) = surrogate.typical_screen_se();
        let (typ_hi_s, typ_hi_a) = surrogate.typical_high_se();
        let (sd_beta, sd_cov, sd_floor) = surrogate.delta_joint_posterior(false, mode_count);
        let (ad_beta, ad_cov, ad_floor) = surrogate.delta_joint_posterior(true, mode_count);

        let mut rows = Vec::with_capacity(cells.len());
        let mut cell_eb = Vec::with_capacity(cells.len());
        let s_tau2 = sb.tau2.max(1e-12);
        let a_tau2 = ab.tau2.max(1e-12);
        for &cell in cells {
            if cell.mode_idx >= mode_count {
                return Err(LabError::InvalidFactorSpace(format!(
                    "cell mode_idx {} >= mode_count {mode_count}",
                    cell.mode_idx
                )));
            }
            rows.push(space.encode_cell(cell)?);
            let eb = if let Some(((ys, ses), (ya, sea))) = surrogate.direct_screen_obs(cell) {
                let ks = s_tau2 / (s_tau2 + ses * ses);
                let ka = a_tau2 / (a_tau2 + sea * sea);
                StageBCellCache {
                    mode_idx: cell.mode_idx,
                    k_score: ks,
                    y_score: ys,
                    cell_sd_score: ((1.0 - ks) * s_tau2).max(0.0).sqrt(),
                    k_appeal: ka,
                    y_appeal: ya,
                    cell_sd_appeal: ((1.0 - ka) * a_tau2).max(0.0).sqrt(),
                    pair_var_score: (ses * ses + typ_hi_s * typ_hi_s + sd_floor * sd_floor)
                        .max(1e-4),
                    pair_var_appeal: (sea * sea + typ_hi_a * typ_hi_a + ad_floor * ad_floor)
                        .max(1e-6),
                }
            } else {
                StageBCellCache {
                    mode_idx: cell.mode_idx,
                    k_score: 0.0,
                    y_score: 0.0,
                    cell_sd_score: s_tau2.sqrt(),
                    k_appeal: 0.0,
                    y_appeal: 0.0,
                    cell_sd_appeal: a_tau2.sqrt(),
                    pair_var_score: (typ_scr_s * typ_scr_s
                        + typ_hi_s * typ_hi_s
                        + sd_floor * sd_floor)
                        .max(1e-4),
                    pair_var_appeal: (typ_scr_a * typ_scr_a
                        + typ_hi_a * typ_hi_a
                        + ad_floor * ad_floor)
                        .max(1e-6),
                }
            };
            cell_eb.push(eb);
        }

        let score_chol = cholesky_lower_with_diagnostics(&sb.cov_beta, dim, diag)?;
        let appeal_chol = cholesky_lower_with_diagnostics(&ab.cov_beta, dim, diag)?;
        let sd_chol = cholesky_lower_with_diagnostics(&sd_cov, delta_dim, diag)?;
        let ad_chol = cholesky_lower_with_diagnostics(&ad_cov, delta_dim, diag)?;

        Ok(Self {
            dim,
            delta_dim,
            uses_high_as_base: surrogate.uses_high_as_base(),
            include_cell_residual,
            rows,
            cell_eb,
            score_beta: sb.beta.clone(),
            score_chol,
            appeal_beta: ab.beta.clone(),
            appeal_chol,
            score_delta_beta: sd_beta,
            score_delta_cov: sd_cov,
            score_delta_chol: sd_chol,
            appeal_delta_beta: ad_beta,
            appeal_delta_cov: ad_cov,
            appeal_delta_chol: ad_chol,
        })
    }
}

impl PosteriorAdapter for SoloStageBAdapter {
    fn candidate_count(&self) -> usize {
        self.rows.len()
    }

    fn num_objectives(&self) -> usize {
        2
    }

    fn objective_scales(&self) -> [f64; 2] {
        SOLO_FROZEN_OBJECTIVE_SCALES
    }

    fn draw_joint_landscape(
        &self,
        scale_mult: f64,
        rng: &mut StreamRng,
        diag: &mut AcqDiagnostics,
        out: &mut [JointActionDraw],
    ) {
        let mut z = vec![0.0; self.dim.max(self.delta_dim)];
        let mut b_s = vec![0.0; self.dim];
        let mut b_a = vec![0.0; self.dim];
        if draw_correlated_vector(
            &self.score_beta,
            &self.score_chol,
            self.dim,
            scale_mult,
            rng,
            &mut z,
            &mut b_s,
        )
        .is_err()
            || draw_correlated_vector(
                &self.appeal_beta,
                &self.appeal_chol,
                self.dim,
                scale_mult,
                rng,
                &mut z,
                &mut b_a,
            )
            .is_err()
        {
            diag.nonfinite_draws += out.len();
            return;
        }
        let mut d_s = vec![0.0; self.delta_dim];
        let mut d_a = vec![0.0; self.delta_dim];
        if !self.uses_high_as_base
            && (draw_correlated_vector(
                &self.score_delta_beta,
                &self.score_delta_chol,
                self.delta_dim,
                scale_mult,
                rng,
                &mut z,
                &mut d_s,
            )
            .is_err()
                || draw_correlated_vector(
                    &self.appeal_delta_beta,
                    &self.appeal_delta_chol,
                    self.delta_dim,
                    scale_mult,
                    rng,
                    &mut z,
                    &mut d_a,
                )
                .is_err())
        {
            diag.nonfinite_draws += out.len();
            return;
        }

        for ((slot, row), eb) in out.iter_mut().zip(&self.rows).zip(&self.cell_eb) {
            let mut rs = 0.0;
            let mut ra = 0.0;
            for (&c, &w) in row.idx.iter().zip(&row.val) {
                let idx = usize::from(c);
                if let (Some(&bs), Some(&ba)) = (b_s.get(idx), b_a.get(idx)) {
                    rs += w * bs;
                    ra += w * ba;
                }
            }
            let mut fs = (1.0 - eb.k_score) * rs + eb.k_score * eb.y_score;
            let mut fa = (1.0 - eb.k_appeal) * ra + eb.k_appeal * eb.y_appeal;
            if self.include_cell_residual {
                fs += scale_mult * eb.cell_sd_score * rng.next_normal();
                fa += scale_mult * eb.cell_sd_appeal * rng.next_normal();
            }
            if !self.uses_high_as_base {
                let m_col = 1 + eb.mode_idx;
                if let (Some(&ds0), Some(&dsm), Some(&da0), Some(&dam)) =
                    (d_s.first(), d_s.get(m_col), d_a.first(), d_a.get(m_col))
                {
                    fs += ds0 + dsm;
                    fa += da0 + dam;
                }
            }
            *slot = JointActionDraw {
                obj0: fs,
                obj1: fa,
                feasible: true,
                feasibility_prob: 1.0,
            };
        }
    }

    fn apply_fantasy_update(&mut self, action_idx: usize, diag: &mut AcqDiagnostics) {
        if self.uses_high_as_base {
            return;
        }
        let Some(&eb) = self.cell_eb.get(action_idx) else {
            return;
        };
        let row = SparseRow {
            idx: vec![0u16, (1 + eb.mode_idx) as u16],
            val: vec![1.0, 1.0],
        };
        sherman_morrison_update(
            &mut self.score_delta_cov,
            &row,
            self.delta_dim,
            eb.pair_var_score,
        );
        sherman_morrison_update(
            &mut self.appeal_delta_cov,
            &row,
            self.delta_dim,
            eb.pair_var_appeal,
        );
        if let Ok(sc) = cholesky_lower_with_diagnostics(&self.score_delta_cov, self.delta_dim, diag)
        {
            self.score_delta_chol = sc;
        }
        if let Ok(ac) =
            cholesky_lower_with_diagnostics(&self.appeal_delta_cov, self.delta_dim, diag)
        {
            self.appeal_delta_chol = ac;
        }
    }
}

/// Selects a Stage A (`Screen`) batch via [`select_unified_batch`].
#[allow(clippy::too_many_arguments)]
pub fn select_solo_screen_unified(
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
    active_mask: Option<&MultiModeActiveMask>,
    budget: usize,
    min_per_mode: usize,
    distribution: AcqDistribution,
    kappa: f64,
    enable_kb: bool,
    seed: u64,
) -> LabResult<(Vec<MultiModeCellId>, AcqDiagnostics)> {
    let eligible: Vec<MultiModeCellId> = space
        .enumerate_coherent_cells()
        .into_iter()
        .filter(|&cell| {
            active_mask.is_none_or(|m| m.is_cell_active(cell))
                && !surrogate.has_screen_cell(cell)
                && !surrogate.has_high_cell(cell)
        })
        .collect();
    if eligible.is_empty() || budget == 0 {
        return Ok((Vec::new(), AcqDiagnostics::default()));
    }
    let mut init_diag = AcqDiagnostics::default();
    let mut adapter = SoloStageAAdapter::try_new(space, surrogate, &eligible, &mut init_diag)?;
    let cands: Vec<AcqCandidateSpec> = eligible
        .iter()
        .map(|c| AcqCandidateSpec {
            group: c.mode_idx,
            cost: 1.0,
            eligible: true,
            converged: false,
        })
        .collect();
    let cfg = UnifiedAcqConfig {
        distribution,
        kappa,
        selector: AcqSelector::Thompson,
        scalarization: ScalarizationMode::GoldenRatioChebyshev { rho: 0.05 },
        budget: AcqBudget::Count(budget),
        enable_kriging_believer: enable_kb,
        group_floors: vec![min_per_mode; space.mode_count()],
        group_initial_counts: vec![0; space.mode_count()],
        seed,
    };
    let res: UnifiedBatchResult = select_unified_batch(&cands, &mut adapter, &cfg)?;
    let mut diag = res.diagnostics;
    diag.jitter_escalations += init_diag.jitter_escalations;
    diag.cholesky_fallbacks += init_diag.cholesky_fallbacks;
    let cells = res
        .selected_indices
        .into_iter()
        .map(|i| eligible[i])
        .collect();
    Ok((cells, diag))
}

/// Selects a Stage B (`Promote`) batch via [`select_unified_batch`].
#[allow(clippy::too_many_arguments)]
pub fn select_solo_promote_unified(
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
    active_mask: Option<&MultiModeActiveMask>,
    budget: usize,
    min_pairs_per_mode: usize,
    distribution: AcqDistribution,
    kappa: f64,
    enable_kb: bool,
    include_cell_residual: bool,
    seed: u64,
) -> LabResult<(Vec<MultiModeCellId>, AcqDiagnostics)> {
    let eligible: Vec<MultiModeCellId> = space
        .enumerate_coherent_cells()
        .into_iter()
        .filter(|&cell| {
            active_mask.is_none_or(|m| m.is_cell_active(cell))
                && surrogate.has_screen_cell(cell)
                && !surrogate.has_high_cell(cell)
        })
        .collect();
    if eligible.is_empty() || budget == 0 {
        return Ok((Vec::new(), AcqDiagnostics::default()));
    }
    let mut init_diag = AcqDiagnostics::default();
    let mut adapter = SoloStageBAdapter::try_new(
        space,
        surrogate,
        &eligible,
        include_cell_residual,
        &mut init_diag,
    )?;
    let cands: Vec<AcqCandidateSpec> = eligible
        .iter()
        .map(|c| AcqCandidateSpec {
            group: c.mode_idx,
            cost: 1.0,
            eligible: true,
            converged: false,
        })
        .collect();
    let pair_counts: Vec<usize> = (0..space.mode_count())
        .map(|m| surrogate.pair_count(m))
        .collect();
    let cfg = UnifiedAcqConfig {
        distribution,
        kappa,
        selector: AcqSelector::Thompson,
        scalarization: ScalarizationMode::GoldenRatioChebyshev { rho: 0.05 },
        budget: AcqBudget::Count(budget),
        enable_kriging_believer: enable_kb,
        group_floors: vec![min_pairs_per_mode; space.mode_count()],
        group_initial_counts: pair_counts,
        seed,
    };
    let res = select_unified_batch(&cands, &mut adapter, &cfg)?;
    let mut diag = res.diagnostics;
    diag.jitter_escalations += init_diag.jitter_escalations;
    diag.cholesky_fallbacks += init_diag.cholesky_fallbacks;
    let cells = res
        .selected_indices
        .into_iter()
        .map(|i| eligible[i])
        .collect();
    Ok((cells, diag))
}
